use super::*;

const LABEL: &str = "com.furthermail.client";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Agent {
    label: String,
    program_arguments: Vec<String>,
    run_at_load: bool,
}

fn location() -> Result<PathBuf> {
    let home = std::env::home_dir().context("无法确定用户主目录")?;
    Ok(home
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist")))
}

fn read(path: &Path, exe: &Path) -> Result<Value> {
    if !path.try_exists()? {
        return Ok(json!({"enabled":false, "tray":true, "moved":false}));
    }
    let agent: Agent = plist::from_file(path).context("读取 FurtherMail 登录启动项失败")?;
    let args = &agent.program_arguments;
    ensure!(
        agent.label == LABEL
            && agent.run_at_load
            && (args.len() == 2 || (args.len() == 3 && args[2] == "--show-window"))
            && args[1] == "--autostart"
            && Path::new(&args[0]).is_absolute(),
        "登录启动项格式不符，请检查 FurtherMail 的 LaunchAgent"
    );
    Ok(json!({"enabled":true, "tray":args.len()==2, "moved":!same_path(Path::new(&args[0]),exe)}))
}

fn update(path: &Path, exe: &Path, p: &Value) -> Result<Value> {
    let enabled = p["enabled"].as_bool().context("缺少开机启动选项")?;
    let current = read(path, exe)?;
    if enabled {
        let mut args = vec![
            exe.to_str().context("无效程序路径")?.to_owned(),
            "--autostart".into(),
        ];
        if !p["tray"].as_bool().unwrap_or(true) {
            args.push("--show-window".into());
        }
        let agent = Agent {
            label: LABEL.into(),
            program_arguments: args,
            run_at_load: true,
        };
        fs::create_dir_all(path.parent().context("无效启动目录")?)?;
        let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
        plist::to_file_xml(&tmp, &agent)?;
        fs::rename(tmp, path)?;
    } else if current["enabled"] == true {
        fs::remove_file(path)?;
    }
    read(path, exe)
}

pub fn settings() -> Result<Value> {
    read(&location()?, &std::env::current_exe()?)
}

pub fn save(p: &Value) -> Result<Value> {
    update(&location()?, &std::env::current_exe()?, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_agent_roundtrip() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = dir.join("agent.plist");
        let exe = Path::new("/Applications/测试 & Mail.app/Contents/MacOS/furthermail");
        assert_eq!(read(&path, exe)?["enabled"], false);
        for tray in [true, false] {
            let saved = update(&path, exe, &json!({"enabled":true,"tray":tray}))?;
            assert_eq!(saved, json!({"enabled":true,"tray":tray,"moved":false}));
            assert_eq!(read(&path, Path::new("/other"))?["moved"], true);
        }
        assert_eq!(
            update(&path, exe, &json!({"enabled":false}))?["enabled"],
            false
        );
        assert!(!path.exists());
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn unrelated_agent_is_preserved() -> Result<()> {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::write(&path, "other")?;
        assert!(update(&path, Path::new("/furthermail"), &json!({"enabled":true})).is_err());
        assert_eq!(fs::read_to_string(&path)?, "other");
        fs::remove_file(path)?;
        Ok(())
    }
}
