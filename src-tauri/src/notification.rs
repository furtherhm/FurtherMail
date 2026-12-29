use super::*;
use tauri::Emitter;
use tauri_winrt_notification::Toast;

impl Store {
    // Portable builds have no installer to register the Windows notification identity.
    fn register_sender(&self) -> Result<()> {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        static REGISTERED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        if REGISTERED.get().is_some() {
            return Ok(());
        }
        let icon = self.base.join("notification.png");
        let png = include_bytes!("../icons/notification.png");
        if fs::read(&icon).ok().as_deref() != Some(png.as_slice()) {
            fs::write(&icon, png).context("无法保存通知图标")?;
        }
        let path = format!(
            r"Software\Classes\AppUserModelId\{}",
            self.app.config().identifier
        );
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(path)
            .context("无法注册 FurtherMail 通知")?;
        key.set_value("DisplayName", &"FurtherMail")?;
        key.set_value("IconUri", &icon.as_os_str())?;
        key.set_value("IconBackgroundColor", &"0")?;
        let _ = REGISTERED.set(());
        Ok(())
    }

    pub fn show_notification(&self, title: &str, text: &str, mail_id: Option<i64>) -> Result<()> {
        self.register_sender()?;
        let app = self.app.clone();
        Toast::new(&self.app.config().identifier)
            .title(title)
            .text1(text)
            .on_activated(move |_| {
                background::open(&app);
                if let Some(id) = mail_id {
                    let _ = app.emit_to("main", "open-mail", id);
                }
                Ok(())
            })
            .show()
            .context("Windows 无法显示 FurtherMail 通知")?;
        Ok(())
    }
}
