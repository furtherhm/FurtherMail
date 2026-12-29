use super::*;
use imap::types::UnsolicitedResponse;
use std::{sync::atomic::AtomicU8, thread, time::Instant};
use tauri::{
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter,
};

pub const FLAGS: u8 = 1;
pub const INBOX: u8 = 2;
pub const FULL: u8 = 4;
pub const SENT: u8 = 8;
pub const RECENT_SENT: u8 = 16;

#[derive(Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Realtime,
    Timed,
    Manual,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub mode: Mode,
    minutes: u64,
    full_minutes: u64,
    pub indexing: bool,
}

impl Default for Schedule {
    fn default() -> Self {
        Self { mode: Mode::Realtime, minutes: 5, full_minutes: 30, indexing: true }
    }
}

impl Schedule {
    fn valid(&self) -> bool {
        (1..=1440).contains(&self.minutes) && (self.minutes..=1440).contains(&self.full_minutes)
    }
    fn interval(self) -> Duration {
        Duration::from_secs(self.minutes * 60)
    }
    fn full_interval(self) -> Duration {
        Duration::from_secs(self.full_minutes * 60)
    }
}

// A notification before the worker goes to sleep must survive until it waits.
#[derive(Default)]
pub struct Wake {
    ready: Mutex<bool>,
    cond: std::sync::Condvar,
}

impl Wake {
    fn signal(&self) {
        *self.ready.lock().unwrap() = true;
        self.cond.notify_one();
    }
    pub fn wait(&self) {
        let guard = self.ready.lock().unwrap();
        *self.cond.wait_while(guard, |ready| !*ready).unwrap() = false;
    }
}

#[derive(Default)]
pub struct Job {
    pub updates: updates::Updates,
    pub draft_windows: Mutex<std::collections::HashMap<i64, String>>,
    pub rule_preview: Mutex<Option<rules::Preview>>,
    pub index_error: Mutex<String>,
    pub status: Mutex<String>,
    pub running: AtomicBool,
    pub stop: AtomicBool,
    pub listener: Mutex<String>,
    pub flag_error: Mutex<String>,
    requests: AtomicU8,
    pub schedule: Mutex<Schedule>,
    pub configured: AtomicBool,
    pub index_wake: Wake,
    pub contact_wake: Wake,
    tray_count: Mutex<Option<i64>>,
    pub revision: std::sync::atomic::AtomicU64,
}
impl Job {
    pub fn show(&self, s: impl Into<String>) {
        *self.status.lock().unwrap() = s.into()
    }
    pub fn request(&self, mask: u8) {
        self.requests.fetch_or(mask, Ordering::SeqCst);
    }
    pub fn flags_pending(&self) -> bool {
        self.requests.load(Ordering::SeqCst) & FLAGS != 0
    }
    pub fn interrupted(&self) -> bool {
        self.requests.load(Ordering::SeqCst) & (FLAGS | FULL | SENT) != 0
    }
    pub fn mail_written(&self) {
        self.index_wake.signal();
        self.contact_wake.signal();
        self.changed();
    }
    pub fn realtime(&self) -> bool {
        self.configured.load(Ordering::SeqCst)
            && !self.stop.load(Ordering::SeqCst)
            && self.schedule.lock().unwrap().mode == Mode::Realtime
    }
    pub fn changed(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
    }
    fn listening(&self, s: &str) {
        *self.listener.lock().unwrap() = s.to_owned();
    }
}

