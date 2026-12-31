use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use mail_parser::MessageParser;

pub(super) fn catalog(c: &Config) -> Vec<Value> {
    let mut tools = vec![];
    let mut add = |name: &str, description: &str, fields: &str, required: &[&str], read: bool| {
        let mut properties = json!({});
        for key in fields.split_whitespace() {
            properties[key] = match key {
                "id" => json!({"type":"integer","minimum":1}),
                "index" | "offset" => json!({"type":"integer","minimum":0}),
                "folder" | "dateFrom" | "dateTo" => json!({"type":"integer"}),
                "limit" => json!({"type":"integer","minimum":1,"maximum":50}),
                "star" | "unread" | "attach" | "value" => json!({"type":"boolean"}),
                _ => json!({"type":"string","maxLength":if key=="text"{32000}else{512}}),
            };
        }
        tools.push(json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},"annotations":{"readOnlyHint":read}}))
    };
    if c.read {
        add(
            "list_folders",
            "Local folder IDs and counts. Inbox -4, sent -1, drafts -2, all 0.",
            "",
            &[],
            true,
        );
        add("list_emails","Newest first. Default inbox, limit 10. stamp is Unix seconds. Optional unread, star and has attachments (attach) filters.","folder limit unread star attach",&[],true);
        add(
            "get_email",
            "Read plain text without changing seen state. Offset in characters, 24000 per call.",
            "id offset",
            &["id"],
            true,
        );
        if c.search {
            add("search_emails","Search all indexed folders by default. q is full text. dateFrom/dateTo are inclusive Unix seconds. Newest first, default 10.","folder limit q from to dateFrom dateTo star unread attach",&[],true);
        }
        if c.attachments {
            add(
                "list_attachments",
                "List attachment names, byte sizes and zero-based indexes.",
                "id",
                &["id"],
                true,
            );
            add(
                "read_attachment",
                "Read one attachment as base64 (maximum 1 MiB).",
                "id index",
                &["id", "index"],
                true,
            );
        }
        if c.flags {
            add(
                "mark_as_read",
                "Set seen state. false marks unread.",
                "id value",
                &["id", "value"],
                false,
            );
            add(
                "star_email",
                "Set star state.",
                "id value",
                &["id", "value"],
                false,
            );
        }
    }
    if c.contacts {
        add(
            "list_contacts",
            "Search contact names or email addresses. Default 10.",
            "q limit",
            &[],
            true,
        );
    }
    if c.drafts {
        if c.read {
            add("create_reply_draft", "Save a threaded reply draft to the original sender. Provide only the new text. FurtherMail quotes the original formatting and embedded images locally, without ordinary attachments. Does not send.", "id text", &["id","text"], false);
        }
        add("create_draft","Create an editable plain text draft and attempt IMAP draft sync. Optional single email address.","to subject text",&["subject","text"],false);
    }
    if c.sending != Sending::Off {
        add("send_email","Send plain text to one email address. Only when explicitly requested. Never auto-retry.","to subject text",&["to","subject","text"],false);
        if c.read {
            add("reply_email","Reply to the original Reply-To or From, preserving thread, original formatting and embedded images. Provide only new text. Never auto-retry.","id text",&["id","text"],false);
            add("forward_email","Forward original plain text to one address, without attachments. Never auto-retry.","id to text",&["id","to","text"],false);
        }
    }
    tools
}

fn validate(schema: &Value, args: &Value) -> Result<()> {
    for k in schema["required"].as_array().unwrap() {
        ensure!(args.get(k.as_str().unwrap()).is_some(), "缺少参数 {k}");
    }
    for (key, v) in args.as_object().context("需要对象参数")? {
        let spec = &schema["properties"][key];
        let ok = match spec["type"].as_str() {
            Some("integer") => v.as_i64().is_some_and(|n| {
                n >= spec["minimum"].as_i64().unwrap_or(i64::MIN)
                    && n <= spec["maximum"].as_i64().unwrap_or(i64::MAX)
            }),
            Some("boolean") => v.is_boolean(),
            Some("string") => v.as_str().is_some_and(|s| {
                !s.contains('\0')
                    && s.chars().count() <= spec["maxLength"].as_u64().unwrap() as usize
            }),
            _ => false,
        };
        ensure!(ok, "无效参数 {key}");
    }
    Ok(())
}

