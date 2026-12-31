use super::*;
use imap::{types::Flag, Session};
use imap_proto::NameAttribute;
use mail_parser::MessageParser;
use rusqlite::OptionalExtension;

type Client = Session<imap::Connection>;

#[derive(Default)]
pub struct Folders {
    pub names: Vec<String>,
    pub sources: Vec<String>,
    pub target: Option<String>,
    pub automatic: Option<String>,
    pub draft: Option<String>,
    pub trash: Option<String>,
    pub junk: Option<String>,
    pub archive: Option<String>,
}
pub fn discover(s: &mut Client, preferred: &str) -> Result<Folders> {
    let mut names = Vec::new();
    let mut special = None;
    let mut sources = Vec::new();
    let mut draft = None;
    let mut trash = None;
    let mut junk = None;
    let mut archive = None;
    for n in s.list(Some(""), Some("*"))?.iter() {
        if n.attributes().contains(&NameAttribute::NoSelect) {
            continue;
        }
        let name = n.name().to_string();
        if n.attributes().contains(&NameAttribute::Sent) {
            special = Some(name.clone());
            sources.push(name.clone());
        }
        if n.attributes().contains(&NameAttribute::Drafts) {
            draft = Some(name.clone());
        }
        if n.attributes().contains(&NameAttribute::Trash) {
            trash = Some(name.clone());
        }
        if n.attributes().contains(&NameAttribute::Junk) {
            junk = Some(name.clone());
        }
        if n.attributes().contains(&NameAttribute::Archive) {
            archive = Some(name.clone());
        }
        let leaf = n
            .delimiter()
            .filter(|d| !d.is_empty())
            .and_then(|d| name.rsplit(d).next())
            .unwrap_or(&name);
        let label = utf7_imap::decode_utf7_imap(leaf.into()).to_lowercase();
        match label.as_str() {
            "draft" | "drafts" | "草稿" | "草稿箱" => {
                draft.get_or_insert_with(|| name.clone());
            }
            "trash" | "deleted" | "deleted items" | "deleted messages" | "已删除"
            | "已删除邮件" | "回收站" | "废件箱" | "废纸篓" => {
                trash.get_or_insert_with(|| name.clone());
            }
            "spam" | "junk" | "junk email" | "junk e-mail" | "bulk mail" | "垃圾邮件"
            | "垃圾箱" => {
                junk.get_or_insert_with(|| name.clone());
            }
            "archive" | "archives" | "归档" | "归档邮件" | "存档" => {
                archive.get_or_insert_with(|| name.clone());
            }
            _ => {}
        }
        if matches!(
            label.as_str(),
            "sent"
                | "sent messages"
                | "sentitems"
                | "sentmail"
                | "sent box"
                | "sentbox"
                | "已发邮件"
                | "已发件"
                | "发件箱备份"
                | "已发送的邮件箱"
                | "已发送邮件箱"
                | "寄件备份"
                | "已傳送"
                | "sent items"
                | "sent mail"
                | "已发送"
                | "已发送邮件"
                | "已发送的邮件"
                | "发件备份"
                | "寄件備份"
                | "已傳送郵件"
                | "已寄出"
        ) && !sources.contains(&name)
        {
            sources.push(name.clone());
        }
        names.push(name);
    }
    let automatic = special.or_else(|| sources.first().cloned());
    let target = if preferred.is_empty() {
        automatic.clone()
    } else {
        names
            .iter()
            .find(|n| !n.eq_ignore_ascii_case("INBOX") && *n == preferred)
            .cloned()
    };
    if let Some(n) = &target {
        if !sources.contains(n) {
            sources.push(n.clone());
        }
    }
    Ok(Folders {
        names,
        sources,
        target,
        automatic,
        draft,
        trash,
        junk,
        archive,
    })
}

