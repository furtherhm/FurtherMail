use super::*;
use std::{
    ffi::{c_char, c_void, CStr, CString, OsStr},
    os::unix::ffi::OsStrExt,
    sync::OnceLock,
};
use tauri::Emitter;

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

extern "C" {
    fn furthermail_init_notifications() -> bool;
    fn furthermail_notify(title: *const c_char, body: *const c_char, id: i64);
    fn furthermail_local_minutes() -> u32;
    fn furthermail_files(context: *mut c_void, append: extern "C" fn(*mut c_void, *const c_char));
}

pub fn init(app: &tauri::AppHandle) {
    if unsafe { furthermail_init_notifications() } {
        let _ = APP.set(app.clone());
    }
}

#[no_mangle]
extern "C" fn furthermail_open_mail(id: i64) {
    if let Some(app) = APP.get() {
        background::open(app);
        if id > 0 {
            let _ = app.emit_to("main", "open-mail", id);
        }
    }
}

#[no_mangle]
extern "C" fn furthermail_notification_error(message: *const c_char) {
    if let Some(app) = APP.get() {
        let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
        let _ = app.emit_to("main", "notification-error", message);
    }
}

impl Store {
    pub fn show_notification(&self, title: &str, text: &str, mail_id: Option<i64>) -> Result<()> {
        ensure!(APP.get().is_some(), "请从 FurtherMail.app 启动以使用系统通知");
        let title = CString::new(title)?;
        let body = CString::new(text)?;
        // Cocoa copies both strings before starting the authorization request.
        unsafe { furthermail_notify(title.as_ptr(), body.as_ptr(), mail_id.unwrap_or_default()) };
        Ok(())
    }
}

pub fn local_minutes() -> u32 {
    unsafe { furthermail_local_minutes() }
}

pub fn clipboard_paths() -> Result<Vec<PathBuf>> {
    extern "C" fn append(context: *mut c_void, path: *const c_char) {
        // The native enumerator borrows this vector only until furthermail_files returns.
        let paths = unsafe { &mut *context.cast::<Vec<PathBuf>>() };
        let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
        paths.push(PathBuf::from(OsStr::from_bytes(bytes)));
    }
    let mut paths = Vec::new();
    unsafe { furthermail_files(std::ptr::from_mut(&mut paths).cast(), append) };
    Ok(paths)
}

#[test]
fn local_time_is_in_minutes_of_day() {
    assert!(local_minutes() < 1440);
}