fn raw_message(store: &Store, id: i64) -> Result<Vec<u8>> {
    let path = store.path(id).context("邮件不存在")?;
    ensure!(
        fs::metadata(&path)?.len() <= 64 * 1024 * 1024,
        "邮件超过 64 MiB，请在客户端打开"
    );
    fs::read(path).context("本地邮件读取失败")
}

pub(super) fn execute(
    store: &Store,
    cfg: &Config,
    revision: u64,
    tool: &Value,
    mut args: Value,
) -> Result<Value> {
    validate(&tool["inputSchema"], &args)?;
    let name = tool["name"].as_str().unwrap();
    let id = args["id"].as_i64().unwrap_or_default();
    let limit = args["limit"].as_u64().unwrap_or(10) as usize;
    let service = store.app.state::<Shared>();
    service.lock().unwrap().check(revision)?;
    match name {
        "list_folders" => local::folders(&store.db()?),
        "list_emails" | "search_emails" => {
            if name == "list_emails" && args.get("folder").is_none() {
                args["folder"] = json!(-4)
            }
            let mut result = search::list(&store.db()?, &args, false)?;
            let rows = result["rows"].as_array_mut().unwrap();
            if rows.len() > limit {
                rows.truncate(limit);
                result["more"] = json!(true);
            }
            Ok(result)
        }
        "list_contacts" => {
            let query = args["q"].as_str().unwrap_or("").to_lowercase();
            let contacts = store.contacts()?;
            let rows = contacts
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| {
                    ["name", "email"]
                        .iter()
                        .any(|k| v[*k].as_str().unwrap_or("").to_lowercase().contains(&query))
                })
                .take(limit)
                .map(|v| json!({"name":v["name"],"email":v["email"]}))
                .collect::<Vec<_>>();
            Ok(json!(rows))
        }
        "star_email" | "mark_as_read" => {
            store.mark(
                id,
                if name == "star_email" { "star" } else { "seen" },
                args["value"] == true,
            )?;
            store.notify_changed();
            Ok(json!({"id":id,"value":args["value"]}))
        }
        "get_email" | "list_attachments" | "read_attachment" => {
            let raw = raw_message(store, id)?;
            let m = MessageParser::default()
                .parse(&raw)
                .context("无法解析原邮件")?;
            if name == "list_attachments" {
                return Ok(json!(m.attachments().enumerate().map(|(index,p)|json!({"index":index,"name":message::filename(p),"bytes":p.contents().len()})).collect::<Vec<_>>()));
            }
            if name == "read_attachment" {
                let part = m
                    .attachment(args["index"].as_u64().unwrap().try_into()?)
                    .context("附件不存在")?;
                ensure!(part.contents().len() <= 1024 * 1024, "附件超过 1 MiB");
                return Ok(
                    json!({"name":message::filename(part),"base64":STANDARD.encode(part.contents())}),
                );
            }
            let mut row = search::row(&store.db()?, id)?;
            ensure!(row.is_object(), "邮件不存在");
            let offset = args["offset"].as_u64().unwrap_or_default() as usize;
            let body = m.body_text(0).unwrap_or_default();
            let mut chars = body.chars().skip(offset);
            row["text"] = json!(chars.by_ref().take(24000).collect::<String>());
            if chars.next().is_some() {
                row["nextOffset"] = json!(offset + 24000);
            }
            row["to"] = json!(message::addresses(m.to()));
            row["cc"] = json!(message::addresses(m.cc()));
            row["replyTo"] = json!(message::addresses(m.reply_to().or(m.from())));
            Ok(row)
        }
        "create_draft" | "create_reply_draft" | "send_email" | "reply_email" | "forward_email" => {
            compose(store, cfg, revision, name, id, &args)
        }
        _ => anyhow::bail!("未知工具"),
    }
}

