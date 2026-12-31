use super::*;
use imap::types::Flag;
use rusqlite::OptionalExtension;

fn draft_folder(store: &Store) -> Result<Option<String>> {
    let db = store.db()?;
    Ok(db
        .query_row(
            "SELECT name FROM special_folder WHERE role='draft'",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn delete_server_draft(store: &Store, mid: &str) -> Result<()> {
    if mid.is_empty() {
        return Ok(());
    }
    let Some(folder) = draft_folder(store)? else {
        return Ok(());
    };
    let a = store.account()?;
    let mut s = sync::login(&a, &store.password(&a)?)?;
    let has_uidplus = s.capabilities()?.has_str("UIDPLUS");
    let mb = s.select(&folder)?;
    ensure!(!mb.is_read_only, "草稿箱为只读");
    let uids = s.uid_search(format!("HEADER Message-ID \"{mid}\""))?;
    for uid in &uids {
        s.uid_store(uid.to_string(), "+FLAGS (\\Deleted)")?;
        if has_uidplus {
            s.uid_expunge(uid.to_string())?;
        }
    }
    // Without UIDPLUS, leave only the targeted drafts flagged for deletion.
    let _ = s.logout();
    Ok(())
}

pub fn remove_draft(store: &Store, mail_id: i64) -> Result<bool> {
    let db = store.db()?;
    let row: Option<(String, Option<String>)> = db
        .query_row(
            "SELECT d.message_id,m.file FROM draft d LEFT JOIN mail m ON m.id=d.mail_id WHERE d.mail_id=?",
            [mail_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (mid, file) = row.context("草稿不存在")?;
    let server_deleted = delete_server_draft(store, &mid).is_ok();
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM draft WHERE mail_id=?", [mail_id])?;
    tx.execute("DELETE FROM mail WHERE id=?", [mail_id])?;
    tx.execute("DELETE FROM sent_info WHERE mail_id=?", [mail_id])?;
    tx.execute("DELETE FROM pending_flag WHERE mail_id=?", [mail_id])?;
    tx.execute("DELETE FROM contact_done WHERE mail_id=?", [mail_id])?;
    tx.commit()?;
    store.job.changed();
    if let Some(file) = file {
        if let Ok(name) = uuid::Uuid::parse_str(&file) {
            let _ = fs::remove_file(store.root.join("eml").join(format!("{name}.eml")));
        }
    }
    let _ = fs::remove_dir_all(store.root.join("drafts").join(mail_id.to_string()));
    Ok(server_deleted)
}

impl Store {
    fn upload_draft(&self, a: &Account, raw: &[u8], message_id: &str) -> Result<()> {
        let Some(folder) = draft_folder(self)? else {
            anyhow::bail!("尚未识别服务器草稿箱目录");
        };
        let mut s = sync::login(a, &self.password(a)?)?;
        let has_uidplus = s.capabilities()?.has_str("UIDPLUS");
        let mb = s.select(&folder)?;
        ensure!(!mb.is_read_only, "草稿箱为只读");
        let uids = s.uid_search(format!("HEADER Message-ID \"{message_id}\""))?;
        for uid in &uids {
            s.uid_store(uid.to_string(), "+FLAGS (\\Deleted)")?;
            if has_uidplus {
                s.uid_expunge(uid.to_string())?;
            }
        }
        if !has_uidplus && !uids.is_empty() {
            s.expunge()?;
        }
        s.append(&folder, raw)
            .flag(Flag::Draft)
            .flag(Flag::Seen)
            .finish()?;
        let _ = s.logout();
        Ok(())
    }

    pub fn save_draft(&self, p: &Value, label: &str) -> Result<Value> {
        self.persist_draft(p, label, true)
    }

    pub fn persist_draft(&self, p: &Value, label: &str, upload: bool) -> Result<Value> {
        let a = self.account()?;
        let existing: Option<(i64, String, String)> = if let Some(id) = p["draftId"].as_i64() {
            let db = self.db()?;
            db.query_row(
                "SELECT d.mail_id,d.message_id,m.file FROM draft d JOIN mail m ON m.id=d.mail_id WHERE d.mail_id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
        } else {
            None
        };
        let (existing_id, message_id, file) = match existing {
            Some((id, mid, file)) => (Some(id), mid, file),
            None => {
                let domain = a.email.rsplit('@').next().unwrap_or("furthermail.local");
                (None, format!("{}@{domain}", uuid::Uuid::new_v4()), uuid::Uuid::new_v4().to_string())
            }
        };
        let raw = self.draft_bytes(&a, p, &message_id)?;
        let mail_id = if let Some(id) = existing_id {
            id
        } else {
            let stamp = contacts::current_stamp();
            let subject = p["subject"].as_str().unwrap_or_default();
            let conn = self.db()?;
            let db = conn.unchecked_transaction()?;
            db.execute(
                "INSERT INTO mail(folder,validity,file,sender,subject,preview,stamp,seen,star,files)
                 VALUES(-2,0,?,?,?,?,?,1,0,?)",
                params![
                    file,
                    a.email,
                    if subject.is_empty() { "（无主题）" } else { subject },
                    "",
                    stamp,
                    p["files"].as_array().map(|v| v.len()).unwrap_or(0) as i64
                ],
            )?;
            let id = db.last_insert_rowid();
            db.execute(
                "INSERT INTO draft(mail_id,message_id,payload,updated) VALUES(?,?,'{}',?)",
                params![id, message_id, stamp],
            )?;
            let mut owners = self.job.draft_windows.lock().unwrap();
            db.commit()?;
            if !label.is_empty() {
                owners.insert(id, label.to_owned());
            }
            id
        };
        let text = p["text"].as_str().unwrap_or_default();
        let preview: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview: String = preview.chars().take(180).collect();
        let subject = p["subject"].as_str().unwrap_or_default();
        let stamp = contacts::current_stamp();
        let stamp_str = stamp.to_string();
        let dir = self.root.join("drafts").join(mail_id.to_string());
        let tmp = self.root.join("drafts").join(format!("{mail_id}.tmp"));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp)?;
        let mut stored_files = Vec::new();
        if let Some(files) = p["files"].as_array() {
            for (i, f) in files.iter().enumerate() {
                let path = message::PICKS
                    .lock()
                    .unwrap()
                    .get(f["token"].as_str().unwrap_or_default())
                    .cloned()
                    .context("请重新选择附件")?;
                let name = message::attachment_name(&path, f);
                let safe = format!("{}_{}", i + 1, name);
                let dest = tmp.join(&safe);
                fs::copy(&path, &dest)?;
                stored_files.push(json!({
                    "name": name,
                    "path": dest.to_string_lossy()
                }));
            }
        }
        let _ = fs::remove_dir_all(&dir);
        if tmp.exists() {
            fs::rename(&tmp, &dir)?;
        }
        for item in stored_files.iter_mut() {
            if let Some(path) = item["path"].as_str() {
                if let Some(name) = Path::new(path).file_name() {
                    item["path"] = json!(dir.join(name).to_string_lossy());
                }
            }
        }
        // Reloaded attachments can change index when a preceding file is removed.
        if let Some(files) = p["files"].as_array() {
            let mut picks = message::PICKS.lock().unwrap();
            for (f, item) in files.iter().zip(&stored_files) {
                if let (Some(token), Some(path)) = (f["token"].as_str(), item["path"].as_str()) {
                    picks.insert(token.to_owned(), PathBuf::from(path));
                }
            }
        }
        let mut payload_html = p["editorHtml"].as_str().unwrap_or_default();
        if payload_html.is_empty() {
            payload_html = p["html"].as_str().unwrap_or_default();
        }
        let payload = json!({
            "to": p["to"].as_str().unwrap_or_default(),
            "cc": p["cc"].as_str().unwrap_or_default(),
            "bcc": p["bcc"].as_str().unwrap_or_default(),
            "subject": subject,
            "html": payload_html,
            "text": text,
            "mid": p["mid"].as_str().unwrap_or_default(),
            "forward": p["forward"].as_i64(),
            "files": stored_files,
        });
        let db = self.db()?;
        db.execute(
            "UPDATE mail SET folder=-2,validity=0,uid=NULL,sender=?,subject=?,preview=?,stamp=?,seen=1,star=0,files=? WHERE id=?",
            params![
                a.email,
                if subject.is_empty() { "（无主题）" } else { subject },
                preview,
                stamp,
                stored_files.len() as i64,
                mail_id
            ],
        )?;
        db.execute(
            "UPDATE draft SET payload=?,updated=? WHERE mail_id=?",
            params![payload.to_string(), stamp_str, mail_id],
        )?;
        db.execute("DELETE FROM pending_flag WHERE mail_id=?", [mail_id])?;
        if let Ok(name) = uuid::Uuid::parse_str(&file) {
            fs::write(self.root.join("eml").join(format!("{name}.eml")), &raw)?;
            // Draft saves replace the EML contents without changing mail.file.
            db.execute("INSERT OR REPLACE INTO index_queue(id) VALUES(?)", [mail_id])?;
        }
        self.job.mail_written();
        self.announce();
        if !upload {
            return Ok(json!({"id": mail_id}));
        }
        let uploaded = match self.upload_draft(&a, &raw, &message_id) {
            Ok(()) => json!(true),
            Err(e) => json!({"ok": false, "warning": e.to_string()}),
        };
        Ok(json!({"id": mail_id, "updated": stamp, "uploaded": uploaded}))
    }

    pub fn load_draft(&self, p: &Value) -> Result<Value> {
        let id = p["id"].as_i64().context("草稿不存在")?;
        let db = self.db()?;
        let payload: String = db
            .query_row(
                "SELECT payload FROM draft WHERE mail_id=?",
                [id],
                |r| r.get(0),
            )
            .context("草稿不存在")?;
        let data: Value = serde_json::from_str(&payload)?;
        let mut files = Vec::new();
        if let Some(stored) = data["files"].as_array() {
            let mut picks = message::PICKS.lock().unwrap();
            for f in stored {
                let Some(path) = f["path"].as_str().map(PathBuf::from) else {
                    continue;
                };
                if !path.exists() {
                    continue;
                }
                let token = uuid::Uuid::new_v4().to_string();
                files.push(json!({
                    "token": token,
                    "name": f["name"].as_str().unwrap_or_default()
                }));
                picks.insert(token, path);
            }
        }
        Ok(json!({
            "id": id,
            "to": data["to"].as_str().unwrap_or_default(),
            "cc": data["cc"].as_str().unwrap_or_default(),
            "bcc": data["bcc"].as_str().unwrap_or_default(),
            "subject": data["subject"].as_str().unwrap_or_default(),
            "html": data["html"].as_str().unwrap_or_default(),
            "mid": data["mid"].as_str().unwrap_or_default(),
            "forward": data["forward"].as_i64(),
            "files": files
        }))
    }
}