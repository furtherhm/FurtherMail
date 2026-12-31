#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod attachments;
mod rules;
#[cfg(target_os = "macos")]
mod macos;
#[cfg_attr(target_os = "macos", path = "autostart_macos.rs")]
mod autostart;
mod background;
mod badge;
#[cfg(windows)]
mod notification;
mod contacts;
mod composer;
mod drafts;
mod recovery;
mod flags;
mod mail_ops;
mod local;
mod sent;
use background::Job;
mod message;
mod mcp;
mod preview;
mod search;
mod sync;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{Emitter, Manager};
mod translate;
mod updates;
mod import;
mod startup;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Account {
    email: String,
    login: String,
    host: String,
    port: u16,
    start: bool,
    smtp: String,
    sport: u16,
    sstart: bool,
    #[serde(default)]
    sent: String,
}
#[derive(Clone)]
struct Store {
    app: tauri::AppHandle,
    base: PathBuf,
    root: PathBuf,
    job: Arc<Job>,
}
#[derive(Default, Serialize, Deserialize)]
struct StorageConfig {
    #[serde(default)]
    storage: String,
    #[serde(default)]
    migrate_from: String,
    #[serde(default)]
    import_requested: bool,
}
fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
fn read_storage_config(base: &Path) -> StorageConfig {
    fs::read_to_string(base.join("storage.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
fn write_storage_config(base: &Path, config: &StorageConfig) -> Result<()> {
    fs::create_dir_all(base)?;
    let mut tmp = tempfile::NamedTempFile::new_in(base)?;
    serde_json::to_writer(tmp.as_file_mut(), config)?;
    tmp.as_file().sync_all()?;
    tmp.persist(base.join("storage.json"))?;
    Ok(())
}
// Reserve the writer before reading. A stale WAL snapshot cannot be upgraded
// to a writer, even with busy_timeout configured.
fn write_transaction(db: &Connection) -> rusqlite::Result<rusqlite::Transaction<'_>> {
    rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)
}

#[cfg(test)]
#[test]
fn writer_reserves_before_read_without_blocking_readers() -> Result<()> {
    let path = std::env::temp_dir().join(format!("furthermail-{}.db", uuid::Uuid::new_v4()));
    let first = Connection::open(&path)?;
    first.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE jobs(id INTEGER PRIMARY KEY);")?;
    let second = Connection::open(&path)?;
    second.busy_timeout(Duration::ZERO)?;
    let tx = write_transaction(&first)?;
    let count = |db: &Connection| {
        db.query_row("SELECT count(*) FROM jobs", [], |r| r.get::<_, i64>(0))
    };
    assert_eq!(count(&tx)?, 0);
    assert_eq!(count(&second)?, 0);
    let conflict = second.execute("INSERT INTO jobs VALUES(1)", []).unwrap_err();
    assert_eq!(
        conflict.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy)
    );
    tx.execute("INSERT INTO jobs VALUES(2)", [])?;
    tx.commit()?;
    second.execute("INSERT INTO jobs VALUES(1)", [])?;
    assert_eq!(count(&first)?, 2);
    drop(second);
    drop(first);
    fs::remove_file(path)?;
    Ok(())
}

