use super::*;
use mail_parser::{decoders::html::html_to_text, MessageParser, MimeHeaders, PartType};
use rusqlite::OptionalExtension;
use std::fmt::Write;

fn document(raw: &[u8]) -> Option<(String, Vec<attachments::Entry>)> {
    let m = MessageParser::default().parse(raw)?;
    let mut text = m.subject().unwrap_or_default().to_owned();
    for list in [m.from(), m.to(), m.cc(), m.bcc(), m.reply_to()]
        .into_iter()
        .flatten()
    {
        for a in list.iter() {
            let _ = write!(
                text,
                "\n{} {}",
                a.name().unwrap_or_default(),
                a.address().unwrap_or_default()
            );
        }
    }
    for p in m.attachments() {
        if let Some(name) = p.attachment_name() {
            text.push('\n');
            text.push_str(name);
        }
    }
    let mut parts = m.text_body.clone();
    for id in &m.html_body {
        if !parts.contains(id) {
            parts.push(*id);
        }
    }
    for p in parts.into_iter().filter_map(|id| m.part(id)) {
        match &p.body {
            PartType::Text(t) => {
                text.push('\n');
                text.push_str(t);
            }
            PartType::Html(h) => {
                text.push('\n');
                text.push_str(&html_to_text(h));
            }
            _ => {}
        }
    }
    Some((
        text.split_whitespace().collect::<Vec<_>>().join(" "),
        attachments::entries(&m),
    ))
}

impl Store {
    pub fn start_indexer(&self) {
        let store = self.clone();
        std::thread::spawn(move || {
            let mut dirty = false;
            let mut report = std::time::Instant::now();
            let mut retry = 5;
            loop {
                if !store.job.schedule.lock().unwrap().indexing {
                    store.job.index_wake.wait();
                    continue;
                }
                match store.index_batch() {
                    Ok(0) => {
                        if dirty {
                            store.job.changed();
                            dirty = false;
                        }
                        store.job.index_wake.wait();
                    }
                    Ok(_) => {
                        retry = 5;
                        dirty = true;
                        if report.elapsed() >= Duration::from_secs(10) {
                            store.job.changed();
                            report = std::time::Instant::now();
                        }
                        std::thread::sleep(Duration::from_millis(300));
                    }
                    Err(e) => {
                        *store.job.index_error.lock().unwrap() = e.to_string();
                        std::thread::sleep(Duration::from_secs(retry));
                        retry = (retry * 2).min(300);
                    }
                }
            }
        });
    }

    pub fn index_batch(&self) -> Result<usize> {
        let db = self.db()?;
        let mut stmt = db.prepare(
            "SELECT m.id,m.file FROM index_queue q JOIN mail m ON m.id=q.id
 WHERE q.failed=0 ORDER BY q.id DESC LIMIT 8",
        )?;
        let files = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let count = files.len();
        let mut batch = Vec::new();
        for (id, file) in files {
            let path = self
                .root
                .join("eml")
                .join(format!("{}.eml", uuid::Uuid::parse_str(&file)?));
            let content = fs::read(path).ok().and_then(|bytes| document(&bytes));
            batch.push((id, file, content));
        }
        if count != 0 {
            let tx = write_transaction(&db)?;
            for (id, file, content) in batch {
                if !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM mail WHERE id=? AND file=?)",
                    params![id, file],
                    |r| r.get::<_, bool>(0),
                )? {
                    continue;
                }
                if let Some((text, entries)) = content {
                    attachments::index(&tx, id, entries)?;
                    tx.execute(
                        "INSERT OR REPLACE INTO mail_fts(rowid,content) VALUES(?,?)",
                        params![id, text],
                    )?;
                    tx.execute("DELETE FROM index_queue WHERE id=?", [id])?;
                } else {
                    tx.execute("UPDATE index_queue SET failed=1 WHERE id=?", [id])?;
                }
            }
            tx.commit()?;
        }
        self.job.index_error.lock().unwrap().clear();
        Ok(count)
    }
}

