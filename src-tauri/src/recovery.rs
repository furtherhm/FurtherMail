use super::*;

impl Store {
    fn recovery_dir(&self, label: &str) -> Result<PathBuf> {
        let key = uuid::Uuid::parse_str(label.get(label.len().saturating_sub(36)..).unwrap_or(""))?;
        Ok(self.root.join("compose-recovery").join(key.to_string()))
    }

    pub fn clear_recovery(&self, label: &str) -> Result<()> {
        let dir = self.recovery_dir(label)?;
        match fs::remove_file(dir.join("snapshot.json")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        let _ = fs::remove_dir_all(dir);
        Ok(())
    }

    pub fn snapshot(&self, label: &str, mut p: Value) -> Result<Value> {
        let dir = self.recovery_dir(label)?;
        fs::create_dir_all(&dir)?;
        let mut keep = std::collections::HashSet::new();
        // Publish the new snapshot only after its picked attachments are durable.
        for file in p["files"].as_array().into_iter().flatten() {
            let token = file["token"].as_str().context("附件编号缺失")?;
            let name = uuid::Uuid::parse_str(token)?.to_string();
            let dest = dir.join(&name);
            keep.insert(name);
            if !dest.exists() {
                let path = message::PICKS
                    .lock()
                    .unwrap()
                    .get(token)
                    .cloned()
                    .context("请重新选择附件")?;
                let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
                std::io::copy(&mut fs::File::open(path)?, tmp.as_file_mut())?;
                tmp.as_file().sync_all()?;
                tmp.persist(dest)?;
            }
        }
        p["accountEmail"] = json!(self.account()?.email);
        p["draftId"] = Value::Null;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(tmp.as_file_mut(), &p)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join("snapshot.json"))?;
        for entry in fs::read_dir(dir)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if uuid::Uuid::parse_str(&name).is_ok() && !keep.contains(&name) {
                let _ = fs::remove_file(entry.path());
            }
        }
        Ok(Value::Null)
    }

    // Recover into a separate local draft. Never replace an existing draft or contact IMAP.
    fn restore_snapshot(&self, key: &str) -> Result<()> {
        let dir = self.recovery_dir(key)?;
        let mut p: Value = serde_json::from_reader(fs::File::open(dir.join("snapshot.json"))?)?;
        ensure!(p["accountEmail"] == self.account()?.email, "草稿账户不匹配");
        p["draftId"] = Value::Null;
        let mut picks = Vec::new();
        for file in p["files"].as_array_mut().into_iter().flatten() {
            let id = uuid::Uuid::parse_str(file["token"].as_str().context("附件编号缺失")?)?;
            let path = dir.join(id.to_string());
            ensure!(path.symlink_metadata()?.is_file(), "附件不可用");
            let token = uuid::Uuid::new_v4().to_string();
            file["token"] = json!(token);
            picks.push((token, path));
        }
        message::PICKS.lock().unwrap().extend(picks.iter().cloned());
        let result = self.persist_draft(&p, "", false);
        let mut registry = message::PICKS.lock().unwrap();
        for (token, _) in picks {
            registry.remove(&token);
        }
        drop(registry);
        result?;
        self.clear_recovery(key)
    }

    pub fn restore_snapshots(&self) {
        let Ok(entries) = fs::read_dir(self.root.join("compose-recovery")) else {
            return;
        };
        let mut recovered = 0;
        let mut failed = 0;
        for entry in entries.flatten() {
            let key = entry.file_name().to_string_lossy().into_owned();
            if key.len() != 36
                || uuid::Uuid::parse_str(&key).is_err()
                || !entry.file_type().is_ok_and(|t| t.is_dir())
                || !entry.path().join("snapshot.json").is_file()
            {
                continue;
            }
            if self.restore_snapshot(&key).is_ok() {
                recovered += 1;
            } else {
                failed += 1;
            }
        }
        let mut notice = self.job.recovery_notice.lock().unwrap();
        if failed > 0 {
            *notice = Some(format!(
                "已恢复 {recovered} 封草稿，另有 {failed} 封恢复失败，已保留本地副本"
            ));
        } else if recovered > 0 {
            *notice = Some(format!("已将 {recovered} 封未完成的邮件恢复到本地草稿箱"));
        }
    }
}
