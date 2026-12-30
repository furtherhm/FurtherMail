use super::*;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::time::Instant;
use tauri::Emitter;

#[derive(Clone)]
pub enum Kind {
    Fmail { legacy: PathBuf },
    Move,
}

#[derive(Clone)]
pub struct Pending {
    pub kind: Kind,
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Default)]
pub struct Startup {
    task: Mutex<Option<Pending>>,
    verified: Mutex<Option<Arc<Verified>>>,
    cancel: Arc<AtomicBool>,
    gate: tokio::sync::Mutex<()>,
}

impl Startup {
    pub fn new(task: Option<Pending>) -> Self {
        Self {
            task: Mutex::new(task),
            verified: Mutex::default(),
            cancel: Arc::default(),
            gate: Default::default(),
        }
    }

    pub fn pending(&self) -> bool {
        self.task.lock().unwrap().is_some()
    }

    fn snapshot(&self) -> Option<Pending> {
        self.task.lock().unwrap().clone()
    }

    pub fn info(&self) -> Option<Value> {
        let task = self.snapshot()?;
        let kind = match task.kind {
            Kind::Fmail { .. } => "fmail",
            Kind::Move => "move",
        };
        Some(json!({
            "kind": kind,
            "from": task.from,
            "to": task.to,
            "done": self.verified.lock().unwrap().is_some(),
        }))
    }
}

pub struct Reporter {
    app: Option<tauri::AppHandle>,
    kind: &'static str,
    total: Cell<u64>,
    files_total: Cell<u64>,
    processed: Cell<u64>,
    files_done: Cell<u64>,
    cancel: Arc<AtomicBool>,
    last_time: Cell<Instant>,
}

impl Reporter {
    pub fn new(
        app: Option<tauri::AppHandle>,
        kind: &'static str,
        total: u64,
        files_total: u64,
    ) -> Self {
        Self {
            app,
            kind,
            total: Cell::new(total),
            files_total: Cell::new(files_total),
            processed: Cell::new(0),
            files_done: Cell::new(0),
            cancel: Arc::default(),
            last_time: Cell::new(Instant::now()),
        }
    }

    fn emit(&self) {
        let Some(app) = &self.app else {
            return;
        };
        let _ = app.emit_to(
            "main",
            "storage-progress",
            json!({
                "kind": self.kind,
                "processed": self.processed.get(),
                "total": self.total.get(),
                "files": self.files_done.get(),
                "totalFiles": self.files_total.get(),
            }),
        );
    }

    fn emit_now(&self) {
        self.last_time.set(Instant::now());
        self.emit();
    }

    pub fn check(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::SeqCst), "已取消复制");
        Ok(())
    }

    fn maybe_emit(&self) {
        if self.last_time.get().elapsed() >= Duration::from_millis(150) {
            self.emit_now();
        }
    }

    pub fn start(&self) {
        self.emit_now();
    }

    pub fn bytes(&self, processed: u64) {
        self.processed.set(processed);
        self.maybe_emit();
    }

    pub fn add_bytes(&self, bytes: u64) {
        let next = self.processed.get().saturating_add(bytes);
        self.bytes(next);
    }

    pub fn file_done(&self) {
        self.files_done.set(self.files_done.get().saturating_add(1));
        self.maybe_emit();
    }

    pub fn finish(&self) -> Value {
        self.processed.set(self.total.get());
        self.files_done
            .set(self.files_done.get().min(self.files_total.get()));
        self.emit_now();
        json!({
            "kind": self.kind,
            "processed": self.processed.get(),
            "total": self.total.get(),
            "files": self.files_done.get(),
            "totalFiles": self.files_total.get(),
        })
    }
}

const DATA: [&str; 5] = ["mail.db", "mail.db-wal", "mail.db-shm", "eml", "drafts"];
type Manifest = BTreeMap<PathBuf, [u8; 32]>;

struct Verified {
    source: Manifest,
    target: Manifest,
}

fn digest(path: &Path, reporter: &Reporter) -> Result<[u8; 32]> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    loop {
        reporter.check()?;
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().into())
}

fn visit(
    path: &Path,
    reporter: &Reporter,
    f: &mut impl FnMut(&Path, u64) -> Result<()>,
) -> Result<()> {
    reporter.check()?;
    let meta = fs::symlink_metadata(path)?;
    if meta.is_file() {
        f(path, meta.len())?;
    } else if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            visit(&entry?.path(), reporter, f)?;
        }
    } else {
        anyhow::bail!("无法安全迁移链接或特殊文件：{}", path.display());
    }
    Ok(())
}