pub fn list(db: &Connection, p: &Value, ids_only: bool) -> Result<Value> {
    use rusqlite::types::Value as Param;
    let terms: Vec<_> = p["q"]
        .as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect();
    ensure!(terms.len() <= 32, "请使用不超过 32 个关键词");
    let mut args: Vec<Param> = vec![
        p["folder"].as_i64().unwrap_or_default().into(),
        p["star"].as_bool().unwrap_or(false).into(),
        p["unread"].as_bool().unwrap_or(false).into(),
    ];
    let mut filter = String::new();
    let mut preview = "m.preview".to_owned();
    if !terms.is_empty() {
        // Quote FTS operators as literal text. Short terms have no trigrams.
        let query = terms
            .iter()
            .filter(|t| t.chars().count() >= 3)
            .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut checks = Vec::new();
        if !query.is_empty() {
            args.push(query.into());
            checks.push(format!("mail_fts MATCH ?{}", args.len()));
        }
        for t in terms.iter().filter(|t| t.chars().count() < 3) {
            args.push((*t).to_owned().into());
            checks.push(format!("instr(lower(content),lower(?{}))>0", args.len()));
        }
        filter.push_str(&format!(
            " AND m.id IN (SELECT rowid FROM mail_fts WHERE {})",
            checks.join(" AND ")
        ));
    }
    let from = p["from"].as_str().unwrap_or_default().trim().to_lowercase();
    if !from.is_empty() {
        args.push(format!("%{from}%").into());
        filter.push_str(&format!(" AND lower(m.sender) LIKE ?{}", args.len()));
    }
    let to = p["to"].as_str().unwrap_or_default().trim().to_lowercase();
    if !to.is_empty() {
        args.push(format!("%{to}%").into());
        let like_idx = args.len();
        args.push(to.clone().into());
        let body_idx = args.len();
        filter.push_str(&format!(
            " AND (lower(coalesce(i.recipients,'')) LIKE ?{like_idx} OR m.id IN (SELECT rowid FROM mail_fts WHERE instr(lower(content),lower(?{body_idx}))>0))"
        ));
    }
    if p["attach"].as_bool().unwrap_or(false) {
        filter.push_str(" AND m.files>0");
    }
    if let Some(v) = p["dateFrom"].as_i64() {
        args.push(v.into());
        filter.push_str(&format!(" AND m.stamp>=?{}", args.len()));
    }
    if let Some(v) = p["dateTo"].as_i64() {
        args.push(v.into());
        filter.push_str(&format!(" AND m.stamp<=?{}", args.len()));
    }
    let hide_classified = db.query_row(
        "SELECT coalesce((SELECT value FROM setting WHERE key='hide_classified_inbox'),'0')",
        [],
        |r| r.get::<_, String>(0),
    )? == "1";
    if hide_classified {
        filter.push_str(
            " AND NOT (?1=-4 AND EXISTS(SELECT 1 FROM local_membership WHERE mail_id=m.id))",
        );
    }
    let source = format!(
        " FROM mail_location m
 LEFT JOIN sent_info i ON i.mail_id=m.id
 WHERE (?1=0 OR m.slot=?1 OR EXISTS(SELECT 1 FROM local_membership WHERE mail_id=m.id AND folder_id=?1))
 AND (?2=0 OR m.star=1) AND (?3=0 OR m.seen=0) {filter}"
    );
    if ids_only {
        let mut stmt = db.prepare(&format!("SELECT m.id {source}"))?;
        let ids = stmt
            .query_map(rusqlite::params_from_iter(args), |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        return Ok(json!(ids));
    }
    // Keep totals and the page in one SQLite snapshot during background sync.
    let tx = db.unchecked_transaction()?;
    let cursor = |key: &str| p[key]["stamp"].as_i64().zip(p[key]["id"].as_i64());
    let mut source = source;
    let mut total = None;
    let mut added = 0;
    let mut limit = 50;
    if let Some((stamp, id)) = cursor("before") {
        let n = args.len();
        source.push_str(&format!(" AND (m.stamp,m.id) < (?{},?{})", n + 1, n + 2));
        args.extend([Param::from(stamp), Param::from(id)]);
    } else {
        let mut count_args = args.clone();
        let newer = if let Some((stamp, id)) = cursor("head") {
            // Extra numbered parameters come after the shared filter parameters.
            let n = args.len();
            count_args.extend([Param::from(stamp), Param::from(id)]);
            format!("count(*) FILTER (WHERE (m.stamp,m.id) > (?{},?{}))", n + 1, n + 2)
        } else {
            "0".to_owned()
        };
        let counts = tx.query_row(
            &format!("SELECT count(*),{newer} {source}"),
            rusqlite::params_from_iter(count_args),
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )?;
        total = Some(counts.0);
        added = counts.1;
        limit = (p["loaded"].as_i64().unwrap_or(0).max(0).saturating_add(added))
            .clamp(50, counts.0.max(50));
    }
    if let Some(term) = terms.first() {
        args.push((*term).to_owned().into());
        preview = format!(
            "(SELECT substr(content,max(1,instr(lower(content),lower(?{}))-24),150) FROM mail_fts WHERE rowid=m.id)",
            args.len()
        );
    }
    args.push((limit + 1).into());
    let sql = format!(
        "SELECT m.id,m.sender,m.subject,{preview},m.stamp,m.seen,m.star,m.files,i.recipients,
                EXISTS(SELECT 1 FROM draft d WHERE d.mail_id=m.id),m.slot,m.local_ids {source}
 ORDER BY m.stamp DESC,m.id DESC LIMIT ?"
    );
    let mut stmt = tx.prepare(&sql)?;
    let mut rows = stmt
        .query_map(rusqlite::params_from_iter(args), |r| {
            Ok(json!({
            "id":r.get::<_,i64>(0)?, "sender":r.get::<_,String>(1)?,
            "subject":r.get::<_,String>(2)?, "preview":r.get::<_,String>(3)?,
            "stamp":r.get::<_,i64>(4)?, "seen":r.get::<_,bool>(5)?,
            "star":r.get::<_,bool>(6)?, "files":r.get::<_,i64>(7)?,
            "recipients":r.get::<_,Option<String>>(8)?,
            "draft":r.get::<_,bool>(9)?, "slot":r.get::<_,Option<i64>>(10)?,
            "localIds":local::folder_ids(r,11)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    Ok(json!({"rows":rows,"more":more,"total":total,"added":added}))
}

pub fn row(db: &Connection, id: i64) -> Result<Value> {
    let value = db
        .query_row(
            "SELECT m.id,m.sender,m.subject,m.preview,m.stamp,m.seen,m.star,m.files,i.recipients,
                    EXISTS(SELECT 1 FROM draft d WHERE d.mail_id=m.id),m.slot,m.local_ids
             FROM mail_location m LEFT JOIN sent_info i ON i.mail_id=m.id WHERE m.id=?",
            [id],
            |r| {
                Ok(json!({
                    "id":r.get::<_,i64>(0)?, "sender":r.get::<_,String>(1)?,
                    "subject":r.get::<_,String>(2)?, "preview":r.get::<_,String>(3)?,
                    "stamp":r.get::<_,i64>(4)?, "seen":r.get::<_,bool>(5)?,
                    "star":r.get::<_,bool>(6)?, "files":r.get::<_,i64>(7)?,
                    "recipients":r.get::<_,Option<String>>(8)?,
                    "draft":r.get::<_,bool>(9)?, "slot":r.get::<_,Option<i64>>(10)?,
            "localIds":local::folder_ids(r,11)?
                }))
            },
        )
        .optional()?;
    Ok(value.unwrap_or(Value::Null))
}

impl Store {
    pub fn saved_searches(&self) -> Result<Value> {
        let db = self.db()?;
        let mut stmt =
            db.prepare("SELECT id,name,query FROM saved_search ORDER BY name COLLATE NOCASE")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(json!({
                    "id":r.get::<_,i64>(0)?,
                    "name":r.get::<_,String>(1)?,
                    "query":r.get::<_,String>(2)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!(rows))
    }

    pub fn save_search(&self, p: &Value) -> Result<Value> {
        let name = p["name"].as_str().unwrap_or_default().trim();
        ensure!(!name.is_empty(), "请输入搜索条件名称");
        let query = p["query"].as_str().unwrap_or_default();
        serde_json::from_str::<Value>(query).context("搜索条件格式无效")?;
        let db = self.db()?;
        db.execute(
            "INSERT INTO saved_search(name,query) VALUES(?,?)
             ON CONFLICT(name) DO UPDATE SET query=excluded.query",
            params![name, query],
        )?;
        self.saved_searches()
    }

    pub fn delete_search(&self, p: &Value) -> Result<()> {
        let id = p["id"].as_i64().context("搜索条件不存在")?;
        self.db()?
            .execute("DELETE FROM saved_search WHERE id=?", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mailbox() -> Result<Connection> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("schema.sql"))?;
        db.execute_batch(
            "INSERT INTO folder VALUES(1,'INBOX','收件箱',1);
             WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<125)
             INSERT INTO mail(id,folder,validity,uid,sender,subject,preview,stamp,seen,star,files)
             SELECT i,1,1,i,'Alice','Test','preview',1000+i/10,0,1,1 FROM seq;
             INSERT INTO mail_fts(rowid,content) SELECT id,'test message' FROM mail;",
        )?;
        Ok(db)
    }

    #[test]
    fn cursor_survives_insert_and_deleted_boundary() -> Result<()> {
        let db = mailbox()?;
        let first = list(&db, &json!({}), false)?;
        assert_eq!(first["total"], 125);
        assert_eq!(first["rows"][49]["id"], 76);
        db.execute_batch("DELETE FROM mail WHERE id=76;
            INSERT INTO mail(folder,validity,uid,sender,subject,preview,stamp,seen,star,files)
            VALUES(1,1,126,'Bob','new','new',1012,0,0,0);")?;
        let next = list(&db, &json!({"before":first["rows"][49]}), false)?;
        assert_eq!(next["rows"][0]["id"], 75);
        assert_eq!(next["rows"][49]["id"], 26);
        let last = list(&db, &json!({"before":next["rows"][49]}), false)?;
        assert_eq!(last["rows"].as_array().unwrap().len(), 25);
        assert_eq!(last["more"], false);
        let refreshed = list(&db, &json!({"head":first["rows"][0],"loaded":100}), false)?;
        assert_eq!(refreshed["added"], 1);
        assert_eq!(refreshed["rows"][0]["id"], 126);
        assert_eq!(refreshed["rows"].as_array().unwrap().len(), 101);
        Ok(())
    }

    #[test]
    fn search_and_selection_share_filters_but_not_cursor() -> Result<()> {
        let db = mailbox()?;
        let mut filter = json!({"q":"test me","folder":-4,"star":true,"unread":true,
            "attach":true,"from":"ali","to":"message","dateFrom":1001,"dateTo":1010});
        let first = list(&db, &filter, false)?;
        assert_eq!(first["total"], 100);
        filter["before"] = first["rows"][49].clone();
        let second = list(&db, &filter, false)?;
        assert_eq!(second["more"], false);
        assert_eq!(second["rows"][49]["id"], 10);
        assert_eq!(list(&db, &filter, true)?.as_array().unwrap().len(), 100);
        filter["q"] = json!("missing");
        assert_eq!(list(&db, &filter, false)?["rows"], json!([]));
        Ok(())
    }
}
