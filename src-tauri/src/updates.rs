use super::*;
use tauri::Emitter;
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::{oneshot, Mutex as AsyncMutex};

#[derive(Default)]
pub struct Updates {
    pending: AsyncMutex<Option<Pending>>,
    cancel: Mutex<Option<oneshot::Sender<()>>>,
    pub composer_gate: Mutex<()>,
}

struct Pending {
    release: Update,
    bytes: Option<Vec<u8>>,
}

#[tauri::command]
pub async fn update_app(
    window: tauri::Window,
    store: tauri::State<'_, Store>,
    action: String,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("窗口无权限".into());
    }
    run(store.inner(), &action)
        .await
        .map_err(|e| format!("{e:#}"))
}

async fn run(store: &Store, action: &str) -> Result<Value> {
    let state = &store.job.updates;
    if action == "cancel" {
        if let Some(sender) = state.cancel.lock().unwrap().take() {
            let _ = sender.send(());
        }
        return Ok(Value::Null);
    }
    let mut pending = state.pending.try_lock().context("正在处理更新")?;
    match action {
        "check" => {
            let updater = store
                .app
                .updater_builder()
                .timeout(Duration::from_secs(20))
                .build()?;
            let release = match updater.check().await {
                Ok(value) => value,
                Err(tauri_plugin_updater::Error::ReleaseNotFound) => {
                    anyhow::bail!("无法读取更新清单，请确认仓库已公开且已发布正式版")
                }
                Err(err) => return Err(err).context("检查更新失败，请检查 GitHub 连接"),
            };
            *pending = None;
            if let Some(mut release) = release {
                ensure!(
                    release.download_url.scheme() == "https",
                    "更新包必须使用 HTTPS"
                );
                release.timeout = Some(Duration::from_secs(600));
                let info = json!({"version":release.version, "notes":release.body});
                *pending = Some(Pending {
                    release,
                    bytes: None,
                });
                return Ok(info);
            }
        }
        "download" => {
            let item = pending.as_mut().context("请先检查更新")?;
            let (sender, receiver) = oneshot::channel();
            *state.cancel.lock().unwrap() = Some(sender);
            let mut received = 0;
            let mut last = 0;
            let download = item.release.download(
                |chunk, total| {
                    received += chunk;
                    if received - last >= 128 * 1024 || Some(received as u64) == total {
                        last = received;
                        let _ = store.app.emit_to(
                            "main",
                            "update-progress",
                            json!({"received":received,"total":total}),
                        );
                    }
                },
                || {},
            );
            let result = tokio::select! {
                biased;
                _ = receiver => None,
                bytes = download => Some(bytes),
            };
            state.cancel.lock().unwrap().take();
            let Some(bytes) = result else {
                return Ok(json!(false));
            };
            item.bytes = Some(bytes.context("下载或签名验证失败")?);
            return Ok(json!(true));
        }
        "install" => {
            let item = pending.as_ref().context("请先检查更新")?;
            let bytes = item.bytes.as_ref().context("请先下载更新")?;
            let store = store.clone();
            let release = item.release.clone();
            let bytes = bytes.clone();
            tauri::async_runtime::spawn_blocking(move || -> Result<()> {
                let _gate = store
                    .job
                    .updates
                    .composer_gate
                    .try_lock()
                    .ok()
                    .context("请先关闭写信窗口")?;
                ensure!(
                    composer::active(&store.app).is_none(),
                    "请先保存并关闭所有写信窗口，再安装更新"
                );
                #[cfg(target_os = "macos")]
                ensure!(
                    std::env::current_exe()?
                        .ancestors()
                        .any(|p| p.extension().is_some_and(|x| x == "app")),
                    "请从 FurtherMail.app 启动后再安装"
                );
                release
                    .install(bytes)
                    .context("安装失败，请检查安装目录权限")?;
                store.app.restart()
            })
            .await??;
        }
        _ => anyhow::bail!("未知更新操作"),
    }
    Ok(Value::Null)
}

// Run before any schema migration, including upgrades by manual replacement.
// SQLite's backup API includes committed WAL pages even with other readers.
pub fn backup_before_upgrade(db: &Connection, root: &Path, version: &str) -> Result<()> {
    if !db.table_exists(None, "account")? {
        return Ok(());
    }
    if db.table_exists(None, "setting")? {
        let current: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM setting WHERE key='app_version' AND value=?1)",
            [version],
            |r| r.get(0),
        )?;
        if current {
            return Ok(());
        }
    }
    let dir = root.join("backups");
    fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{}.tmp", uuid::Uuid::new_v4()));
    let dest = dir.join(format!("before-{version}-{}.db", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        db.backup(
            rusqlite::MAIN_DB,
            &tmp,
            None::<fn(rusqlite::backup::Progress)>,
        )?;
        let copy = Connection::open(&tmp)?;
        let check: String = copy.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        ensure!(check == "ok", "数据库备份完整性检查失败");
        drop(copy);
        fs::rename(&tmp, dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[test]
fn backup_preserves_wal_and_skips_same_version() -> Result<()> {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir)?;
    let db = Connection::open(dir.join("mail.db"))?;
    backup_before_upgrade(&db, &dir, "0.1.0")?;
    assert!(!dir.join("backups").exists());
    db.execute_batch(include_str!("schema.sql"))?;
    db.execute("INSERT INTO account VALUES(1,'test')", [])?;
    backup_before_upgrade(&db, &dir, "0.1.0")?;
    db.execute(
        "INSERT INTO setting(key,value) VALUES('app_version','0.1.0')",
        [],
    )?;
    backup_before_upgrade(&db, &dir, "0.1.0")?;
    let copies = fs::read_dir(dir.join("backups"))?.collect::<std::io::Result<Vec<_>>>()?;
    assert_eq!(copies.len(), 1);
    let copy = Connection::open(copies[0].path())?;
    assert_eq!(
        copy.query_row("SELECT data FROM account", [], |r| r.get::<_, String>(0))?,
        "test"
    );
    drop((copy, db));
    fs::remove_dir_all(dir)?;
    Ok(())
}