impl Store {
    pub fn announce(&self) {
        let _ = self.app.emit_to("main", "mail-changed", ());
    }
    pub fn notify_changed(&self) {
        self.job.changed();
        self.announce();
    }
    fn db(&self) -> Result<Connection> {
        let db = Connection::open(self.root.join("mail.db"))?;
        db.busy_timeout(Duration::from_secs(5))?;
        Ok(db)
    }
    fn account(&self) -> Result<Account> {
        let a: String = self
            .db()?
            .query_row("SELECT data FROM account", [], |r| r.get(0))?;
        Ok(serde_json::from_str(&a)?)
    }
    fn entry(&self, a: &Account, service: &str) -> Result<keyring::Entry> {
        Ok(keyring::Entry::new(
            service,
            &format!("{}@{}:{}", a.login, a.host, a.port),
        )?)
    }
    fn password(&self, a: &Account) -> Result<String> {
        self.entry(a, "FurtherMail")?
            .get_password()
            .context("请在账户设置重新保存密码")
    }
    fn path(&self, id: i64) -> Result<PathBuf> {
        let name: String = self
            .db()?
            .query_row("SELECT file FROM mail WHERE id=?", [id], |r| r.get(0))?;
        Ok(self
            .root
            .join("eml")
            .join(uuid::Uuid::parse_str(&name)?.to_string() + ".eml"))
    }
    // This path runs frequently. Keep it independent of SQLite, EML files and credentials.
    fn pulse(&self) -> Value {
        let j = &self.job;
        json!({
            "revision":j.revision.load(Ordering::SeqCst),
            "running":j.running.load(Ordering::SeqCst),
            "paused":j.stop.load(Ordering::SeqCst),
            "listener":*j.listener.lock().unwrap(),
            "status":*j.status.lock().unwrap(),
            "flagError":*j.flag_error.lock().unwrap(),
            "indexError":*j.index_error.lock().unwrap()
        })
    }