pub fn open(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn tray(app: &tauri::App) -> Result<()> {
    let menu = MenuBuilder::new(app)
        .text("open", "打开 FurtherMail")
        .text("sync", "立即同步")
        .separator()
        .text("exit", "退出")
        .build()?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().context("缺少托盘图标")?.clone())
        .tooltip("FurtherMail · 点击打开")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => open(app),
            "sync" => {
                let store = app.state::<Store>();
                store.resume();
            }
            "exit" => {
                if let Some(w) = composer::active(app) {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                    let _ = w.emit("compose-notice", "请先保存并关闭写信窗口，再退出 FurtherMail");
                } else {
                    app.exit(0);
                }
            }
            _ => (),
        })
        .on_tray_icon_event(|tray, event| {
            if !cfg!(target_os = "macos") && matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                open(tray.app_handle())
            }
        })
        .build(app)?;
    Ok(())
}
impl Store {
    pub fn load_schedule(&self, db: &Connection) -> Result<()> {
        use rusqlite::OptionalExtension;
        let raw: Option<String> = db.query_row(
            "SELECT value FROM setting WHERE key='sync_schedule'", [], |r| r.get(0)
        ).optional()?;
        *self.job.schedule.lock().unwrap() = raw.and_then(|s| serde_json::from_str::<Schedule>(&s).ok())
            .filter(Schedule::valid).unwrap_or_default();
        let configured = db.query_row("SELECT EXISTS(SELECT 1 FROM account)", [], |r| r.get(0))?;
        self.job.configured.store(configured, Ordering::SeqCst);
        Ok(())
    }

    pub fn save_schedule(&self, p: Value) -> Result<()> {
        let schedule: Schedule = serde_json::from_value(p).context("收信设置无效")?;
        ensure!(schedule.valid(), "间隔应为 1–1440 分钟，完整核对间隔不能小于收信间隔");
        let mut current = self.job.schedule.lock().unwrap();
        if *current != schedule {
            self.db()?.execute("INSERT OR REPLACE INTO setting(key,value) VALUES('sync_schedule',?)",
                [serde_json::to_string(&schedule)?])?;
            if schedule.indexing && !current.indexing {
                self.job.index_wake.signal();
                self.job.contact_wake.signal();
            }
            *current = schedule;
            self.job.changed();
        }
        Ok(())
    }

    pub fn resume(&self) {
        self.job.stop.store(false, Ordering::SeqCst);
        self.job.request(FULL | FLAGS);
    }
    pub fn start(&self) {
        self.update_tray();
        let monitor = self.clone();
        thread::spawn(move || monitor.listen());
        let worker = self.clone();
        thread::spawn(move || worker.work());
    }

    pub fn notification_settings(&self) -> (String, String) {
        let read = |key: &str| {
            self.db()
                .ok()
                .and_then(|db| {
                    db.query_row("SELECT value FROM setting WHERE key=?", [key], |r| r.get(0))
                        .ok()
                })
                .unwrap_or_default()
        };
        (read("dnd_start"), read("dnd_end"))
    }

