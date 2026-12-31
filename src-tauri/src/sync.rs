use super::*;
use imap::{types::Flag, ClientBuilder, ConnectionMode, Session};
use mail_parser::MessageParser;
use rusqlite::OptionalExtension;
use std::collections::{HashMap, HashSet};

pub fn folder_label(name: &str) -> String {
    let decoded = utf7_imap::decode_utf7_imap(name.to_owned());
    if let Some(label) = translate_folder(&decoded) {
        return label.into();
    }
    if let Some((prefix, leaf)) = decoded
        .rsplit_once(|c| matches!(c, '/' | '\\' | '.'))
        .filter(|(prefix, _)| !prefix.is_empty())
    {
        if let Some(label) = translate_folder(leaf) {
            let separator = decoded[prefix.len()..].chars().next().unwrap_or_default();
            return format!("{prefix}{separator}{label}");
        }
    }
    decoded
}

fn translate_folder(name: &str) -> Option<&'static str> {
    match name.trim().to_lowercase().as_str() {
        "inbox" | "收件箱" => Some("收件箱"),
        "archive" | "archives" | "归档" | "归档邮件" | "存档" => Some("归档"),
        "draft" | "drafts" | "草稿" | "草稿箱" => Some("草稿箱"),
        "outbox" | "发件箱" => Some("发件箱"),
        "spam" | "junk" | "junk email" | "junk e-mail" | "bulk mail" | "垃圾邮件" | "垃圾箱" => {
            Some("垃圾邮件")
        }
        "trash" | "deleted" | "deleted items" | "deleted messages" | "已删除" | "已删除邮件"
        | "回收站" | "废件箱" | "废纸篓" => Some("已删除"),
        "template" | "templates" | "模板" => Some("模板"),
        "note" | "notes" | "备忘录" => Some("备忘录"),
        "all mail" | "所有邮件" => Some("所有邮件"),
        "starred" | "星标" | "星标邮件" => Some("星标邮件"),
        "important" | "重要邮件" => Some("重要邮件"),
        _ => None,
    }
}

