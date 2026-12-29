// Import a snapshot only after consent. Never point both clients at one database.
use super::*;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult};

pub fn offer(base: &Path) -> Result<()> {
    if base.join("mail.db").exists() || base.join("storage.json").exists() {
        return Ok(());
    }
    let Some(parent) = base.parent() else {
        return Ok(());
    };
    let legacy = parent.join("com.fmail.client");
    let config = read_storage_config(&legacy);
    let root = if !config.migrate_from.is_empty() {
        PathBuf::from(config.migrate_from)
    } else if !config.storage.is_empty() {
        PathBuf::from(config.storage)
    } else {
        legacy
    };
    let file = root.join("mail.db");
    if !file.is_file() || same_path(&root, base) {
        return Ok(());
    }
    let db = Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let configured: bool =
        db.query_row("SELECT EXISTS(SELECT 1 FROM account)", [], |r| r.get(0))?;
    if configured && MessageDialog::new()
        .set_title("将 FMail 账户导入 FurtherMail？")
        .set_description("请先退出 FMail。选择“是”将复制本机账户配置、邮件、草稿和设置，原数据保留。导入后请重新填写邮箱密码和翻译密钥。选择“否”将使用全新的数据目录。")
        .set_buttons(MessageButtons::YesNo)
        .show() == MessageDialogResult::Yes {
        import(&db, &root, base)?;
    }
    Ok(())
}

fn import(source: &Connection, root: &Path, base: &Path) -> Result<()> {
    fs::create_dir_all(base)?;
    let dest = base.join("mail.db");
    ensure!(!dest.exists(), "已有数据库，无法覆盖");
    let tmp = base.join(format!("import-{}.db", uuid::Uuid::new_v4()));
    source.backup(
        rusqlite::MAIN_DB,
        &tmp,
        None::<fn(rusqlite::backup::Progress)>,
    )?;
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
            copy_dir(&src, &base.join(folder))?;
        }
    }
    fs::rename(tmp, dest)?;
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
    import(&db, &old, &new)?;
    assert!(import(&db, &old, &new).is_err());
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