fn compose(
    store: &Store,
    cfg: &Config,
    revision: u64,
    name: &str,
    id: i64,
    args: &Value,
) -> Result<Value> {
    let account = store.account().context("请先配置邮箱账户")?;
    let mut to = args["to"].as_str().unwrap_or("").trim().to_owned();
    let mut subject = args["subject"].as_str().unwrap_or("").to_owned();
    let mut text = args["text"].as_str().unwrap_or("").to_owned();
    let mut mid = String::new();
    let reply = matches!(name, "reply_email" | "create_reply_draft");
    if reply || name == "forward_email" {
        let raw = raw_message(store, id)?;
        let m = MessageParser::default()
            .parse(&raw)
            .context("无法解析原邮件")?;
        let original = m.subject().unwrap_or_default();
        if reply {
            let addresses = message::addresses(m.reply_to().or(m.from()));
            ensure!(addresses.len() == 1, "原邮件回复地址不唯一，请在客户端核对");
            to = addresses[0].clone();
            mid = m.message_id().unwrap_or_default().to_owned();
            ensure!(!mid.contains(['\r', '\n', '<', '>']), "原邮件标识无效");
            subject = if original.to_ascii_lowercase().starts_with("re:") {
                original.into()
            } else {
                format!("Re: {original}")
            };
        } else {
            subject = format!("Fwd: {original}");
            let from = message::addresses(m.from()).join(", ");
            let body = m.body_text(0).unwrap_or_default();
            text.push_str(&format!(
                "\n\n----- 转发邮件 -----\n发件人: {from}\n主题: {original}\n\n{body}"
            ));
        }
    }
    ensure!(
        !subject.chars().any(char::is_control) && subject.len() <= 2048,
        "主题不合法"
    );
    ensure!(text.len() <= 128 * 1024, "正文过长");
    if !to.is_empty() || name != "create_draft" {
        ensure!(
            !to.contains([',', ';', '，', '；', '\r', '\n'])
                && to.parse::<lettre::Address>().is_ok(),
            "请提供单个有效邮箱地址"
        );
    }
    let mut mail = json!({"to":to,"subject":subject,"text":text,"mid":mid,"files":[]});
    if reply {
        ensure!(!text.trim().is_empty(), "回复正文不能为空");
        let mut body = quote_body(store, revision, id, &text)?;
        for key in ["html", "text", "editorHtml", "inline"] {
            mail[key] = body[key].take();
        }
    } else if name == "create_draft" {
        mail["html"] = json!(format!(
            "<p>{}</p>",
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('\n', "<br>")
        ));
    }
    if matches!(name, "create_draft" | "create_reply_draft") {
        store
            .app
            .state::<Shared>()
            .lock()
            .unwrap()
            .check(revision)?;
        // MCP does not own a compose window. Leave the draft available for editing.
        let draft = store
            .save_draft(&mail, "")
            .context("草稿保存失败，请核对草稿箱")?;
        return Ok(json!({"id":draft["id"],"uploaded":draft["uploaded"]==true}));
    }
    ensure!(!text.trim().is_empty(), "邮件正文不能为空");
    if cfg.sending == Sending::Confirm {
        approve(store, revision, &mail, &account, name)?;
    }
    store
        .app
        .state::<Shared>()
        .lock()
        .unwrap()
        .check(revision)?;
    ensure!(account == store.account()?, "账户已变更，请重新确认");
    let status = store
        .send(mail)
        .context("发送未确认，请检查已发送邮件及 SMTP 设置，勿自动重试")?;
    let _ = store.app.emit_to("main", "compose-notice", &status);
    Ok(json!({"sent":true,"to":to}))
}