fn uid_set(ids: &[u32]) -> String {
    ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

// The IMAP client buffers each response. Isolate large or unknown-size messages.
const MAX_BYTES: u64 = 6 * 1024 * 1024;
const MAX_MESSAGES: usize = 24;

fn batch_len(ids: &[u32], sizes: &HashMap<u32, u32>) -> usize {
    let mut bytes = 0u64;
    ids.iter()
        .take(MAX_MESSAGES)
        .take_while(|uid| {
            bytes += sizes
                .get(*uid)
                .copied()
                .map(u64::from)
                .unwrap_or(MAX_BYTES + 1);
            bytes <= MAX_BYTES
        })
        .count()
        .max(1)
}

pub fn login(a: &Account, pw: &str) -> Result<Session<imap::Connection>> {
    let c = ClientBuilder::new(&a.host, a.port)
        .mode(if a.start {
            ConnectionMode::StartTls
        } else {
            ConnectionMode::Tls
        })
        .connect()
        .context("IMAP 安全连接失败，请检查主机、端口和证书")?;
    let mut session = c
        .login(&a.login, pw)
        .map_err(|_| anyhow::anyhow!("IMAP 登录失败，请检查账号及密码"))?;
    identify_client(&mut session, &a.host)?;
    Ok(session)
}

fn identify_client<T: std::io::Read + std::io::Write>(
    session: &mut Session<T>,
    host: &str,
) -> Result<()> {
    // NetEase may reject EXAMINE/SELECT without a post-login RFC 2971 ID.
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if !["163.com", "126.com", "yeah.net", "188.com"]
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
    {
        return Ok(());
    }
    let command = format!(
        r#"ID ("name" "FurtherMail" "version" "{}" "vendor" "furtherhm" "os" "{}")"#,
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    );
    match session.run_command_and_check_ok(command) {
        // Older servers may decline the optional extension but still allow mail access.
        Ok(()) | Err(imap::Error::Bad(_) | imap::Error::No(_)) => Ok(()),
        Err(e) => Err(e).context("发送 IMAP 客户端标识失败"),
    }
}

#[cfg(test)]
mod id_tests {
    use super::identify_client;
    use std::io::{self, Read, Write};

    struct Mock<'a> {
        replies: &'a [u8],
        commands: &'a mut Vec<u8>,
    }

    impl Read for Mock<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.replies.read(buf)
        }
    }

    impl Write for Mock<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.commands.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn exchange(host: &str, replies: &str) -> String {
        let mut commands = Vec::new();
        let replies = format!("* OK ready\r\na1 OK login\r\n{replies}");
        let mut client = imap::Client::new(Mock {
            replies: replies.as_bytes(),
            commands: &mut commands,
        });
        client.read_greeting().unwrap();
        let mut session = client.login("user", "test").map_err(|(e, _)| e).unwrap();
        identify_client(&mut session, host).unwrap();
        session.examine("INBOX").unwrap();
        drop(session);
        String::from_utf8(commands).unwrap()
    }

    #[test]
    fn netease_id_precedes_examine() {
        let commands = exchange(
            "IMAP.163.COM.",
            "* ID (\"name\" \"server\")\r\na2 OK ID completed\r\na3 OK examined\r\n",
        );
        let mut lines = commands.lines();
        assert!(lines.next().unwrap().starts_with("a1 LOGIN "));
        assert_eq!(
            lines.next().unwrap(),
            format!(
                r#"a2 ID ("name" "FurtherMail" "version" "{}" "vendor" "furtherhm" "os" "{}")"#,
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS
            )
        );
        assert!(lines.next().unwrap().starts_with("a3 EXAMINE "));
    }

    #[test]
    fn optional_id_does_not_block_other_sessions() {
        let commands = exchange("other163.com", "a2 OK examined\r\n");
        assert!(commands.contains("a2 EXAMINE "));
        for status in ["BAD", "NO"] {
            let replies = format!("a2 {status} unsupported\r\na3 OK examined\r\n");
            assert!(exchange("imap.126.com", &replies).contains("a3 EXAMINE "));
        }
    }
}

const UPSERT_MAIL: &str =
    "INSERT INTO mail(folder,validity,uid,file,sender,subject,preview,stamp,seen,star,files)
     VALUES(?,?,?,?,?,?,?,?,?,?,?)
     ON CONFLICT(folder,validity,uid) DO UPDATE SET file=excluded.file";

#[cfg(test)]
mod index_tests {
    use super::UPSERT_MAIL;
    use rusqlite::{params, Connection, Result};

    fn sync_file(db: &Connection, file: &str) -> Result<()> {
        db.execute(
            UPSERT_MAIL,
            params![1, 1, 7, file, "sender", "subject", "preview", 1, 0, 0, 0],
        )?;
        Ok(())
    }

    #[test]
    fn repeated_sync_keeps_one_ready_index_job() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("schema.sql"))?;
        sync_file(&db, "first.eml")?;
        sync_file(&db, "second.eml")?;
        sync_file(&db, "second.eml")?;
        let counts: (i64, i64, i64) = db.query_row(
            "SELECT (SELECT count(*) FROM mail), (SELECT count(*) FROM index_queue),
                    count(*) FROM mail JOIN index_queue USING(id)
             WHERE file='second.eml' AND failed=0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        assert_eq!(counts, (1, 1, 1));
        Ok(())
    }

    #[test]
    fn upgrade_replaces_old_trigger_and_retries_failed_index() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("schema.sql"))?;
        sync_file(&db, "first.eml")?;
        db.execute_batch(
            "DROP TRIGGER index_repaired;
             CREATE TRIGGER index_repaired AFTER UPDATE OF file ON mail
             WHEN old.file<>new.file BEGIN
                 DELETE FROM mail_fts WHERE rowid=old.id;
                 INSERT OR REPLACE INTO index_queue(id) VALUES(new.id);
             END;",
        )?;
        db.execute_batch(include_str!("schema.sql"))?;
        db.execute_batch(
            "UPDATE index_queue SET failed=1;
             INSERT INTO mail_fts(rowid,content) SELECT id,'old text' FROM mail;",
        )?;
        sync_file(&db, "repaired.eml")?;
        let ready: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM mail JOIN index_queue USING(id)
                           WHERE file='repaired.eml' AND failed=0)
                AND NOT EXISTS(SELECT 1 FROM mail_fts)",
            [],
            |r| r.get(0),
        )?;
        assert!(ready);
        Ok(())
    }
}