// SQLite regenerates the shared-memory index. Never copy it between installations.
fn manifest(root: &Path, reporter: &Reporter, import: bool) -> Result<Manifest> {
    let mut result = Manifest::new();
    let mut bytes = 0u64;
    let mut files = 0u64;
    ensure!(
        root.join("mail.db").is_file(),
        "未找到邮件数据库，请检查存储设备"
    );
    for name in DATA {
        let path = root.join(name);
        if !path.try_exists()? {
            continue;
        }
        let folder = matches!(name, "eml" | "drafts");
        let meta = fs::symlink_metadata(&path)?;
        ensure!(
            if folder {
                meta.is_dir()
            } else {
                meta.is_file()
            },
            "数据目录中存在异常文件或链接"
        );
        if name == "mail.db-shm" {
            continue;
        }
        visit(&path, reporter, &mut |file, size| {
            bytes += size;
            if !import || name != "mail.db-wal" {
                files += 1;
            }
            result.insert(file.strip_prefix(root)?.to_owned(), digest(file, reporter)?);
            Ok(())
        })?;
    }
    reporter.total.set(bytes);
    reporter.files_total.set(files);
    Ok(result)
}

pub fn copy_dir(from: &Path, to: &Path, reporter: &Reporter) -> Result<()> {
    fs::create_dir_all(to)?;
    visit(from, reporter, &mut |file, _| {
        copy_file(file, &to.join(file.strip_prefix(from)?), reporter)
    })
}

fn copy_file(from: &Path, to: &Path, reporter: &Reporter) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut source = fs::File::open(from)?;
    let mut target = fs::File::create_new(to)?;
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        reporter.check()?;
        let count = source.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        target.write_all(&buffer[..count])?;
        reporter.add_bytes(count as u64);
    }
    reporter.file_done();
    Ok(())
}

