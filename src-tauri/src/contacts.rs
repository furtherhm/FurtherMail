use super::*;
use mail_parser::MessageParser;

fn add_addresses(list: Option<&mail_parser::Address>, found: &mut Vec<(String, String)>) {
    let Some(list) = list else { return };
    for item in list.iter() {
        if let Some(addr) = item.address() {
            found.push((
                addr.to_string(),
                item.name().unwrap_or_default().to_string(),
            ));
        }
    }
}

pub fn current_stamp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

pub fn record(
    db: &Connection,
    entries: &[(String, String)],
    stamp: i64,
    own: Option<&str>,
) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    let mut stmt = db.prepare_cached(
        "INSERT INTO contact(email,name,manual,hidden,last_at) VALUES(?,?,0,0,?)
         ON CONFLICT(email) DO UPDATE SET
           name=CASE WHEN contact.manual=1 THEN contact.name WHEN excluded.name<>'' THEN excluded.name ELSE contact.name END,
           last_at=max(contact.last_at,excluded.last_at)",
    )?;
    for (addr, name) in entries {
        let email = addr.trim().trim_matches(['<', '>']).to_lowercase();
        if email.is_empty()
            || !email.contains('@')
            || email.parse::<lettre::Address>().is_err()
            || own.is_some_and(|v| v.eq_ignore_ascii_case(&email))
        {
            continue;
        }
        stmt.execute(params![email, name.trim(), stamp])?;
    }
    Ok(())
}

impl Store {
    pub fn start_contacts(&self) {
        let store = self.clone();
        std::thread::spawn(move || {
            // IDs are AUTOINCREMENT. Do not revisit the whole mailbox after each batch.
            let mut cursor = 0;
            let mut retry = 5;
            loop {
                if !store.job.schedule.lock().unwrap().indexing {
                    store.job.contact_wake.wait();
                    continue;
                }
                match store.scan_contacts(&mut cursor) {
                    Ok(None) => store.job.contact_wake.wait(),
                    Ok(Some(last)) => {
                        cursor = last;
                        retry = 5;
                        std::thread::sleep(Duration::from_millis(500));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_secs(retry));
                        retry = (retry * 2).min(300);
                    }
                }
            }
        });
    }

    fn scan_contacts(&self, cursor: &mut i64) -> Result<Option<i64>> {
        let db = self.db()?;
        let high: i64 = db.query_row("SELECT coalesce(max(id),0) FROM mail", [], |r| r.get(0))?;
        if high <= *cursor { return Ok(None); }
        let rows = {
            let mut stmt = db.prepare(
                "SELECT m.id,m.file,m.stamp FROM mail m
                 LEFT JOIN contact_done d ON d.mail_id=m.id
                 WHERE m.id>? AND m.id<=? AND d.mail_id IS NULL ORDER BY m.id LIMIT 16",
            )?;
            let rows = stmt
                .query_map([*cursor, high], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let Some(&(last, _, _)) = rows.last() else {
            *cursor = high;
            return Ok(None);
        };
        let own = self
            .account()
            .ok()
            .map(|a| a.email.trim().to_lowercase());
        let parser = MessageParser::default();
        let mut results = Vec::with_capacity(rows.len());
        for (id, file, stamp) in rows {
            let mut found = Vec::new();
            if let Ok(name) = uuid::Uuid::parse_str(&file) {
                let path = self.root.join("eml").join(format!("{name}.eml"));
                if let Ok(file) = fs::File::open(path) {
                    use std::io::{BufRead, BufReader, Read};
                    let mut input = BufReader::new(file.take(256 * 1024));
                    let mut raw = Vec::new();
                    loop {
                        let start = raw.len();
                        if input.read_until(b'\n', &mut raw)? == 0
                            || matches!(&raw[start..], b"\r\n" | b"\n") {
                            break;
                        }
                    }
                    if let Some(m) = parser.parse_headers(&raw) {
                        add_addresses(m.from(), &mut found);
                        add_addresses(m.to(), &mut found);
                        add_addresses(m.cc(), &mut found);
                        add_addresses(m.bcc(), &mut found);
                        add_addresses(m.reply_to(), &mut found);
                    }
                }
            }
            results.push((id, found, stamp));
        }
        let tx = db.unchecked_transaction()?;
        for (id, found, stamp) in results {
            record(&tx, &found, stamp, own.as_deref())?;
            tx.execute(
                "INSERT OR IGNORE INTO contact_done(mail_id) VALUES(?)",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(Some(last))
    }

    pub fn contacts(&self) -> Result<Value> {
        let db = self.db()?;
        let mut stmt = db.prepare(
            "SELECT email,name,note,manual FROM contact WHERE hidden=0
             ORDER BY CASE WHEN name='' THEN 1 ELSE 0 END, name COLLATE NOCASE, email COLLATE NOCASE",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(json!({
                    "email":r.get::<_,String>(0)?,
                    "name":r.get::<_,String>(1)?,
                    "note":r.get::<_,String>(2)?,
                    "manual":r.get::<_,bool>(3)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!(rows))
    }

    pub fn save_contact(&self, p: &Value) -> Result<()> {
        let email = p["email"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .trim_matches(['<', '>'])
            .to_lowercase();
        ensure!(
            !email.is_empty() && email.parse::<lettre::Address>().is_ok(),
            "请输入有效的邮箱地址"
        );
        let name = p["name"].as_str().unwrap_or_default().trim();
        let note = p["note"].as_str().unwrap_or_default().trim();
        self.db()?.execute(
            "INSERT INTO contact(email,name,note,manual,hidden,last_at) VALUES(?,?,?,1,0,unixepoch())
             ON CONFLICT(email) DO UPDATE SET name=excluded.name,note=excluded.note,manual=1,hidden=0",
            params![email, name, note],
        )?;
        Ok(())
    }

    pub fn delete_contact(&self, p: &Value) -> Result<()> {
        let email = p["email"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        self.db()?.execute(
            "UPDATE contact SET hidden=1 WHERE email=?",
            [email],
        )?;
        Ok(())
    }
}