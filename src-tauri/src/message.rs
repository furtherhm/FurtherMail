use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

// Identify raster formats by bytes, including application/octet-stream attachments.
pub fn image_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else if data.starts_with(b"BM") {
        Some("bmp")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}
pub fn save_embedded_image(p: &Value) -> Result<Value> {
    let (prefix, data) = p["src"].as_str().and_then(|s| s.split_once(',')).context("无效的图片")?;
    let bytes = STANDARD.decode(data.split_ascii_whitespace().collect::<String>())?;
    let kind = image_type(&bytes).context("不支持的图片格式")?;
    ensure!(prefix.eq_ignore_ascii_case(&format!("data:image/{kind};base64")), "图片格式不匹配");
    let file = rfd::FileDialog::new().set_file_name(format!("image.{kind}")).save_file();
    if let Some(path) = file {
        fs::write(path, bytes)?;
        return Ok(json!(true));
    }
    Ok(json!(false))
}

fn image_url(data: &[u8], kind: &str) -> String {
    format!("data:image/{kind};base64,{}", STANDARD.encode(data))
}
use lettre::{
    message::{header::ContentType, Attachment, MultiPart, SinglePart},
    transport::smtp::authentication::Credentials,
    SmtpTransport, Transport,
};
use mail_parser::{MessageParser, MimeHeaders};
use std::{collections::HashMap, sync::LazyLock};