pub fn remove_entries(root: &Path) -> Result<()> {
    for name in DATA {
        let path = root.join(name);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path)?,
            Ok(_) => fs::remove_file(&path)?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

pub fn validate_destination(from: &Path, to: &Path, base: &Path) -> Result<()> {
    ensure!(!same_path(from, to), "请选择其他存储目录");
    if !same_path(to, base) {
        for name in DATA {
            ensure!(
                !to.join(name).try_exists()?,
                "所选目录已有邮件数据，请选择空目录"
            );
        }
    }
    fs::create_dir_all(to)?;
    check_paths(from, to)?;
    tempfile::NamedTempFile::new_in(to).context("所选目录不可写，请检查权限")?;
    Ok(())
}

fn check_paths(from: &Path, to: &Path) -> Result<()> {
    let from = from.canonicalize()?;
    let to = to.canonicalize()?;
    ensure!(
        !to.starts_with(&from) && !DATA.iter().any(|n| from.starts_with(to.join(n))),
        "数据目录相互嵌套，请选择独立的存储目录"
    );
    Ok(())
}

// Keep any previous installation intact, including when returning to the default directory.
fn publish(stage: &Path, to: &Path, base: &Path, config: &StorageConfig) -> Result<()> {
    let archive = to.join(format!("previous-{}", uuid::Uuid::new_v4()));
    let mut moved = Vec::new();
    let mut rename = |a: PathBuf, b: PathBuf| -> Result<()> {
        fs::rename(&a, &b)?;
        moved.push((a, b));
        Ok(())
    };
    let result = (|| -> Result<()> {
        for name in DATA {
            if to.join(name).try_exists()? {
                fs::create_dir_all(&archive)?;
                rename(to.join(name), archive.join(name))?;
            }
        }
        for name in DATA.into_iter().rev() {
            if stage.join(name).try_exists()? {
                rename(stage.join(name), to.join(name))?;
            }
        }
        write_storage_config(base, config)
    })();
    if result.is_err() {
        for (a, b) in moved.into_iter().rev() {
            fs::rename(b, a).context("还原目标目录失败，原始邮件仍在源目录")?;
        }
    }
    result
}

fn run_copy(
    app: &tauri::AppHandle,
    task: &Pending,
    cancel: Arc<AtomicBool>,
) -> Result<(Value, Verified)> {
    let import = matches!(task.kind, Kind::Fmail { .. });
    let mut reporter = Reporter::new(
        Some(app.clone()),
        if import { "fmail" } else { "move" },
        0,
        0,
    );
    reporter.cancel = cancel;
    let base = app.path().app_local_data_dir()?;
    validate_destination(&task.from, &task.to, &base)?;
    let stage = tempfile::Builder::new()
        .prefix(".migration-")
        .tempdir_in(&task.to)?;
    let source = manifest(&task.from, &reporter, import)?;
    reporter.start();
    if import {
        import::copy(&task.from, stage.path(), &reporter)?;
    } else {
        for name in source.keys() {
            copy_file(&task.from.join(name), &stage.path().join(name), &reporter)?;
        }
    }
    reporter.check()?;
    reporter.emit_now();
    {
        let db = Connection::open_with_flags(
            stage.path().join("mail.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        ensure!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
            "数据库校验失败"
        );
    }
    let verify = Reporter {
        cancel: reporter.cancel.clone(),
        ..Reporter::new(None, "verify", 0, 0)
    };
    let target = manifest(stage.path(), &verify, import)?;
    // FMail's SQLite snapshot intentionally omits pending actions and key settings.
    let matches = source.iter().all(|(path, hash)| {
        (import && (path == Path::new("mail.db") || path == Path::new("mail.db-wal")))
            || target.get(path) == Some(hash)
    });
    ensure!(matches, "文件校验失败，原数据已保留");
    reporter.check()?;
    let mut config = StorageConfig::default();
    if !same_path(&task.to, &base) {
        config.storage = task.to.to_string_lossy().into_owned();
    }
    publish(stage.path(), &task.to, &base, &config)?;
    Ok((reporter.finish(), Verified { source, target }))
}

#[tauri::command]
pub fn startup_info(state: tauri::State<'_, Startup>) -> Option<Value> {
    state.info()
}

#[tauri::command]
pub async fn startup_start(
    window: tauri::Window,
    app: tauri::AppHandle,
    state: tauri::State<'_, Startup>,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("窗口无权限".into());
    }
    let _guard = state
        .gate
        .try_lock()
        .map_err(|_| "正在处理数据，请稍候".to_string())?;
    let task = state
        .snapshot()
        .ok_or_else(|| "没有待处理的迁移任务".to_string())?;
    if state.verified.lock().unwrap().is_some() {
        return Err("复制已完成".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    let cancel = state.cancel.clone();
    tauri::async_runtime::spawn_blocking(move || run_copy(&app, &task, cancel))
        .await
        .map_err(|e| e.to_string())
        .and_then(|outcome| outcome.map_err(|e| format!("{e:#}")))
        .map(|(value, verified)| {
            *state.verified.lock().unwrap() = Some(Arc::new(verified));
            value
        })
}

#[tauri::command]
pub fn startup_cancel(
    window: tauri::Window,
    state: tauri::State<'_, Startup>,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("窗口无权限".into());
    }
    state.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn startup_finish(
    window: tauri::Window,
    app: tauri::AppHandle,
    state: tauri::State<'_, Startup>,
    remove: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("窗口无权限".into());
    }
    let _guard = state
        .gate
        .try_lock()
        .map_err(|_| "正在处理数据，请稍候".to_string())?;
    let task = state
        .snapshot()
        .ok_or_else(|| "没有待处理的迁移任务".to_string())?;
    let verified = state
        .verified
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "请先完成数据复制".to_string())?;
    if remove {
        tauri::async_runtime::spawn_blocking(move || -> Result<()> {
            check_paths(&task.from, &task.to)?;
            let reporter = Reporter::new(None, "verify", 0, 0);
            ensure!(
                manifest(&task.to, &reporter, false)? == verified.target
                    && manifest(&task.from, &reporter, false)? == verified.source,
                "数据已发生变化，无法安全删除，请保留原数据"
            );
            match &task.kind {
                Kind::Fmail { legacy } => import::delete(&task.from, legacy),
                Kind::Move => remove_entries(&task.from),
            }
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|v| v.map_err(|e| format!("{e:#}")))?;
    }
    *state.task.lock().unwrap() = None;

    app.restart();
}

#[tauri::command]
pub async fn startup_reselect(
    window: tauri::Window,
    app: tauri::AppHandle,
    state: tauri::State<'_, Startup>,
) -> Result<Option<PathBuf>, String> {
    if window.label() != "main" {
        return Err("窗口无权限".into());
    }
    let _guard = state
        .gate
        .try_lock()
        .map_err(|_| "正在处理数据，请稍候".to_string())?;
    let mut task = state
        .snapshot()
        .ok_or_else(|| "没有待处理的迁移任务".to_string())?;
    if !matches!(task.kind, Kind::Move) || state.verified.lock().unwrap().is_some() {
        return Err("当前无法重新选择目录".into());
    }
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title("选择新的存储目录")
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    let target = folder.path().to_owned();
    let base = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    validate_destination(&task.from, &target, &base).map_err(|e| format!("{e:#}"))?;
    let mut config = read_storage_config(&base);
    config.storage = if same_path(&target, &base) {
        String::new()
    } else {
        target.to_string_lossy().into_owned()
    };
    write_storage_config(&base, &config).map_err(|e| format!("{e:#}"))?;
    task.to = target.clone();
    *state.task.lock().unwrap() = Some(task);
    Ok(Some(target))
}

#[tauri::command]
pub async fn startup_skip(
    window: tauri::Window,
    app: tauri::AppHandle,
    state: tauri::State<'_, Startup>,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("窗口无权限".into());
    }
    let _guard = state
        .gate
        .try_lock()
        .map_err(|_| "正在处理数据，请稍候".to_string())?;
    let task = state
        .snapshot()
        .ok_or_else(|| "没有待处理的迁移任务".to_string())?;
    let base = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    if state.verified.lock().unwrap().is_some() {
        return Err("复制已完成".into());
    }
    let mut config = read_storage_config(&base);
    config.import_requested = false;
    if matches!(task.kind, Kind::Move) {
        if !task.from.join("mail.db").is_file() {
            return Err("请先连接原存储设备，再恢复原目录".into());
        }
        config.storage = if same_path(&task.from, &base) {
            String::new()
        } else {
            task.from.to_string_lossy().into_owned()
        };
        config.migrate_from.clear();
    }
    write_storage_config(&base, &config).map_err(|e| format!("{e:#}"))?;
    *state.task.lock().unwrap() = None;
    app.restart();
}