    pub fn set_notifications(&self, p: &Value) -> Result<()> {
        let start = p["dndStart"].as_str().unwrap_or_default().trim();
        let end = p["dndEnd"].as_str().unwrap_or_default().trim();
        for v in [start, end] {
            if !v.is_empty() {
                parse_hm(v).context("免打扰时间格式应为 HH:MM")?;
            }
        }
        let db = self.db()?;
        let tx = db.unchecked_transaction()?;
        for (key, value) in [("dnd_start", start), ("dnd_end", end)] {
            tx.execute(
                "INSERT OR REPLACE INTO setting(key,value) VALUES(?,?)",
                params![key, value],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn dnd_active(&self) -> bool {
        let (start, end) = self.notification_settings();
        let (Some(s), Some(e)) = (parse_hm(&start), parse_hm(&end)) else {
            return false;
        };
        if s == e {
            return false;
        }
        let Some(now) = local_minutes() else {
            return false;
        };
        if s < e {
            now >= s && now < e
        } else {
            now >= s || now < e
        }
    }

    pub fn update_tray(&self) {
        let mut last = self.job.tray_count.lock().unwrap();
        let Ok(unread) = self.db().and_then(|db| {
            Ok(db.query_row(
                "SELECT count(*) FROM mail m JOIN folder f ON f.id=m.folder AND f.validity=m.validity
                     WHERE m.seen=0 AND f.title NOT IN ('已发送','垃圾邮件','已删除','草稿箱')
                     AND f.name NOT IN (SELECT name FROM sent_source)",
                [],
                |r| r.get::<_, i64>(0),
            )?)
        }) else {
            return;
        };
        if *last == Some(unread) {
            return;
        }
        let tooltip = if unread > 0 {
            format!("FurtherMail · 未读 {unread} 封")
        } else {
            "FurtherMail · 点击打开".into()
        };
        if let Some(tray) = self.app.tray_by_id("main") {
            if let Some(base) = self.app.default_window_icon() {
                let icon = badge::unread(base, unread.min(100) as u32);
                if tray.set_icon(Some(icon)).is_ok() && tray.set_tooltip(Some(&tooltip)).is_ok() {
                    *last = Some(unread);
                }
            }
        }
        if let Some(window) = self.app.get_webview_window("main") {
            let title = if unread > 0 {
                format!("FurtherMail ({unread})")
            } else {
                "FurtherMail".into()
            };
            let _ = window.set_title(&title);
        }
    }
    fn work(&self) {
        let j = &self.job;
        let mut schedule = *j.schedule.lock().unwrap();
        let mut next = Instant::now();
        let mut poll = next + schedule.interval();
        let mut retry = 30;
        let mut retry_flags = None;
        let mut flag_delay = 30;
        let mut push_after = next;
        let mut inbox_retry = false;
        j.request(FLAGS);
        loop {
            thread::sleep(Duration::from_millis(500));
            if j.stop.load(Ordering::SeqCst) || !j.configured.load(Ordering::SeqCst) {
                continue;
            }
            let now = Instant::now();
            let current = *j.schedule.lock().unwrap();
            if current.mode != schedule.mode || current.minutes != schedule.minutes
                || current.full_minutes != schedule.full_minutes {
                schedule = current;
                poll = now + schedule.interval();
                next = now + schedule.full_interval();
                retry = 30;
            }
            let mut mask = j.requests.swap(0, Ordering::SeqCst);
            if schedule.mode != Mode::Realtime { mask &= !INBOX; }
            if schedule.mode == Mode::Manual {
                mask &= !(INBOX | RECENT_SENT);
            } else if now >= next {
                mask |= FULL | FLAGS;
            } else if now >= poll {
                mask |= RECENT_SENT;
                if inbox_retry || schedule.mode != Mode::Realtime || *j.listener.lock().unwrap() != "实时收件" {
                    mask |= INBOX;
                }
            }
            if retry_flags.is_some_and(|t| now >= t) {
                mask |= FLAGS;
            }
            // Coalesce bursts of IDLE events, without delaying explicit synchronizations.
            if mask & INBOX != 0 && mask & (FULL | SENT | RECENT_SENT) == 0 && now < push_after {
                j.request(INBOX);
                mask &= !INBOX;
            }
            if mask == 0 {
                continue;
            }
            if mask & FLAGS != 0 {
                let result = self.flush_flags();
                retry_flags = result
                    .is_err()
                    .then(|| Instant::now() + Duration::from_secs(flag_delay));
                flag_delay = if result.is_err() { (flag_delay * 2).min(900) } else { 30 };
                *j.flag_error.lock().unwrap() = result
                    .err()
                    .map(|e| format!("标记待重试 · {e}"))
                    .unwrap_or_default();
            }
            if mask & (FULL | INBOX | SENT | RECENT_SENT) == 0 {
                continue;
            }
            j.running.store(true, Ordering::SeqCst);
            j.show("正在连接 IMAP…");
            let full = mask & FULL != 0;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.sync(mask)));
            if full || mask & INBOX != 0 {
                inbox_retry = !matches!(result, Ok(Ok(_)));
            }
            match result {
                Ok(Ok(status)) => {
                    j.show(status);
                    if full {
                        next = Instant::now() + schedule.full_interval();
                        retry = 30;
                    }
                }
                other => {
                    let reason = match other {
                        Ok(Err(e)) => e.to_string(),
                        _ => "同步异常".into(),
                    };
                    if schedule.mode == Mode::Manual {
                        j.show(reason);
                    } else if full {
                        j.show(format!("{reason} · {retry} 秒后重试"));
                        next = Instant::now() + Duration::from_secs(retry);
                        retry = (retry * 2).min(900);
                    } else {
                        j.show(format!("{reason} · 等待下次检查"));
                    }
                }
            }
            if full || mask & (SENT | RECENT_SENT) != 0 {
                poll = Instant::now() + schedule.interval();
            }
            if full || mask & INBOX != 0 {
                push_after = Instant::now() + Duration::from_secs(10);
            }
            if full || mask & SENT != 0 {
                j.changed();
                self.update_tray();
            }
            j.running.store(false, Ordering::SeqCst);
        }
    }

    fn listen(&self) {
        let j = &self.job;
        let mut delay = 5;
        loop {
            if !j.realtime() {
                let mode = j.schedule.lock().unwrap().mode;
                j.listening(match mode {
                    Mode::Manual => "手动收件",
                    Mode::Timed => "定时收件",
                    Mode::Realtime => "",
                });
                delay = 5;
                thread::sleep(Duration::from_secs(2));
                continue;
            }
            j.listening("连接中");
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.watch_inbox(&mut delay)
            }));
            if !j.realtime() { continue; }
            let supported = matches!(res, Ok(Ok(())));
            let wait = if supported {
                j.listening("定时收件");
                300
            } else {
                j.listening("断线重连中");
                let seconds = delay;
                delay = (delay * 2).min(300);
                seconds
            };
            for _ in 0..wait {
                if !j.realtime() {
                    break;
                }
                thread::sleep(Duration::from_secs(1));
            }
        }
    }
    fn watch_inbox(&self, delay: &mut u64) -> Result<()> {
        let a = self.account()?;
        let mut s = sync::login(&a, &self.password(&a)?)?;
        if !s.capabilities()?.has_str("IDLE") {
            let _ = s.logout();
            return Ok(());
        }
        let mut count = s.examine("INBOX")?.exists;
        if self.job.realtime() && !self.job.running.load(Ordering::SeqCst) {
            self.job.request(INBOX);
        }
        while self.job.realtime() {
            self.job.listening("实时收件");
            let mut bye = false;
            let result = s
                .idle()
                .timeout(Duration::from_secs(120))
                .keepalive(false)
                .wait_while(|event| {
                    bye = matches!(event, UnsolicitedResponse::Bye { .. });
                    match event {
                        UnsolicitedResponse::Exists(n) => {
                            let increased = n > count;
                            count = n;
                            !increased
                        }
                        UnsolicitedResponse::Expunge(_) => {
                            count = count.saturating_sub(1);
                            true
                        }
                        _ => !bye,
                    }
                })?;
            ensure!(!bye, "服务器已断开");
            *delay = 5;
            if self.job.realtime() && result == imap::extensions::idle::WaitOutcome::MailboxChanged {
                self.job.request(INBOX);
                thread::sleep(Duration::from_millis(800));
            }
        }
        Ok(())
    }

    pub fn notify(&self, count: usize, mail_id: Option<i64>) {
        if self.dnd_active() {
            return;
        }
        let text = format!(
            "收件箱收到 {count} 封新邮件，点击{}",
            if mail_id.is_some() {
                "打开最新邮件"
            } else {
                "查看"
            }
        );
        if let Err(err) = self.show_notification("新邮件", &text, mail_id) {
            let _ = self.app.emit_to(
                "main",
                "notification-error",
                format!("收到 {count} 封新邮件，{err:#}"),
            );
        }
    }
}

fn parse_hm(value: &str) -> Option<u32> {
    let (h, m) = value.trim().split_once(':')?;
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}

#[cfg(windows)]
fn local_minutes() -> Option<u32> {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    unsafe {
        let mut now: SystemTime = std::mem::zeroed();
        GetLocalTime(&mut now);
        Some(now.hour as u32 * 60 + now.minute as u32)
    }
}

#[cfg(target_os = "macos")]
fn local_minutes() -> Option<u32> {
    Some(macos::local_minutes())
}
