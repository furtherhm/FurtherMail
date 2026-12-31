use super::*;
use tauri::Emitter;

pub fn active(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    app.webview_windows()
        .into_values()
        .find(|w| w.label().starts_with("compose-"))
}

impl Store {
    pub fn dispatch(&self, window: &tauri::Window, op: &str, p: Value) -> Result<Value> {
        let label = window.label();
        if label == "main" {
            if op == "open_composer" {
                let _gate = self.job.updates.composer_gate.try_lock().ok().context("正在安装更新")?;
                return self.open_composer(&p);
            }
            if matches!(
                op,
                "restart" | "connect" | "choose_storage" | "reset_storage"
            ) {
                ensure!(active(&self.app).is_none(), "请先保存并关闭写信窗口");
            }
            if op == "delete" {
                let owners = self.job.draft_windows.lock().unwrap();
                for id in p["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                {
                    ensure!(!owners.contains_key(&id), "请先关闭正在编辑的草稿");
                }
            }
            return self.run(op, p);
        }
        ensure!(label.starts_with("compose-"), "窗口无权限");
        match op {
            "state" | "contacts" | "contact_save" | "contact_delete" | "mail_row" | "read"
            | "preview" | "reedit" | "set_signature" | "pick" => self.run(op, p),
            "clipboard_files" => message::register_files(clipboard_paths()?),
            "draft_load" | "save_draft" | "send" | "discard_draft" => {
                let id = if matches!(op, "draft_load" | "discard_draft") {
                    Some(p["id"].as_i64().context("缺少草稿编号")?)
                } else {
                    p["draftId"].as_i64()
                };
                if let Some(id) = id {
                    ensure!(
                        self.job
                            .draft_windows
                            .lock()
                            .unwrap()
                            .get(&id)
                            .map(String::as_str)
                            == Some(label),
                        "草稿已在其他窗口编辑"
                    );
                    if op == "discard_draft" {
                        let synced = drafts::remove_draft(self, id)?;
                        self.announce();
                        if !synced {
                            let _ = self.app.emit_to("main", "compose-notice", "本地草稿已删除，服务器副本删除失败");
                        }
                        return Ok(Value::Null);
                    }
                }
                if op == "save_draft" {
                    let result = self.save_draft(&p, label)?;
                    if result["uploaded"] != true {
                        let _ = self.app.emit_to("main", "compose-notice", "已保存到本地草稿箱，服务器同步失败");
                    }
                    return Ok(result);
                }
                let result = self.run(op, p)?;
                if op == "send" {
                    let _ = self.clear_recovery(label);
                    let _ = self.app.emit_to("main", "compose-notice", &result);
                }
                Ok(result)
            }
            "snapshot" => self.snapshot(label, p),
            "clear_recovery" => {
                self.clear_recovery(label)?;
                Ok(Value::Null)
            }
            "close_composer" => {
                self.clear_recovery(label)?;
                window.destroy()?;
                Ok(Value::Null)
            }
            _ => anyhow::bail!("窗口无权限"),
        }
    }

    fn open_composer(&self, p: &Value) -> Result<Value> {
        let kind = p["kind"].as_str().unwrap_or_default();
        let title = match kind {
            "new" => "写邮件",
            "draft" => "编辑草稿",
            "again" => "再次编辑",
            "reply" => "回复",
            "all" => "全部回复",
            "fw" => "转发",
            _ => anyhow::bail!("未知写信方式"),
        };
        let id = p["id"].as_i64().unwrap_or_default();
        ensure!(if kind == "new" { id == 0 } else { id > 0 }, "邮件编号错误");
        let label = format!("compose-{kind}-{id}-{}", uuid::Uuid::new_v4());
        if kind == "draft" {
            let mut owners = self.job.draft_windows.lock().unwrap();
            if let Some(existing) = owners.get(&id).cloned() {
                drop(owners);
                if let Some(w) = self.app.get_webview_window(&existing) {
                    w.show()?;
                    w.unminimize()?;
                    w.set_focus()?;
                }
                return Ok(Value::Null);
            }
            owners.insert(id, label.clone());
        }
        let result = tauri::WebviewWindowBuilder::new(
            &self.app,
            &label,
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title(format!("{title} · FurtherMail"))
        .inner_size(1120., 780.)
        .min_inner_size(800., 560.)
        .center()
        .maximized(true)
        .build();
        if result.is_err() && kind == "draft" {
            self.job.draft_windows.lock().unwrap().remove(&id);
        }
        result?;
        Ok(Value::Null)
    }
}

#[cfg(target_os = "macos")]
use crate::macos::clipboard_paths;

#[cfg(windows)]
fn clipboard_paths() -> Result<Vec<PathBuf>> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::{
        System::DataExchange::{
            CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        },
        UI::Shell::DragQueryFileW,
    };
    const CF_HDROP: u32 = 15;
    struct Clipboard;
    impl Drop for Clipboard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let mut paths = Vec::new();
    // The HDROP belongs to the clipboard and is valid only while open.
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) == 0 {
            return Ok(paths);
        }
        let mut retries = 5;
        while OpenClipboard(null_mut()) == 0 {
            ensure!(retries > 0, "剪贴板正忙，请重新粘贴");
            retries -= 1;
            std::thread::sleep(Duration::from_millis(15));
        }
        let _guard = Clipboard;
        let handle = GetClipboardData(CF_HDROP);
        if handle.is_null() {
            return Ok(paths);
        }
        for i in 0..DragQueryFileW(handle, u32::MAX, null_mut(), 0) {
            let size = DragQueryFileW(handle, i, null_mut(), 0) + 1;
            let mut buf = vec![0; size as usize];
            let len = DragQueryFileW(handle, i, buf.as_mut_ptr(), size);
            paths.push(PathBuf::from(OsString::from_wide(&buf[..len as usize])));
        }
    }
    ensure!(
        paths.iter().all(|p| p.is_file()),
        "请仅复制可访问的文件，文件夹请先压缩"
    );
    Ok(paths)
}
