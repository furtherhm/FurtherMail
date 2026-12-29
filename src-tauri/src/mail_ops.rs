use super::*;

struct Target {
    id: i64,
    folder: i64,
    folder_name: String,
    validity: u32,
    uid: Option<u32>,
    file: String,
    draft_mid: Option<String>,
}

fn load_targets(db: &Connection, ids: &[i64]) -> Result<Vec<Target>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = ids
        .iter()
        .map(|_| "?")
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT m.id,m.folder,coalesce(f.name,''),coalesce(m.validity,0),m.uid,m.file,
                (SELECT d.message_id FROM draft d WHERE d.mail_id=m.id)
         FROM mail m LEFT JOIN folder f ON f.id=m.folder WHERE m.id IN ({placeholders})"
    );
    let mut stmt = db.prepare(&sql)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(ids.iter()), |r| {
            Ok(Target {
                id: r.get(0)?,
                folder: r.get(1)?,
                folder_name: r.get(2)?,
                validity: r.get::<_, i64>(3)? as u32,
                uid: r.get::<_, Option<i64>>(4)?.map(|v| v as u32),
                file: r.get(5)?,
                draft_mid: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn purge_local(
    db: &Connection,
    root: &Path,
    targets: &[&Target],
) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    for t in targets {
        tx.execute("DELETE FROM draft WHERE mail_id=?", [t.id])?;
        tx.execute("DELETE FROM mail WHERE id=?", [t.id])?;
        tx.execute("DELETE FROM sent_info WHERE mail_id=?", [t.id])?;
        tx.execute("DELETE FROM pending_flag WHERE mail_id=?", [t.id])?;
        tx.execute("DELETE FROM contact_done WHERE mail_id=?", [t.id])?;
    }
    tx.commit()?;
    for t in targets {
        if let Ok(name) = uuid::Uuid::parse_str(&t.file) {
            let _ = fs::remove_file(root.join("eml").join(format!("{name}.eml")));
        }
        let _ = fs::remove_dir_all(root.join("drafts").join(t.id.to_string()));
    }
    Ok(())
}

fn stored_role(db: &Connection, role: &str) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(db
        .query_row(
            "SELECT name FROM special_folder WHERE role=?",
            [role],
            |r| r.get(0),
        )
        .optional()?)
}

fn discover_roles(store: &Store, s: &mut imap::Session<imap::Connection>) -> Result<sent::Folders> {
    let a = store.account()?;
    let folders = sent::discover(s, &a.sent)?;
    sent::save_roles(&store.db()?, &folders)?;
    Ok(folders)
}

fn delete_uids(
    s: &mut imap::Session<imap::Connection>,
    uids: &[u32],
    has_uidplus: bool,
) -> Result<()> {
    for uid in uids {
        s.uid_store(uid.to_string(), "+FLAGS (\\Deleted)")?;
        if has_uidplus {
            s.uid_expunge(uid.to_string())?;
        }
    }
    if !has_uidplus && !uids.is_empty() {
        s.expunge()?;
    }
    Ok(())
}

impl Store {
    pub fn delete_mails(&self, p: &Value) -> Result<String> {
        let ids: Vec<i64> = p["ids"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        ensure!(!ids.is_empty(), "请选择要删除的邮件");
        let db = self.db()?;
        let targets = load_targets(&db, &ids)?;
        ensure!(!targets.is_empty(), "邮件不存在");
        let mut deleted: Vec<&Target> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let remote: Vec<&Target> = targets
            .iter()
            .filter(|t| t.draft_mid.is_none() && t.uid.is_some() && t.folder > 0)
            .collect();
        if !remote.is_empty() {
            let a = self.account()?;
            let mut s = sync::login(&a, &self.password(&a)?)?;
            let has_uidplus = s.capabilities()?.has_str("UIDPLUS");
            let has_move = s.capabilities()?.has_str("MOVE");
            let mut trash = stored_role(&db, "trash")?;
            if trash.is_none() {
                trash = discover_roles(self, &mut s)?.trash;
            }
            let mut selected: Option<String> = None;
            for t in &remote {
                if selected.as_deref() != Some(t.folder_name.as_str()) {
                    let mb = s.select(&t.folder_name)?;
                    ensure!(
                        mb.uid_validity == Some(t.validity),
                        "目录标识变化，需重新同步"
                    );
                    ensure!(!mb.is_read_only, "文件夹为只读");
                    selected = Some(t.folder_name.clone());
                }
                let uid = t.uid.unwrap();
                let in_trash = trash.as_deref() == Some(t.folder_name.as_str());
                let result = (|| -> Result<()> {
                    if !in_trash {
                        if let Some(trash_name) = &trash {
                            if has_move {
                                s.uid_mv(uid.to_string(), trash_name)?;
                                return Ok(());
                            }
                            s.uid_copy(uid.to_string(), trash_name)?;
                        }
                    }
                    delete_uids(&mut s, &[uid], has_uidplus)
                })();
                match result {
                    Ok(()) => deleted.push(t),
                    Err(e) => errors.push(format!("{}：{e}", t.folder_name)),
                }
            }
            let _ = s.logout();
        }
        for t in &targets {
            if t.draft_mid.is_some() {
                if let Some(mid) = &t.draft_mid {
                    let _ = drafts::delete_server_draft(self, mid);
                }
                deleted.push(t);
            } else if t.uid.is_none() || t.folder <= 0 {
                deleted.push(t);
            }
        }
        if !deleted.is_empty() {
            purge_local(&db, &self.root, &deleted)?;
            self.job.changed();
            self.update_tray();
        }
        if !errors.is_empty() {
            anyhow::bail!(
                "已删除 {} 封，{} 封失败：{}",
                deleted.len(),
                errors.len(),
                errors[0]
            );
        }
        Ok(format!("已删除 {} 封邮件", deleted.len()))
    }
}