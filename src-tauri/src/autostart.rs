use super::*;
use std::io::ErrorKind;
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
    RegKey,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "FurtherMail";
const SILENT: &str = " --autostart";
const VISIBLE: &str = " --autostart --show-window";

fn command(tray: bool) -> Result<String> {
    let exe = std::env::current_exe()?;
    let path = exe
        .to_str()
        .context("程序路径无法转换为 Windows 启动命令")?;
    Ok(format!("\"{path}\"{}", if tray { SILENT } else { VISIBLE }))
}

fn read_entry() -> Result<Option<String>> {
    let entry = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN, KEY_READ)
        .and_then(|key| key.get_value::<String, _>(NAME));
    match entry {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context("读取 FurtherMail 启动项失败"),
    }
}

// The Windows startup entry is the source of truth, including after moving a portable copy.
pub fn settings() -> Result<Value> {
    let Some(value) = read_entry()? else {
        return Ok(json!({"enabled":false, "tray":true, "moved":false}));
    };
    let tray = value.ends_with(SILENT);
    let executable = value
        .strip_suffix(if tray { SILENT } else { VISIBLE })
        .unwrap_or(&value)
        .trim_matches('"');
    ensure!(
        (tray || value.ends_with(VISIBLE)) && Path::new(executable).is_absolute(),
        "已有其他程序使用 FurtherMail 启动项，请先检查 Windows 启动设置"
    );
    Ok(
        json!({"enabled":true, "tray":tray, "moved":!same_path(Path::new(executable), &std::env::current_exe()?)}),
    )
}

pub fn save(p: &Value) -> Result<Value> {
    let enabled = p["enabled"].as_bool().context("缺少开机启动选项")?;
    let tray = p["tray"].as_bool().unwrap_or(true);
    let previous = settings()?;
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let cmd = command(tray)?;
        ensure!(
            cmd.encode_utf16().count() < 260,
            "程序路径过长，请移到较短的目录再开启自启动"
        );
        let (key, _) = user.create_subkey_with_flags(RUN, KEY_SET_VALUE)?;
        key.set_value(NAME, &cmd).context("无法保存 FurtherMail 启动项")?;
    } else if previous["enabled"] == true {
        user.open_subkey_with_flags(RUN, KEY_SET_VALUE)?
            .delete_value(NAME)
            .context("无法关闭 FurtherMail 开机自启动")?;
    }
    settings()
}