    fn state(&self) -> Result<Value> {
        // A concurrent change during a slow count must not be marked as already displayed.
        let pulse = self.pulse();
        let db = self.db()?;
        let folders = local::folders(&db)?;
        let mut options = db.prepare(
            "SELECT f.name,f.title,s.name IS NOT NULL,p.total,
                CASE WHEN s.name IS NOT NULL THEN (SELECT count(*) FROM mail m WHERE m.folder=f.id AND m.validity=f.validity) END
             FROM folder f LEFT JOIN sent_source s ON s.name=f.name
             LEFT JOIN sent_progress p ON p.name=f.name
             WHERE f.id>0 AND s.name IS NOT NULL ORDER BY f.title",
        )?;
        let targets = options
            .query_map([], |r| {
                Ok(json!({"key":r.get::<_,String>(0)?,"label":r.get::<_,String>(1)?,"sent":r.get::<_,bool>(2)?, "total":r.get::<_,Option<i64>>(3)?, "local":r.get::<_,Option<i64>>(4)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut state = json!({
               "targets":targets,
               "sentDiscovery":db.query_row("SELECT value FROM setting WHERE key='sent_discovery'", [],
                    |r| r.get::<_,String>(0)).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()),
        "signature":db.query_row("SELECT coalesce((SELECT value FROM setting WHERE key='signature'),'')",[],|r|r.get::<_,String>(0))?,
        "hideClassifiedInbox":db.query_row("SELECT coalesce((SELECT value FROM setting WHERE key='hide_classified_inbox'),'0')",[],|r|r.get::<_,String>(0))? == "1",
        "pendingFlags":db.query_row("SELECT count(*) FROM pending_flag p JOIN mail m ON p.mail_id=m.id JOIN folder f ON m.folder=f.id AND m.validity=f.validity WHERE m.uid IS NOT NULL",[],|r|r.get::<_,i64>(0))?,
        "mailTotal":db.query_row("SELECT count(*) FROM mail_location",[],|r|r.get::<_,i64>(0))?,
        "indexedPending":db.query_row("SELECT count(*) FROM index_queue WHERE failed=0",[],|r|r.get::<_,i64>(0))?,
        "indexFailures":db.query_row("SELECT count(*) FROM index_queue WHERE failed=1",[],|r|r.get::<_,i64>(0))?,
        "sentTarget":db.query_row("SELECT name FROM sent_folder WHERE id=1",[],|r|r.get::<_,String>(0)).ok(),
                      "account":self.account().ok(), "schedule":*self.job.schedule.lock().unwrap(), "folders":folders,
                      "root":self.root, "defaultRoot":self.base,
                      "dndStart":db.query_row("SELECT value FROM setting WHERE key='dnd_start'",[],|r|r.get::<_,String>(0)).unwrap_or_default(),
                      "dndEnd":db.query_row("SELECT value FROM setting WHERE key='dnd_end'",[],|r|r.get::<_,String>(0)).unwrap_or_default(),
                      "translate":self.translate_public()?
                      });
        if let (Value::Object(fields), Value::Object(status)) = (&mut state, pulse) {
            fields.extend(status);
        }
        Ok(state)
    }
    fn choose_storage(&self) -> Result<Value> {
        let Some(target) = rfd::FileDialog::new()
            .set_title("选择邮件数据存储目录")
            .pick_folder()
        else {
            return Ok(Value::Null);
        };
        if same_path(&target, &self.root) {
            return Ok(json!({"path": target, "same": true}));
        }
        startup::validate_destination(&self.root, &target, &self.base)?;
        let storage = if same_path(&target, &self.base) {
            String::new()
        } else {
            target.to_string_lossy().into_owned()
        };
        write_storage_config(
            &self.base,
            &StorageConfig {
                storage,
                import_requested: false,
                migrate_from: self.root.to_string_lossy().into_owned(),
            },
        )?;
        Ok(json!({"path": target, "restart": true}))
    }

    fn reset_storage(&self) -> Result<Value> {
        if same_path(&self.root, &self.base) {
            let _ = write_storage_config(&self.base, &StorageConfig::default());
            return Ok(json!({"path": self.base, "same": true}));
        }
        write_storage_config(
            &self.base,
            &StorageConfig {
                storage: String::new(),
                import_requested: false,
                migrate_from: self.root.to_string_lossy().into_owned(),
            },
        )?;
        Ok(json!({"path": self.base, "restart": true}))
    }

    fn run(&self, op: &str, p: Value) -> Result<Value> {
        let id = p["id"].as_i64().unwrap_or_default();
        match op {
            "mcp_status" | "mcp_save" | "mcp_rotate" | "mcp_token" | "mcp_confirm" | "mcp_quoted" => return mcp::control(self, op, p),
            "state" => return self.state(),
            "recovery_notice" => return Ok(json!(self.job.recovery_notice.lock().unwrap().take())),
            "pulse" => return Ok(self.pulse()),
            "set_schedule" => self.save_schedule(p)?,
            "list" => return search::list(&self.db()?, &p, false),
            "includes_trash" => {
                // A full-result selection can include trash outside the rendered list.
                let trash: bool = self.db()?.query_row(
                    "SELECT EXISTS(SELECT 1 FROM mail_location WHERE slot=-3
                     AND id IN (SELECT value FROM json_each(?1)))",
                    [p["ids"].to_string()], |r| r.get(0),
                )?;
                return Ok(json!(trash));
            }
            "scope_ids" => return search::list(&self.db()?, &p, true),
            "attachments" => return attachments::list(&self.db()?, &p),
            "save_embedded_image" => return message::save_embedded_image(&p),
            "save_attachments" => return self.save_attachments(&p),
            "rules" => return Ok(json!(rules::load(&self.db()?)?)),
            "preview_rules" => return self.preview_rules(&p),
            "finish_rules" => return self.finish_rules(&p),
            "save_rules" => rules::save(&self.db()?, &p)?,
            "folder_create" | "folder_rename" | "folder_delete" | "folder_reorder" | "move" => {
                let db = self.db()?;
                let result = if op == "move" {
                    local::move_mails(&db, &p)?
                } else {
                    local::change(&db, op, &p)?
                };
                self.job.changed();
                return Ok(result);
            }
            "sync_sent" => {
                self.job.stop.store(false, Ordering::SeqCst);
                self.job.request(background::SENT);
            }
            "inspect_attachment" => return preview::inspect(self, id, &p),
            "read" | "save" | "preview" => return self.message(id, p["index"].as_u64(), op),
            "flag" => self.mark(
                id,
                p["key"].as_str().unwrap_or_default(),
                p["value"].as_bool().context("标记无效")?,
            )?,
            "connect" => {
                let a: Account = serde_json::from_value(p["account"].clone())?;
                ensure!(
                    !a.login.trim().is_empty() && !a.host.trim().is_empty() && a.port > 0,
                    "请检查登录账号及端口"
                );
                a.email.parse::<lettre::Address>()?;
                let previous = self.account().ok();
                if let Some(old) = &previous {
                    ensure!(
                        old.host == a.host && old.login == a.login && old.email == a.email,
                        "当前版本仅支持一个账户"
                    )
                }
                let input = p["password"].as_str().unwrap_or_default();
                let stored;
                let pw = if input.is_empty() {
                    let old = previous.as_ref().context("请输入密码")?;
                    ensure!(
                        old.port == a.port && old.start == a.start
                            && (a.smtp.is_empty()
                                || (old.smtp == a.smtp && old.sport == a.sport && old.sstart == a.sstart)),
                        "连接设置已更改，请重新输入密码"
                    );
                    stored = self.password(old).context("无法读取已保存的密码，请重新输入")?;
                    ensure!(!stored.is_empty(), "请重新输入密码");
                    stored.as_str()
                } else {
                    input
                };
                let mut session = sync::login(&a, pw)?;
                session.examine("INBOX").context("无法只读打开收件箱")?;
                if !a.sent.is_empty() {
                    let target = sent::discover(&mut session, &a.sent)?.target;
                    ensure!(target.is_some(), "所选已发送目录不存在，请重新选择");
                }
                let _ = session.logout();
                if !a.smtp.is_empty() {
                    ensure!(
                        message::transport(&a, pw)?
                            .test_connection()
                            .context("SMTP 连接或认证失败")?,
                        "SMTP 连接失败"
                    )
                }
                if p["save"] == true {
                    if !input.is_empty() {
                        self.entry(&a, "FurtherMail")?.set_password(input)?;
                    }
                    self.db()?.execute(
                        "INSERT OR REPLACE INTO account VALUES (1,?)",
                        [serde_json::to_string(&a)?],
                    )?;
                    self.job.configured.store(true, Ordering::SeqCst);
                }
            }
            "sync" => self.resume(),
            "contacts" => return self.contacts(),
            "contact_save" => self.save_contact(&p)?,
            "contact_delete" => self.delete_contact(&p)?,
            "pause" => {
                self.job.stop.store(true, Ordering::SeqCst);
                self.job.show("已暂停");
            }
            "send" => return Ok(json!(self.send(p)?)),
            "pick" => return message::pick(),
            "reedit" => return self.reedit(id),
            "delete" => return Ok(json!(self.delete_mails(&p)?)),
            "flag_many" => self.mark_many(&p)?,
            "draft_load" => return self.load_draft(&p),
            "saved_searches" => return self.saved_searches(),
            "save_search" => return self.save_search(&p),
            "delete_search" => self.delete_search(&p)?,
            "set_signature" => {
                ensure!(p.is_object() && p["text"].as_str().is_some_and(|v| !v.trim().is_empty() && v.chars().count() <= 3000), "签名内容应为 1 至 3000 个字符");
                self.db()?.execute("INSERT OR REPLACE INTO setting(key,value) VALUES('signature',?)", [serde_json::to_string(&p)?])?;
            }
            "set_hide_classified" => {
                let value = p["value"].as_bool().context("选项无效")?;
                self.db()?.execute(
                    "INSERT OR REPLACE INTO setting(key,value) VALUES('hide_classified_inbox',?)",
                    [if value { "1" } else { "0" }],
                )?;
                self.job.changed();
                self.update_tray();
            }
            "autostart" => return autostart::settings(),
            "set_autostart" => return autostart::save(&p),
            "test_notification" => self.show_notification(
                "测试通知", "FurtherMail 通知已开启，点击返回邮箱。", None,
            )?,
            "set_notifications" => self.set_notifications(&p)?,
            "translate" => return self.translate(&p),
            "translate_save" => return self.save_translate(&p),
            "translate_test" => return self.translate_test(),
            "mail_row" => return search::row(&self.db()?, p["id"].as_i64().unwrap_or_default()),
            "can_import" => return Ok(json!(import::legacy(&self.base)?.is_some())),
            "request_import" => {
                ensure!(composer::active(&self.app).is_none(), "请先保存并关闭写信窗口");
                ensure!(!self.db()?.query_row("SELECT EXISTS(SELECT 1 FROM account)", [], |r| r.get::<_, bool>(0))?, "当前已有邮箱账户");
                ensure!(import::legacy(&self.base)?.is_some(), "未找到 FMail 数据，请检查原目录");
                let mut config = read_storage_config(&self.base);
                ensure!(config.migrate_from.is_empty(), "请先完成存储目录迁移");
                config.import_requested = true;
                write_storage_config(&self.base, &config)?;
                self.app.restart();
            }
            "choose_storage" => return self.choose_storage(),
            "reset_storage" => return self.reset_storage(),
            "restart" => self.app.restart(),
            _ => anyhow::bail!("未知操作"),
        }
        Ok(Value::Null)
    }
}
fn localize_folder_titles(db: &Connection) -> Result<()> {
    let folders = {
        let mut stmt = db.prepare(
            "SELECT f.id,f.name FROM folder f LEFT JOIN sent_source s ON s.name=f.name WHERE f.id>0 AND s.name IS NULL",
        )?;
        let folders = stmt
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        folders
    };
    let tx = db.unchecked_transaction()?;
    for (id, name) in folders {
        tx.execute(
            "UPDATE folder SET title=? WHERE id=?",
            params![sync::folder_label(&name), id],
        )?;
    }
    tx.commit()?;
    Ok(())
}
#[tauri::command]
async fn request(
    window: tauri::Window,
    state: tauri::State<'_, Store>,
    startup: tauri::State<'_, startup::Startup>,
    op: String,
    p: Value,
) -> Result<Value, String> {
    if startup.pending() {
        return Err("正在处理启动迁移任务".into());
    }
    let db = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || db.dispatch(&window, &op, p).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| e.to_string())?
}
fn main() {
    let sent_only = std::env::args_os().any(|arg| arg == "--sync-sent");
    let mut context = tauri::generate_context!();
    if sent_only {
        context.config_mut().app.windows.clear();
    } else if std::env::args_os().any(|arg| arg == "--autostart")
        && !std::env::args_os().any(|arg| arg == "--show-window")
    {
        // Create the WebView hidden so the desktop never flashes during sign-in.
        if let Some(main) = context.config_mut().app.windows.iter_mut().find(|w| w.label == "main") {
            main.visible = false;
            main.focus = false;
        }
    }
    // A one-shot import can run alongside an older tray client. SQLite serializes
    // the short batch commits; this path never consumes the outbound flag queue.
    let builder = tauri::Builder::default().plugin(tauri_plugin_updater::Builder::new().build());
    let builder = if sent_only {
        builder
    } else {
        builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == "--autostart") {
                background::open(app);
            }
        }))
    };
    builder
        .on_window_event(|w, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) && w.label().starts_with("compose-") {
                if let Some(store) = w.try_state::<Store>() {
                    store.job.draft_windows.lock().unwrap().retain(|_, owner| owner != w.label());
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if w.label() == "main" && w.hide().is_ok() {
                    api.prevent_close();
                }
            }
        })
        .setup(move |app| {
            let base = app.path().app_local_data_dir()?;
            if sent_only {
                fs::create_dir_all(&base)?;
                let config = read_storage_config(&base);
                let configured = if config.storage.trim().is_empty() {
                    base.clone()
                } else {
                    PathBuf::from(config.storage.trim())
                };
                if !config.migrate_from.is_empty() || config.import_requested {
                    return Err("请先打开 FurtherMail 完成数据迁移".into());
                }
                fs::create_dir_all(configured.join("eml"))?;
                let store = Store {
                    app: app.handle().clone(),
                    base,
                    root: configured,
                    job: Default::default(),
                };
                let db = store.db()?;
                let version = env!("CARGO_PKG_VERSION");
                updates::backup_before_upgrade(&db, &store.root, version)
                    .context("升级前备份失败，已停止数据库迁移")?;
                db.execute_batch(include_str!("schema.sql"))?;
                db.execute("INSERT OR REPLACE INTO setting(key,value) VALUES('app_version',?1)", [version])?;
                localize_folder_titles(&db)?;
                store.load_schedule(&db)?;
                drop(db);
                // No listener, pending flag writes or outbound mail in this mode.
                std::thread::spawn(move || {
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let source = std::env::args()
                            .find_map(|v| v.strip_prefix("--sent-source=").map(str::to_owned));
                        store.job.schedule.lock().unwrap().indexing = true;
                        store.start_indexer();
                        let status = store.sync_folders(background::SENT, source.as_deref());
                        loop {
                            if !store.job.index_error.lock().unwrap().is_empty() {
                                return 3;
                            }
                            let pending = store.db().and_then(|db| {
                                Ok(db.query_row(
                                    "SELECT EXISTS(SELECT 1 FROM index_queue WHERE failed=0)",
                                    [],
                                    |r| r.get::<_, bool>(0),
                                )?)
                            });
                            match pending {
                                Ok(false) => break,
                                Ok(true) => std::thread::sleep(Duration::from_millis(500)),
                                Err(_) => return 3,
                            }
                        }
                        if status.is_err() {
                            return 2;
                        }
                        if let Ok(db) = store.db() {
                            if db
                                .query_row("SELECT count(*) FROM sent_folder", [], |row| {
                                    row.get::<_, i64>(0)
                                })
                                .unwrap_or(0)
                                == 0
                            {
                                return 4;
                            }
                        }
                        0
                    }));
                    store.app.exit(outcome.unwrap_or(5));
                });
                return Ok(());
            }
            let mut configured = base.clone();
            let mut pending: Option<startup::Pending> = None;
            if let Some(source) = import::candidate(&base).context("导入旧版邮件失败")? {
                pending = Some(startup::Pending {
                    kind: startup::Kind::Fmail { legacy: source.legacy },
                    from: source.root,
                    to: if read_storage_config(&base).import_requested {
                        base.join(format!("import-{}", uuid::Uuid::new_v4()))
                    } else {
                        base.clone()
                    },
                });
            } else {
                fs::create_dir_all(&base)?;
                let mut config = read_storage_config(&base);
                if config.import_requested {
                    config.import_requested = false;
                    write_storage_config(&base, &config)?;
                }
                configured = if config.storage.trim().is_empty() {
                    base.clone()
                } else {
                    PathBuf::from(config.storage.trim())
                };
                if !config.migrate_from.trim().is_empty() {
                    let from = PathBuf::from(config.migrate_from.trim());
                    if !same_path(&from, &configured) {
                        pending = Some(startup::Pending {
                            kind: startup::Kind::Move,
                            from,
                            to: configured.clone(),
                        });
                    } else {
                        config.migrate_from.clear();
                        write_storage_config(&base, &config)?;
                    }
                }
            }
            let has_pending = pending.is_some();
            let store = Store {
                app: app.handle().clone(),
                base: base.clone(),
                root: if has_pending { base.clone() } else { configured.clone() },
                job: Default::default(),
            };
            app.manage(startup::Startup::new(pending));
            app.manage(store.clone());
            #[cfg(target_os = "macos")]
            macos::init(app.handle());
            background::tray(app)?;
            if has_pending {
                background::open(app.handle());
                return Ok(());
            }
            fs::create_dir_all(configured.join("eml"))?;
            let db = store.db()?;
            let version = env!("CARGO_PKG_VERSION");
            updates::backup_before_upgrade(&db, &store.root, version)
                .context("升级前备份失败，已停止数据库迁移")?;
            db.execute_batch(include_str!("schema.sql"))?;
            db.execute("INSERT OR REPLACE INTO setting(key,value) VALUES('app_version',?1)", [version])?;
            localize_folder_titles(&db)?;
            store.load_schedule(&db)?;
            drop(db);
            store.restore_snapshots();
            mcp::init(&store);
            store.start_indexer();
            store.start_contacts();
            store.start();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            request,
            updates::update_app,
            startup::startup_info,
            startup::startup_start,
            startup::startup_finish,
            startup::startup_cancel,
            startup::startup_reselect,
            startup::startup_skip
        ])
        .build(context)
        .expect("FurtherMail 启动失败")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if matches!(_event, tauri::RunEvent::Reopen { .. }) {
                background::open(_app);
            }
        });
}