impl Store {
    pub fn sync(&self, mask: u8) -> Result<String> {
        self.sync_folders(mask, None)
    }
    pub fn sync_folders(&self, mask: u8, selected_source: Option<&str>) -> Result<String> {
        use background::{FULL, INBOX, RECENT_SENT, SENT};
        let recent = mask & (FULL | SENT) == 0;
        let full = mask & FULL != 0;
        let sent_only = mask & (FULL | INBOX) == 0;
        let a = self.account()?;
        let mut s = login(&a, &self.password(&a)?)?;
        let db = self.db()?;
        let discovering = full || mask & SENT != 0;
        let discovered = if discovering {
            sent::discover(&mut s, &a.sent)?
        } else {
            // Reuse discovered roles between full checks. No folder rewrites on idle polls.
            let mut names = vec!["INBOX".to_owned()];
            let mut sources = Vec::new();
            if mask & RECENT_SENT != 0 {
                let mut stmt = db.prepare("SELECT name FROM sent_source")?;
                sources = stmt.query_map([], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                names.extend(sources.iter().cloned());
            }
            sent::Folders {
                names, sources,
                ..Default::default()
            }
        };
        if discovering {
            sent::save_roles(&db, &discovered)?;
        }
        let sent::Folders {
            mut names, target, automatic, sources, draft, trash, junk, archive,
        } = discovered;
        // Keep fallback choices separate from the folders we actually sync.
        let alternatives: Vec<_> = if discovering && automatic.is_none() {
            names.iter().filter(|name| {
                !name.eq_ignore_ascii_case("INBOX")
                    && !sources.contains(name)
                    && [&draft, &trash, &junk, &archive].iter().all(|role| role.as_ref() != Some(*name))
            }).map(|name| json!({
                "key": name, "label": utf7_imap::decode_utf7_imap(name.clone())
            })).collect()
        } else {
            Vec::new()
        };
        // Discover special-use roles, but do not mirror other IMAP folders.
        names.retain(|name| {
            name.eq_ignore_ascii_case("INBOX") || sources.contains(name)
                || draft.as_ref() == Some(name) || trash.as_ref() == Some(name)
                || junk.as_ref() == Some(name)
        });
        if discovering {
            let tx = db.unchecked_transaction()?;
            let discovery = json!({
                "preferred": a.sent,
                "automatic": automatic.map(utf7_imap::decode_utf7_imap),
                "alternatives": alternatives,
            });
            tx.execute("INSERT OR REPLACE INTO setting(key,value) VALUES('sent_discovery',?)",
                       [discovery.to_string()])?;
            if let Some(name) = &target {
                tx.execute("INSERT OR REPLACE INTO sent_folder VALUES(1,?)", [name])?;
            } else {
                tx.execute("DELETE FROM sent_folder", [])?;
            }
            tx.execute("DELETE FROM sent_source", [])?;
            for source in &sources {
                tx.execute("INSERT OR IGNORE INTO sent_source VALUES(?)", [source])?;
            }
            for name in names.iter().filter(|n| !n.eq_ignore_ascii_case("INBOX")) {
                let label = folder_label(name);
                tx.execute("INSERT INTO folder(id,name,title,validity) VALUES((SELECT coalesce(max(id),0)+1 FROM folder WHERE id>0),?,?,NULL) ON CONFLICT(name) DO UPDATE SET title=excluded.title",params![name,label])?;
            }
            tx.commit()?;
            self.job.changed();
            // Report totals for all sources even while another folder is downloading.
            for source in &sources {
                if let Ok(status) = s.status(source, "(MESSAGES)") {
                    db.execute(
                        "INSERT OR REPLACE INTO sent_progress VALUES(?,?)",
                        params![source, status.exists],
                    )?;
                }
            }
        }
        if !full {
            names.retain(|name| {
                (mask & INBOX != 0 && name.eq_ignore_ascii_case("INBOX"))
                    || (mask & (SENT | RECENT_SENT) != 0
                        && sources.contains(name)
                        && selected_source
                            .is_none_or(|label| utf7_imap::decode_utf7_imap(name.clone()) == label))
            });
            if sent_only && sources.is_empty() {
                let _ = s.logout();
                return Ok("未识别已发送目录，请在账户设置中指定".to_string());
            }
        }
        names.sort_by_key(|name| {
            if sources.contains(name) {
                0
            } else if name.eq_ignore_ascii_case("INBOX") {
                1
            } else {
                2
            }
        });
        ensure!(!names.is_empty(), "没有可读取的文件夹");
        let mut cached: HashSet<String> = if recent {
            HashSet::new()
        } else {
            fs::read_dir(self.root.join("eml"))?
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().to_str()?.strip_suffix(".eml").map(String::from))
                .collect()
        };
        let mut added = 0;
        let mut failed = 0;
        // Give each primary folder a first page before draining its history.
        let mut work = std::collections::VecDeque::new();
        let paired = !recent && (names.len() > 1 && sources.len() > 1
            || (!sources.is_empty() && names.iter().any(|n| n.eq_ignore_ascii_case("INBOX"))));
        if paired {
            for name in names
                .iter()
                .filter(|n| sources.contains(*n) || n.eq_ignore_ascii_case("INBOX"))
            {
                work.push_back((name.clone(), true));
            }
        }
        work.extend(names.into_iter().map(|name| (name, false)));
        let mut finished = HashSet::new();
        for (mut name, first_page) in work {
            if finished.contains(&name) {
                continue;
            }
            let original = name.clone();
            if self.job.stop.load(Ordering::SeqCst) {
                break;
            }
            if self.job.flags_pending() {
                self.job.request(mask & (FULL | INBOX | SENT | RECENT_SENT));
                break;
            }
            let inbox = name.eq_ignore_ascii_case("INBOX");
            if inbox {
                name = db
                    .query_row(
                        "SELECT name FROM folder WHERE lower(name)='inbox' LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(name);
            }
            let is_sent = sources.contains(&name);
            let is_draft = draft.as_deref().is_some_and(|n| n == name);
            let title = if is_sent {
                format!("已发送 · {}", utf7_imap::decode_utf7_imap(name.clone()))
            } else if inbox {
                "收件箱".into()
            } else {
                folder_label(&name)
            };
            self.job.show(format!("检查 {title}…"));
            let mb = match s.examine(&name) {
                Ok(m) => m,
                Err(imap::Error::No(_)) if !inbox => {
                    failed += 1;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let validity = mb.uid_validity.context("服务器未提供 UIDVALIDITY")?;
            // Keep previous generations locally. Never apply stale UIDs to a new mailbox.
            let folder: i64 = if recent {
                let folder = db.query_row("SELECT id FROM folder WHERE name=? AND validity=?",
                    params![name, validity], |r| r.get(0)).optional()?;
                let Some(folder) = folder else {
                    // Never compare UIDs from different mailbox generations.
                    self.job.request(FULL);
                    break;
                };
                folder
            } else {
                db.query_row(
                    "INSERT INTO folder(id,name,title,validity) VALUES((SELECT coalesce(max(id),0)+1 FROM folder WHERE id>0),?,?,?)
 ON CONFLICT(name) DO UPDATE SET validity=excluded.validity,title=excluded.title RETURNING id",
                    params![name, if is_sent { utf7_imap::decode_utf7_imap(name.clone()) } else { title.clone() }, validity],
                    |r| r.get(0),
                )?
            };
            if is_sent && !recent {
                db.execute(
                    "INSERT OR REPLACE INTO sent_progress VALUES(?,?)",
                    params![name, mb.exists],
                )?;
                self.index_sent(&db, folder, validity)?;
            }
            let mut known = HashMap::new();
            let remote = if recent {
                let last: u32 = db.query_row(
                    "SELECT coalesce(max(uid),0) FROM mail WHERE folder=? AND validity=?",
                    params![folder, validity], |r| r.get(0))?;
                if mb.exists == 0 || last == u32::MAX || mb.uid_next.is_some_and(|n| n <= last + 1) {
                    continue;
                }
                // An IMAP range ending in * can include the last UID even when no newer UID exists.
                let ids: Vec<u32> = s.uid_search(format!("UID {}:*", last + 1))?
                    .into_iter().filter(|uid| *uid > last).collect();
                if ids.is_empty() { continue; }
                ids
            } else {
                let mut stmt = db.prepare("SELECT uid,file,seen,star FROM mail WHERE folder=? AND validity=?")?;
                let entries = stmt.query_map(params![folder, validity], |r| {
                    Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?))
                })?;
                for entry in entries {
                    let (uid, file, seen, star) = entry?;
                    known.insert(uid, (seen, star, cached.contains(&file)));
                }
                if mb.exists == 0 { Vec::new() } else { flags::pull(&db, &mut s, folder, validity, &known)? }
            };
            let high = remote.iter().copied().max().unwrap_or_default();
            let baseline = if inbox {
                db.execute(
                    "INSERT OR IGNORE INTO inbox_cursor VALUES(?,?)",
                    params![validity, high],
                )?;
                db.query_row(
                    "SELECT last_uid FROM inbox_cursor WHERE validity=?",
                    [validity],
                    |r| r.get::<_, u32>(0),
                )?
            } else {
                u32::MAX
            };
            let rules = if inbox { rules::load(&db)? } else { Vec::new() };
            let mut new_count = 0;
            let mut new_mail_id: Option<i64> = None;
            let mut new_unread_uid: Option<u32> = None;
            let mut newest = baseline;
            let mut ids = remote
                .into_iter()
                .filter(|id| !known.get(id).is_some_and(|(_, _, cached)| *cached))
                .collect::<Vec<_>>();
            // Process new UIDs in order so interruption cannot skip earlier rule matches.
            ids.sort_unstable_by_key(|&uid| if uid > baseline { (0, uid) } else { (1, u32::MAX - uid) });
            if first_page {
                if ids.len() <= MAX_MESSAGES {
                    finished.insert(original);
                } else {
                    ids.truncate(MAX_MESSAGES);
                }
            }
            let mut done = 0;
            let mut interrupted = false;
            let parser = MessageParser::default();
            'windows: for window in ids.chunks(160) {
                if self.job.stop.load(Ordering::SeqCst) {
                    break;
                }
                self.job
                    .show(format!("{title} · 获取邮件大小 {done}/{}", ids.len()));
                let mut sizes = HashMap::new();
                if window.len() > 1 {
                    match s.uid_fetch(uid_set(window), "(UID RFC822.SIZE)") {
                        Ok(metadata) => {
                            for entry in metadata.iter() {
                                if let (Some(uid), Some(size)) = (entry.uid, entry.size) {
                                    sizes.insert(uid, size);
                                }
                            }
                        }
                        Err(imap::Error::Bad(_) | imap::Error::No(_)) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                let mut remaining = window;
                while !remaining.is_empty() {
                    if self.job.stop.load(Ordering::SeqCst) {
                        break 'windows;
                    }
                    let len = batch_len(remaining, &sizes);
                    let (batch, rest) = remaining.split_at(len);
                    self.job.show(format!(
                        "{title} · 已处理 {done}/{} · 正在下载 {len} 封",
                        ids.len()
                    ));
                    let items =
                        match s.uid_fetch(uid_set(batch), "(UID FLAGS INTERNALDATE BODY.PEEK[])") {
                            Ok(items) => items,
                            Err(imap::Error::Bad(_) | imap::Error::No(_)) if len > 1 => {
                                // Retry this window one message at a time if the server rejects multi-fetch.
                                sizes.clear();
                                continue;
                            }
                            Err(e) => return Err(e.into()),
                        };
                    let mut rows = Vec::with_capacity(len);
                    let mut received = HashSet::new();
                    let mut sent_rows = Vec::new();
                    let mut draft_rows = Vec::new();
                    let mut actions = Vec::new();
                    for item in items.iter() {
                        let (Some(uid), Some(raw)) = (item.uid, item.body()) else {
                            continue;
                        };
                        if !batch.contains(&uid) || !received.insert(uid) {
                            continue;
                        }
                        let Some(m) = parser.parse(raw) else {
                            continue;
                        };
                        let mut seen = flags::has(item.flags(), &Flag::Seen);
                        let mut star = flags::has(item.flags(), &Flag::Flagged);
                        if uid > baseline {
                            newest = newest.max(uid);
                            let mut mute = false;
                            if let Some(action) = rules::matching_actions(&rules, &m) {
                                seen |= action.seen;
                                star |= action.star;
                                mute = action.mute;
                                actions.push((uid, action));
                            }
                            if !seen && !mute {
                                new_count += 1;
                                if new_unread_uid.is_none_or(|last| uid > last) {
                                    new_mail_id = None;
                                    new_unread_uid = Some(uid);
                                }
                            }
                        }
                        let mut local_file = None;
                        if is_sent {
                            let mid = m
                                .message_id()
                                .unwrap_or_default()
                                .trim_matches(['<', '>'])
                                .to_owned();
                            if !mid.is_empty() {
                                local_file = sent::local_file(&db, &mid)?
                                    .filter(|file| cached.contains(file) || (recent &&
                                        uuid::Uuid::parse_str(file).is_ok_and(|id|
                                            self.root.join("eml").join(format!("{id}.eml")).is_file())));
                            }
                            sent_rows.push((uid, mid, message::addresses(m.to()).join(", ")));
                        }
                        if is_draft {
                            let mid = m
                                .message_id()
                                .unwrap_or_default()
                                .trim_matches(['<', '>'])
                                .to_owned();
                            if !mid.is_empty() {
                                let found: Option<String> = db
                                    .query_row(
                                        "SELECT m.file FROM mail m JOIN draft d ON d.mail_id=m.id WHERE d.message_id=?",
                                        [&mid],
                                        |r| r.get(0),
                                    )
                                    .optional()?;
                                if found.as_ref().is_some_and(|f| cached.contains(f)) {
                                    local_file = found;
                                }
                                draft_rows.push((uid, mid));
                            }
                        }
                        let file = if let Some(file) = local_file {
                            file
                        } else {
                            let file = uuid::Uuid::new_v4().to_string();
                            let path = self.root.join("eml").join(format!("{file}.eml"));
                            fs::write(&path, raw)?;
                            if paired { cached.insert(file.clone()); }
                            file
                        };
                        let sender = m
                            .from()
                            .and_then(|f| f.iter().next())
                            .map(|v| match v.name() {
                                Some(n) => format!("{} <{}>", n, v.address().unwrap_or_default()),
                                None => v.address().unwrap_or_default().into(),
                            })
                            .unwrap_or_default();
                        let stamp = item
                            .internal_date()
                            .map(|d| d.timestamp())
                            .or_else(|| m.date().map(|d| d.to_timestamp()))
                            .unwrap_or_default();
                        rows.push(rusqlite::params_from_iter::<Vec<rusqlite::types::Value>>(
                            vec![
                                folder.into(),
                                validity.into(),
                                uid.into(),
                                file.into(),
                                sender.into(),
                                m.subject().unwrap_or("（无主题）").to_owned().into(),
                                m.body_preview(180).unwrap_or_default().into_owned().into(),
                                stamp.into(),
                                seen.into(),
                                star.into(),
                                (m.attachment_count() as i64).into(),
                            ],
                        ));
                    }
                    let count = rows.len();
                    // Keep network and file I/O outside the SQLite write transaction.
                    let tx = write_transaction(&db)?;
                    {
                        for (uid, mid, _) in &sent_rows {
                            sent::reconcile(&tx, folder, validity, *uid, mid)?;
                        }
                        for (uid, mid) in &draft_rows {
                            tx.execute(
                                "UPDATE mail SET folder=?,validity=?,uid=? WHERE folder=-2 AND id=(SELECT mail_id FROM draft WHERE message_id=?)",
                                params![folder, validity, *uid, mid],
                            )?;
                        }
                        let mut insert = tx.prepare_cached(UPSERT_MAIL)?;
                        for row in rows {
                            insert.execute(row)?;
                        }
                    }
                    for (uid, mid, to) in sent_rows {
                        tx.execute(
                            "INSERT OR REPLACE INTO sent_info(mail_id,mid,recipients)
 SELECT id,?,? FROM mail WHERE folder=? AND validity=? AND uid=?",
                            params![mid, to, folder, validity, uid],
                        )?;
                    }
                    for (uid, action) in &actions {
                        let id = tx.query_row(
                            "SELECT id FROM mail WHERE folder=? AND validity=? AND uid=?",
                            params![folder, validity, uid],
                            |r| r.get(0),
                        )?;
                        action.queue(&tx, id)?;
                    }
                    if newest > baseline {
                        tx.execute(
                            "UPDATE inbox_cursor SET last_uid=max(last_uid,?) WHERE validity=?",
                            params![newest, validity],
                        )?;
                    }
                    tx.commit()?;
                    if !actions.is_empty() {
                        self.job.request(background::FLAGS);
                    }
                    if new_mail_id.is_none() {
                        if let Some(uid) = new_unread_uid.take() {
                            new_mail_id = db
                                .query_row(
                                    "SELECT id FROM mail WHERE folder=? AND validity=? AND uid=?",
                                    params![folder, validity, uid],
                                    |r| r.get(0),
                                )
                                .optional()?;
                        }
                    }
                    if count > 0 {
                        self.job.mail_written();
                        self.update_tray();
                    }
                    added += count;
                    failed += len - count;
                    done += len;
                    remaining = rest;
                    // Let IDLE events and new user edits run between history batches.
                    if self.job.interrupted() && new_count == 0 {
                        interrupted = true;
                        break 'windows;
                    }
                    if new_count > 0 && ids.get(done).is_none_or(|id| *id <= baseline) {
                        self.notify(new_count, new_mail_id.take());
                        new_count = 0;
                        new_unread_uid = None;
                    }
                }
            }
            if new_count > 0 {
                self.notify(new_count, new_mail_id.take());
            }
            if interrupted {
                self.job.request(mask & (FULL | INBOX | SENT | RECENT_SENT));
                break;
            }
        }
        let _ = s.logout();
        if added > 0 {
            self.announce();
        }
        Ok(format!(
            "{} · 新增 {added} 封 · 跳过 {failed} 项",
            if self.job.stop.load(Ordering::SeqCst) {
                "已暂停"
            } else if sent_only {
                "已发送同步完成"
            } else {
                "同步完成"
            }
        ))
    }
}