pub static PICKS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Default::default);
pub fn pick() -> Result<Value> {
    register_files(rfd::FileDialog::new().pick_files().unwrap_or_default())
}
pub fn attachment_name(path: &Path, f: &Value) -> String {
    let candidate = f["name"].as_str().unwrap_or_default();
    if Path::new(candidate).file_name().and_then(|s| s.to_str()) == Some(candidate)
        && !candidate.contains([':', '\r', '\n', '\0']) {
        return candidate.to_owned();
    }
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
pub fn register_files(paths: Vec<PathBuf>) -> Result<Value> {
    let mut result = vec![];
    {
        let mut picks = PICKS.lock().unwrap();
        for path in paths {
            let token = uuid::Uuid::new_v4().to_string();
            result.push(json!({"name":path.file_name().unwrap_or_default().to_string_lossy(),"token":token}));
            picks.insert(token, path);
        }
    }
    Ok(json!(result))
}
pub fn transport(a: &Account, pw: &str) -> Result<SmtpTransport> {
    ensure!(!a.smtp.is_empty(), "请先设置 SMTP 服务器");
    let builder = if a.sstart {
        SmtpTransport::starttls_relay(&a.smtp)?
    } else {
        SmtpTransport::relay(&a.smtp)?
    };
    Ok(builder
        .port(a.sport)
        .credentials(Credentials::new(a.login.clone(), pw.into()))
        .timeout(Some(Duration::from_secs(60)))
        .build())
}
pub fn addresses(a: Option<&mail_parser::Address>) -> Vec<String> {
    a.into_iter()
        .flat_map(|v| v.iter())
        .filter_map(|v| v.address().map(String::from))
        .collect()
}
pub fn filename(part: &mail_parser::MessagePart) -> String {
    let name = part
        .attachment_name()
        .unwrap_or("attachment.bin")
        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
    if name.trim_matches([' ', '.']).is_empty() {
        "attachment.bin".into()
    } else {
        name
    }
}
fn recipient_parts(input: &str) -> impl Iterator<Item = &str> {
    input.split([',', ';', '，', '；', '\n', '\r']).map(str::trim).filter(|s| !s.is_empty())
}

impl Store {
    pub fn message(&self, id: i64, index: Option<u64>, op: &str) -> Result<Value> {
        let raw = fs::read(self.path(id)?)?;
        let m = MessageParser::default()
            .parse(&raw)
            .context("无法解析邮件")?;
        if op == "preview" {
            let part = m
                .attachment(index.context("缺少图片索引")?.try_into()?)
                .context("附件不存在")?;
            let bytes = part.contents();
            let kind = image_type(bytes).context("不支持的图片格式")?;
            return Ok(Value::String(image_url(bytes, kind)));
        }
        if op == "save" {
            let (name, data) = if let Some(i) = index {
                let part = m.attachment(i.try_into()?).context("附件不存在")?;
                (filename(part), part.contents())
            } else {
                (format!("mail-{id}.eml"), raw.as_slice())
            };
            if let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() {
                fs::write(path, data)?;
                return Ok(json!(true));
            }
            return Ok(json!(false));
        }
        // Bound the initial IPC payload. Other images remain available on demand.
        let mut budget = 12 * 1024 * 1024usize;
        let attachments=m.attachments().map(|part|{
 let bytes=part.contents();
 let kind=image_type(bytes);
 let cid=part.content_id();
 let src=kind.filter(|_|cid.is_some()&&bytes.len()<=budget).map(|kind|{
 budget-=bytes.len();
 image_url(bytes,kind)
 });
 json!({"name":filename(part),"size":bytes.len(),"cid":cid,"image":kind.is_some(),"src":src})
 }).collect::<Vec<_>>();
        Ok(json!({
        "to":addresses(m.to()), "cc":addresses(m.cc()), "reply":addresses(m.reply_to().or(m.from())),
        "mid":m.message_id(), "text":m.body_text(0), "html":m.body_html(0),
        "attachments":attachments
        }))
    }
    pub fn reedit(&self, id: i64) -> Result<Value> {
        let raw = fs::read(self.path(id)?)?;
        let m = MessageParser::default()
            .parse(&raw)
            .context("无法解析邮件")?;
        let mut inline = Vec::new();
        let mut files = Vec::new();
        for part in m.attachments() {
            let bytes = part.contents();
            let kind = image_type(bytes);
            let cid = part.content_id();
            if let (Some(kind), Some(cid)) = (kind, cid) {
                inline.push(json!({"cid": cid, "src": image_url(bytes, kind)}));
                continue;
            }
            let name = filename(part);
            let token = uuid::Uuid::new_v4().to_string();
            let dir = self.root.join("tmp").join(&token);
            fs::create_dir_all(&dir)?;
            let path = dir.join(&name);
            fs::write(&path, bytes)?;
            PICKS.lock().unwrap().insert(token.clone(), path);
            files.push(json!({"token": token, "name": name}));
        }
        Ok(json!({
            "to": addresses(m.to()).join(", "),
            "cc": addresses(m.cc()).join(", "),
            "bcc": addresses(m.bcc()).join(", "),
            "subject": m.subject().unwrap_or_default(),
            "html": m.body_html(0),
            "text": m.body_text(0),
            "inline": inline,
            "files": files
        }))
    }

    // IMAP APPEND stores an RFC message, with no SMTP envelope or required destination.
    pub fn draft_bytes(&self, a: &Account, p: &Value, message_id: &str) -> Result<Vec<u8>> {
        use lettre::message::{header, Mailbox, Mailboxes};
        let field = |k: &str| p[k].as_str().unwrap_or_default();
        let mut headers = header::Headers::new();
        headers.set(header::MessageId::from(format!("<{message_id}>")));
        headers.set(header::From::from(Mailboxes::from(a.email.parse::<Mailbox>()?)));
        headers.set(header::Subject::from(field("subject").to_owned()));
        headers.set(header::Date::new(std::time::SystemTime::now()));
        headers.set(header::MIME_VERSION_1_0);
        let mid = field("mid");
        if !mid.is_empty() && !mid.contains(['\r', '\n']) {
            headers.set(header::InReplyTo::from(format!("<{mid}>")));
            headers.set(header::References::from(format!("<{mid}>")));
        }
        // Preserve unfinished input and Bcc in the local draft payload only.
        for key in ["to", "cc"] {
            let mut valid = recipient_parts(field(key)).filter_map(|v| v.parse::<Mailbox>().ok()).peekable();
            if valid.peek().is_some() {
                let addresses: Mailboxes = valid.collect();
                if key == "to" {
                    headers.set(header::To::from(addresses));
                } else {
                    headers.set(header::Cc::from(addresses));
                }
            }
        }
        let mut raw = headers.to_string().into_bytes();
        raw.extend(self.message_body(p)?.formatted());
        Ok(raw)
    }

    fn build_message(
        &self,
        a: &Account,
        p: &Value,
        outgoing_id: &str,
    ) -> Result<(lettre::Message, Vec<(String, String)>)> {
        let field = |k: &str| p[k].as_str().unwrap_or_default();
        let mut builder = lettre::Message::builder()
            .message_id(Some(format!("<{outgoing_id}>")))
            .from(a.email.parse()?)
            .subject(field("subject"));
        ensure!(recipient_parts(field("to")).next().is_some(), "请输入收件人");
        let mut participants: Vec<(String, String)> = Vec::new();
        for key in ["to", "cc", "bcc"] {
            for addr in recipient_parts(field(key)) {
                let mailbox: lettre::message::Mailbox = addr
                    .parse()
                    .with_context(|| format!("邮箱地址无效 {addr}"))?;
                participants.push((
                    mailbox.email.to_string(),
                    mailbox.name.clone().unwrap_or_default(),
                ));
                builder = match key {
                    "to" => builder.to(mailbox),
                    "cc" => builder.cc(mailbox),
                    _ => builder.bcc(mailbox),
                };
            }
        }
        let mid = field("mid");
        if !mid.is_empty() && !mid.contains(['\r', '\n']) {
            builder = builder
                .in_reply_to(format!("<{mid}>"))
                .references(format!("<{mid}>"));
        }
        let mail = builder.multipart(self.message_body(p)?)?;
        Ok((mail, participants))
    }

    fn message_body(&self, p: &Value) -> Result<MultiPart> {
        let field = |k: &str| p[k].as_str().unwrap_or_default();
        let mut body = if field("html").trim().is_empty() {
            MultiPart::mixed().singlepart(SinglePart::plain(field("text").to_string()))
        } else {
            let text = field("text").to_string();
            let html = field("html").to_string();
            let images = p["inline"].as_array();
            let alternative = if images.is_none_or(Vec::is_empty) {
                MultiPart::alternative()
                    .singlepart(SinglePart::plain(text))
                    .singlepart(SinglePart::html(html))
            } else {
                let mut related = MultiPart::related().singlepart(SinglePart::html(html));
                for (i, item) in images.unwrap().iter().enumerate() {
                    let cid = item["cid"].as_str().context("内嵌图片标识无效")?;
                    let mime = item["mime"].as_str().unwrap_or("image/png");
                    ensure!(
                        matches!(
                            mime,
                            "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp"
                        ),
                        "不支持的内嵌图片格式"
                    );
                    let data = item["data"].as_str().context("内嵌图片内容无效")?;
                    let bytes = STANDARD.decode(data).context("内嵌图片解码失败")?;
                    let ext = match mime {
                        "image/png" => "png",
                        "image/jpeg" => "jpg",
                        "image/gif" => "gif",
                        "image/webp" => "webp",
                        _ => "bmp",
                    };
                    let name = format!("image-{}.{}", i + 1, ext);
                    related = related.singlepart(
                        Attachment::new_inline_with_name(cid.to_string(), name)
                            .body(bytes, ContentType::parse(mime)?),
                    );
                }
                MultiPart::alternative()
                    .singlepart(SinglePart::plain(text))
                    .multipart(related)
            };
            MultiPart::mixed().multipart(alternative)
        };
        let files = p["files"].as_array().context("附件列表无效")?;
        for f in files {
            let path = PICKS
                .lock()
                .unwrap()
                .get(f["token"].as_str().unwrap_or_default())
                .cloned()
                .context("请重新选择附件")?;
            let name = attachment_name(&path, f);
            body = body.singlepart(Attachment::new(name).body(
                fs::read(path)?,
                ContentType::parse("application/octet-stream")?,
            ));
        }
        if let Some(id) = p["forward"].as_i64() {
            let raw = fs::read(self.path(id)?)?;
            let m = MessageParser::default()
                .parse(&raw)
                .context("无法解析原邮件")?;
            for part in m.attachments() {
                body = body.singlepart(Attachment::new(filename(part)).body(
                    part.contents().to_vec(),
                    ContentType::parse("application/octet-stream")?,
                ));
            }
        }
        Ok(body)
    }

    pub fn send(&self, p: Value) -> Result<String> {
        let a = self.account()?;
        let outgoing_id = format!(
            "{}@{}",
            uuid::Uuid::new_v4(),
            a.email.rsplit('@').next().unwrap_or("furthermail.local")
        );
        let (mail, participants) = self.build_message(&a, &p, &outgoing_id)?;
        let smtp = transport(&a, &self.password(&a)?)?;
        smtp.send(&mail)
            .context("SMTP 未确认成功，请核实后再重发")?;
        if let Ok(db) = self.db() {
            let own = a.email.trim().to_lowercase();
            let _ = contacts::record(
                &db,
                &participants,
                contacts::current_stamp(),
                Some(&own),
            );
        }
        if let Some(id) = p["draftId"].as_i64() {
            let _ = drafts::remove_draft(self, id);
        }
        Ok(self.archive(&mail.formatted(), &outgoing_id, &a))
    }
}
