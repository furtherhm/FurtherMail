use super::*;
use imap::types::Flag;

pub fn has(flags: &[Flag], flag: &Flag) -> bool {
    flags.iter().any(|v| {
        v == flag || matches!(v, Flag::Custom(raw) if raw.eq_ignore_ascii_case(&flag.to_string()))
    })
}

impl Store {
    pub fn mark(&self, id: i64, key: &str, value: bool) -> Result<()> {
        let sql = match key {
            "seen" => "UPDATE mail SET seen=? WHERE id=?",
            "star" => "UPDATE mail SET star=? WHERE id=?",
            _ => anyhow::bail!("未知标记"),
        };
        let db = self.db()?;
        let tx = db.unchecked_transaction()?;
        ensure!(tx.execute(sql, params![value, id])? == 1, "邮件不存在");
        tx.execute(
            "INSERT OR REPLACE INTO pending_flag(mail_id,kind,value)
             SELECT id,?,? FROM mail WHERE id=? AND uid IS NOT NULL",
            params![key, value, id],
        )?;
        tx.commit()?;
        self.job.request(background::FLAGS);
        self.update_tray();
        Ok(())
    }

    pub fn mark_many(&self, p: &Value) -> Result<()> {
        let ids: Vec<i64> = p["ids"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        ensure!(!ids.is_empty(), "请选择邮件");
        let key = p["key"].as_str().unwrap_or_default();
        let value = p["value"].as_bool().context("标记无效")?;
        let sql = match key {
            "seen" => "UPDATE mail SET seen=? WHERE id=?",
            "star" => "UPDATE mail SET star=? WHERE id=?",
            _ => anyhow::bail!("未知标记"),
        };
        let db = self.db()?;
        let tx = db.unchecked_transaction()?;
        {
            let mut mark = tx.prepare(sql)?;
            let mut enqueue = tx.prepare(
                "INSERT OR REPLACE INTO pending_flag(mail_id,kind,value)
                    SELECT id,?,? FROM mail WHERE id=? AND uid IS NOT NULL",
            )?;
            for id in ids {
                if mark.execute(params![value, id])? == 1 {
                    enqueue.execute(params![key, value, id])?;
                }
            }
        }
        tx.commit()?;
        self.job.request(background::FLAGS);
        self.update_tray();
        Ok(())
    }

    pub fn flush_flags(&self) -> Result<()> {
        let db = self.db()?;
        let removed = db.execute(
            "DELETE FROM pending_flag WHERE NOT EXISTS (
                SELECT 1 FROM mail m JOIN folder f ON f.id=m.folder AND f.validity=m.validity
                WHERE m.id=pending_flag.mail_id AND m.uid IS NOT NULL
            )",
            [],
        )?;
        if removed > 0 {
            self.notify_changed();
            self.update_tray();
        }
        let mut stmt = db.prepare(
            "SELECT f.name,f.validity,m.uid,m.id,p.kind,p.value
 FROM pending_flag p JOIN mail m ON p.mail_id=m.id JOIN folder f
 ON m.folder=f.id AND m.validity=f.validity WHERE m.uid IS NOT NULL ORDER BY f.id",
        )?;
        let edits = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, u32>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, bool>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if edits.is_empty() {
            return Ok(());
        }
        let a = self.account()?;
        let mut s = sync::login(&a, &self.password(&a)?)?;
        let mut groups = std::collections::BTreeMap::new();
        for (name, validity, uid, id, kind, value) in edits {
            groups
                .entry((name, validity, kind, value))
                .or_insert_with(Vec::new)
                .push((uid, id));
        }
        let mut rejected = 0;
        let mut reason = String::new();
        for ((name, validity, kind, value), rows) in groups {
            match s.select(&name) {
                Ok(mb) if mb.uid_validity == Some(validity) && !mb.is_read_only => (),
                Ok(_) | Err(imap::Error::No(_)) => {
                    rejected += rows.len();
                    reason = format!("{} 只读、不可访问或目录标识已变", sync::folder_label(&name));
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let flag = if kind == "seen" {
                Flag::Seen
            } else {
                Flag::Flagged
            };
            let sign = if value { "+" } else { "-" };
            for batch in rows.chunks(100) {
                if self.job.stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                let set = batch
                    .iter()
                    .map(|(uid, _)| uid.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                // Preserve unrelated flags. Confirm each UID independently, even on tagged OK.
                match s.uid_store(&set, format!("{sign}FLAGS.SILENT ({flag})")) {
                    Ok(_) => {}
                    Err(imap::Error::No(e)) => {
                        rejected += batch.len();
                        reason = e.to_string();
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                }
                let check = s.uid_fetch(&set, "(UID FLAGS)")?;
                let tx = db.unchecked_transaction()?;
                for &(uid, id) in batch {
                    if !check
                        .iter()
                        .any(|r| r.uid == Some(uid) && has(r.flags(), &flag) == value)
                    {
                        rejected += 1;
                        reason = format!("{} UID {uid} 未返回目标状态", sync::folder_label(&name));
                        continue;
                    }
                    // A later click may have changed this bit while STORE was in flight.
                    tx.execute(
                        "DELETE FROM pending_flag WHERE mail_id=? AND kind=? AND value=?",
                        params![id, kind, value],
                    )?;
                }
                tx.commit()?;
            }
        }
        let _ = s.logout();
        self.notify_changed();
        self.update_tray();
        ensure!(rejected == 0, "{rejected} 个标记待确认 · {reason}");
        Ok(())
    }
}

pub fn pull(
    db: &Connection,
    s: &mut imap::Session<imap::Connection>,
    folder: i64,
    validity: u32,
    known: &std::collections::HashMap<u32, (bool, bool, bool)>,
) -> Result<Vec<u32>> {
    let flags = s.uid_fetch("1:*", "(UID FLAGS)")?;
    let mut ids = Vec::with_capacity(flags.len());
    let tx = db.unchecked_transaction()?;
    {
        let mut update=tx.prepare_cached("UPDATE mail SET
 seen=CASE WHEN EXISTS(SELECT 1 FROM pending_flag WHERE mail_id=mail.id AND kind='seen') THEN seen ELSE ?1 END,
 star=CASE WHEN EXISTS(SELECT 1 FROM pending_flag WHERE mail_id=mail.id AND kind='star') THEN star ELSE ?2 END
 WHERE folder=?3 AND validity=?4 AND uid=?5 AND (seen<>?1 OR star<>?2)")?;
        for item in flags.iter() {
            if let Some(uid) = item.uid {
                ids.push(uid);
                let Some(&(seen, star, _)) = known.get(&uid) else { continue };
                let remote = (has(item.flags(), &Flag::Seen), has(item.flags(), &Flag::Flagged));
                if (seen, star) != remote {
                    update.execute(params![remote.0, remote.1, folder, validity, uid])?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(ids)
}
