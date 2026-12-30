// Import a snapshot only after consent. Never point both clients at one database.
use super::startup::Reporter;
use super::*;

pub struct LegacySource {
    pub legacy: PathBuf,
    pub root: PathBuf,
}

pub fn candidate(base: &Path) -> Result<Option<LegacySource>> {
    if !read_storage_config(base).import_requested
        && (base.join("mail.db").exists() || base.join("storage.json").exists()) {
        return Ok(None);
    }
    // Let the migration dialog handle locked or unreadable databases so users can skip.
    legacy(base)
}

pub fn legacy(base: &Path) -> Result<Option<LegacySource>> {
    let Some(parent) = base.parent() else {
        return Ok(None);
    };
    let legacy = parent.join("com.fmail.client");
    let config = read_storage_config(&legacy);
    let root = if !config.migrate_from.is_empty() {
        PathBuf::from(config.migrate_from)
    } else if !config.storage.is_empty() {
        PathBuf::from(config.storage)
    } else {
        legacy.clone()
    };
    let file = root.join("mail.db");
    if !file.is_file() || same_path(&root, base) {
        return Ok(None);
    }
    let configured = Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| db.query_row("SELECT EXISTS(SELECT 1 FROM account)", [], |r| r.get::<_, bool>(0)));
    if matches!(configured, Ok(false)) {
        return Ok(None);
    }
    Ok(Some(LegacySource { legacy, root }))
}

pub fn db_estimate(root: &Path) -> u64 {
    ["mail.db", "mail.db-wal"]
        .iter()
        .filter_map(|name| fs::metadata(root.join(name)).ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

pub fn copy(root: &Path, base: &Path, reporter: &Reporter) -> Result<()> {
    fs::create_dir_all(base)?;
    let dest = base.join("mail.db");
    ensure!(!dest.exists(), "已有数据库，无法覆盖");
    let tmp = base.join(format!("import-{}.db", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let source = Connection::open_with_flags(
            root.join("mail.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        ensure!(
            source.query_row("SELECT EXISTS(SELECT 1 FROM account)", [], |r| r.get::<_, bool>(0))?,
            "未找到可导入的 FMail 账户"
        );
        let estimate = db_estimate(root);
        {
            use rusqlite::backup::{Backup, StepResult};
            let mut target = Connection::open(&tmp)?;
            let backup = Backup::new(&source, &mut target)?;
            loop {
                reporter.check()?;
                let status = backup.step(128)?;
                let progress = backup.progress();
                if progress.pagecount > 0 {
                    let done = (progress.pagecount - progress.remaining).max(0) as u64;
                    reporter.bytes(estimate.saturating_mul(done) / progress.pagecount as u64);
                }
                match status {
                    StepResult::Done => break,
                    StepResult::More => continue,
                    _ => anyhow::bail!("数据库正被使用，请退出 FMail 后重试"),
                }
            }
        }
        reporter.bytes(estimate);
        reporter.file_done();
        let db = Connection::open(&tmp)?;
        ensure!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
            "导入数据库校验失败"
        );
        db.execute("DELETE FROM setting WHERE key='translate_key_set'", [])?;
        // Do not replay pending server-side actions from a second installation.
        db.execute("DELETE FROM pending_flag", [])?;
        drop(db);
        for folder in ["eml", "drafts"] {
            let src = root.join(folder);
            if src.is_dir() {
                ensure!(
                    !base.canonicalize()?.starts_with(src.canonicalize()?),
                    "无法导入嵌套的数据目录"
                );
                super::startup::copy_dir(&src, &base.join(folder), reporter)?;
            }
        }
        fs::rename(&tmp, &dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn delete(root: &Path, legacy: &Path) -> Result<()> {
    super::startup::remove_entries(root)?;
    let _ = fs::remove_file(legacy.join("storage.json"));
    let _ = fs::remove_dir(legacy);
    let _ = fs::remove_dir(root);
    Ok(())
}

#[test]
fn isolated_import_preserves_original() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let old = root.join("old");
    let new = root.join("new");
    fs::create_dir_all(old.join("eml"))?;
    fs::write(old.join("eml/example.eml"), "message")?;
    let db = Connection::open(old.join("mail.db"))?;
    db.execute_batch(include_str!("schema.sql"))?;
    db.execute_batch("INSERT INTO account VALUES (1,'test'); INSERT INTO setting VALUES('translate_key_set','1');")?;
    let reporter = Reporter::new(None, "test", 0, 0);
    copy(&old, &new, &reporter)?;
    let reporter = Reporter::new(None, "test", 0, 0);
    assert!(copy(&old, &new, &reporter).is_err());
    let copy = Connection::open(new.join("mail.db"))?;
    assert_eq!(
        copy.query_row("SELECT data FROM account", [], |r| r.get::<_, String>(0))?,
        "test"
    );
    assert_eq!(fs::read_to_string(new.join("eml/example.eml"))?, "message");
    for (conn, expected) in [(&db, 1), (&copy, 0)] {
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM setting WHERE key='translate_key_set'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            expected
        );
    }
    drop((db, copy));
    fs::remove_dir_all(root)?;
    Ok(())
}