pub fn save_roles(db: &Connection, folders: &Folders) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM special_folder", [])?;
    for (role, name) in [
        ("draft", &folders.draft),
        ("trash", &folders.trash),
        ("junk", &folders.junk),
        ("archive", &folders.archive),
    ] {
        if let Some(name) = name {
            tx.execute(
                "INSERT OR REPLACE INTO special_folder(role,name) VALUES(?,?)",
                params![role, name],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

impl Store {
    pub fn index_sent(&self, db: &Connection, folder: i64, validity: u32) -> Result<()> {
        use std::io::Read;
        let mut stmt=db.prepare("SELECT id,file FROM mail WHERE folder=? AND validity=? AND id NOT IN (SELECT mail_id FROM sent_info) ORDER BY stamp DESC")?;
        let rows = stmt
            .query_map(params![folder, validity], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let parser = MessageParser::default();
        for chunk in rows.chunks(100) {
            if self.job.stop.load(Ordering::SeqCst) {
                break;
            }
            let mut results = Vec::new();
            for (id, file) in chunk {
                let path = self
                    .root
                    .join("eml")
                    .join(format!("{}.eml", uuid::Uuid::parse_str(file)?));
                let Ok(input) = fs::File::open(path) else {
                    continue;
                };
                let mut bytes = Vec::new();
                input.take(64 * 1024).read_to_end(&mut bytes)?;
                if let Some(m) = parser.parse_headers(&bytes) {
                    results.push((
                        *id,
                        m.message_id().unwrap_or_default().to_owned(),
                        message::addresses(m.to()).join(", "),
                    ));
                }
            }
            let tx = db.unchecked_transaction()?;
            for (id, mid, to) in results {
                tx.execute(
                    "INSERT OR IGNORE INTO sent_info VALUES(?,?,?)",
                    params![id, mid, to],
                )?;
            }
            tx.commit()?;
            self.job.changed();
        }
        Ok(())
    }
    fn keep_sent(&self, raw: &[u8], mid: &str, a: &Account) -> Result<()> {
        let m = MessageParser::default()
            .parse(raw)
            .context("无法解析已发送邮件")?;
        let to = message::addresses(m.to()).join(", ");
        let file = uuid::Uuid::new_v4().to_string();
        fs::write(self.root.join("eml").join(format!("{file}.eml")), raw)?;
        let db = self.db()?;
        let tx = write_transaction(&db)?;
        // A server-side copy may already have arrived while SMTP was completing.
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sent_info WHERE mid=?)",
            [mid],
            |r| r.get::<_, bool>(0),
        )? {
            tx.execute("INSERT INTO mail(folder,validity,file,sender,subject,preview,stamp,seen,star,files)
 VALUES(-1,0,?,?,?,?,unixepoch(),1,0,?)",
 params![file,a.email,m.subject().unwrap_or_default(),m.body_preview(180).unwrap_or_default().into_owned(),m.attachment_count() as i64])?;
            tx.execute(
                "INSERT INTO sent_info VALUES(?,?,?)",
                params![tx.last_insert_rowid(), mid, to],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn upload_sent(&self, raw: &[u8], mid: &str, a: &Account) -> Result<()> {
        let mut s = sync::login(a, &self.password(a)?)?;
        let folders = discover(&mut s, &a.sent)?;
        let name = folders.target.context("没有识别到已发送文件夹")?;
        // Automatic server filing may use a different folder from the preferred one.
        for source in folders.sources {
            s.examine(&source)?;
            if !s
                .uid_search(format!("HEADER Message-ID \"{mid}\""))?
                .is_empty()
            {
                let _ = s.logout();
                return Ok(());
            }
        }
        s.append(&name, raw).flag(Flag::Seen).finish()?;
        let _ = s.logout();
        Ok(())
    }

    pub fn archive(&self, raw: &[u8], mid: &str, a: &Account) -> String {
        let local = self.keep_sent(raw, mid, a);
        self.job.mail_written();
        self.announce();
        let remote = self.upload_sent(raw, mid, a);
        self.job.request(background::RECENT_SENT | background::FLAGS | background::INBOX);
        match (local, remote) {
            (_, Ok(())) => "邮件已发送，已归档到服务器".into(),
            (Ok(()), Err(e)) => format!("邮件已发送，本机已保存。服务器归档未确认，请勿重发。{e}"),
            (Err(_), Err(_)) => "邮件已发送，但未能确认副本保存成功，请勿重发".into(),
        }
    }
}

pub fn local_file(db: &Connection, mid: &str) -> Result<Option<String>> {
    Ok(db.query_row("SELECT m.file FROM mail m JOIN sent_info i ON i.mail_id=m.id WHERE m.folder=-1 AND i.mid=?",[mid],|r|r.get(0)).optional()?)
}

// Reuse the local row so selection and any queued flag edits survive the handover.
pub fn reconcile(
    tx: &rusqlite::Transaction,
    folder: i64,
    validity: u32,
    uid: u32,
    mid: &str,
) -> Result<()> {
    if !mid.is_empty() {
        let local:Option<i64>=tx.query_row("SELECT m.id FROM mail m JOIN sent_info i ON i.mail_id=m.id WHERE m.folder=-1 AND i.mid=?",[mid],|r|r.get(0)).optional()?;
        if let Some(id) = local {
            tx.execute(
                "UPDATE mail SET folder=?,validity=?,uid=? WHERE id=?",
                params![folder, validity, uid, id],
            )?;
        }
    }
    Ok(())
}
