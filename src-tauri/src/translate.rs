use super::*;

const SERVICE: &str = "FurtherMail";
const KEY_USER: &str = "translate:api-key";
const DEFAULT_BASE: &str = "https://api.deepseek.com";
const DEFAULT_MODEL: &str = "deepseek-chat";
const DEFAULT_TARGET: &str = "简体中文";
const MAX_SEGMENTS: usize = 1000;
const MAX_SEGMENT_CHARS: usize = 12000;
const BATCH_CHARS: usize = 7000;
const BATCH_SEGMENTS: usize = 80;
const MAX_PARALLEL: usize = 3;
const MODE_COUNT: usize = 4;

const SYSTEM: &str = r#"你是专业的邮件翻译助手。用户给出一个 JSON 对象：subject 是邮件主题（可为空），sender 是发件人（仅用于理解上下文，不要翻译也不要在输出中出现），segments 是按段落划分的邮件文本数组。
请把邮件内容翻译成目标语言，只输出一个 JSON 对象，不要输出解释或 markdown 代码块。
要求：
1. 输出格式为 {"subject":"...","segments":[...]}
2. segments 数组的长度和顺序必须与输入完全一致，逐段对应
3. 已经是目标语言的段落原样返回
4. 人名、公司名、产品名、邮箱地址、网址、订单号、代码、型号保持原样
5. 占位符 ⟦0⟧、⟦1⟧ 等代表内嵌图片位置，必须原样保留在译文的对应位置，不得增删或改写
6. 保留主题中的 Re:、Fwd:、回复：、转发：等前缀
7. 译文准确、通顺，符合邮件语体，不要意译过度"#;

#[derive(Clone, Serialize, Deserialize)]
struct TranslateConfig {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    target: String,
}

struct ChatReply {
    value: Value,
    mode: usize,
}

fn fnv1a(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn strip_fence(content: &str) -> &str {
    let text = content.trim();
    if let Some(rest) = text.strip_prefix("```") {
        let rest = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        if let Some(end) = rest.rfind("```") {
            return rest[..end].trim();
        }
        return rest.trim();
    }
    text
}

fn parse_translation(value: &Value, count: usize) -> Option<(String, Vec<String>)> {
    let segments = value["segments"].as_array()?;
    if segments.len() != count {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for item in segments {
        out.push(item.as_str()?.to_string());
    }
    let subject = value["subject"].as_str().unwrap_or_default().trim().to_string();
    Some((subject, out))
}

// Mode 0 asks gateways that support it to skip model thinking, which is the
// main source of latency for translation. Later modes drop parameters that
// some OpenAI-compatible gateways or models reject.
fn request_body(config: &TranslateConfig, prompt: &str, mode: usize) -> Value {
    let mut body = json!({
        "model": config.model,
        "messages": [
            {"role": "system", "content": SYSTEM},
            {"role": "user", "content": prompt},
        ],
    });
    let Some(map) = body.as_object_mut() else {
        return body;
    };
    match mode {
        0 => {
            map.insert("thinking".into(), json!({"type": "disabled"}));
            map.insert("temperature".into(), json!(0.2));
            map.insert("response_format".into(), json!({"type": "json_object"}));
        }
        1 => {
            map.insert("temperature".into(), json!(0.2));
            map.insert("response_format".into(), json!({"type": "json_object"}));
        }
        2 => {
            map.insert("response_format".into(), json!({"type": "json_object"}));
        }
        _ => {}
    }
    body
}

fn api_error(text: &str) -> String {
    let detail = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| text.chars().take(300).collect());
    detail.trim().to_string()
}

fn chat(config: &TranslateConfig, key: &str, prompt: &str, start: usize) -> Result<ChatReply> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(15))
        .build()?;
    let base = config.base_url.trim().trim_end_matches('/');
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let mut last: Option<anyhow::Error> = None;
    for mode in start..MODE_COUNT {
        let body = request_body(config, prompt, mode);
        let mut request = client.post(&url).json(&body);
        if !key.is_empty() {
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .context("无法连接翻译接口，请检查网络或接口地址")?;
        let status = response.status();
        let text = response.text().unwrap_or_default();
        if matches!(status.as_u16(), 400 | 404 | 422) {
            last = Some(anyhow::anyhow!(
                "翻译接口返回错误（{}）：{}",
                status.as_u16(),
                api_error(&text)
            ));
            continue;
        }
        if !status.is_success() {
            anyhow::bail!(
                "翻译接口返回错误（{}）：{}",
                status.as_u16(),
                api_error(&text)
            );
        }
        let value: Value = serde_json::from_str(&text).context("翻译接口响应不是有效 JSON")?;
        let content = value["choices"][0]["message"]["content"]
            .as_str()
            .context("翻译接口响应缺少内容")?;
        let cleaned = strip_fence(content);
        let parsed = serde_json::from_str::<Value>(cleaned).with_context(|| {
            format!(
                "翻译结果格式异常：{}",
                content.trim().chars().take(120).collect::<String>()
            )
        })?;
        return Ok(ChatReply { value: parsed, mode });
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("翻译接口不可用")))
}

fn batch_chat(
    config: &TranslateConfig,
    key: &str,
    input: &Value,
    start: usize,
) -> Result<(String, Vec<String>, usize)> {
    let count = input["segments"].as_array().map(Vec::len).unwrap_or_default();
    let subject = input["subject"].as_str().unwrap_or_default();
    let prompt = format!(
        "请把下面的邮件内容翻译成{}。只输出 JSON，不要输出其他文字：\n{}",
        config.target, input
    );
    let first = chat(config, key, &prompt, start)?;
    if let Some((translated_subject, segments)) = parse_translation(&first.value, count) {
        let subject = if subject.trim().is_empty() {
            String::new()
        } else {
            translated_subject
        };
        return Ok((subject, segments, first.mode));
    }
    let retry = format!(
        "{prompt}\n\n必须只输出合法 JSON 对象，segments 数组长度必须为 {count}，与输入顺序一一对应，占位符 ⟦n⟧ 原样保留。"
    );
    let second = chat(config, key, &retry, first.mode)?;
    let (translated_subject, segments) =
        parse_translation(&second.value, count).context("翻译结果格式异常，请重试或更换模型")?;
    let subject = if subject.trim().is_empty() {
        String::new()
    } else {
        translated_subject
    };
    Ok((subject, segments, second.mode))
}

impl Store {
    fn translate_config(&self) -> Result<TranslateConfig> {
        let raw: String = self.db()?.query_row(
            "SELECT coalesce((SELECT value FROM setting WHERE key='translate_config'),'')",
            [],
            |r| r.get(0),
        )?;
        let mut config: TranslateConfig = serde_json::from_str(&raw).unwrap_or(TranslateConfig {
            base_url: String::new(),
            model: String::new(),
            target: String::new(),
        });
        if config.base_url.trim().is_empty() {
            config.base_url = DEFAULT_BASE.into();
        }
        if config.model.trim().is_empty() {
            config.model = DEFAULT_MODEL.into();
        }
        if config.target.trim().is_empty() {
            config.target = DEFAULT_TARGET.into();
        }
        Ok(config)
    }

    fn translate_key(&self) -> Result<String> {
        let entry = keyring::Entry::new(SERVICE, KEY_USER)?;
        entry
            .get_password()
            .context("请先在设置中填写翻译 API Key")
    }

    fn translate_has_key(&self) -> Result<bool> {
        Ok(self.db()?.query_row(
            "SELECT coalesce((SELECT value FROM setting WHERE key='translate_key_set'),'0')",
            [],
            |r| r.get::<_, String>(0),
        )? == "1")
    }

    fn translate_mode(&self) -> usize {
        self.db()
            .ok()
            .and_then(|db| {
                db.query_row(
                    "SELECT value FROM setting WHERE key='translate_mode'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .ok()
            })
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v < MODE_COUNT)
            .unwrap_or(0)
    }

    fn remember_mode(&self, mode: usize) {
        if mode > MODE_COUNT || mode == self.translate_mode() {
            return;
        }
        if let Ok(db) = self.db() {
            let _ = db.execute(
                "INSERT OR REPLACE INTO setting(key,value) VALUES('translate_mode',?)",
                [mode.to_string()],
            );
        }
    }

    pub fn translate_public(&self) -> Result<Value> {
        let config = self.translate_config()?;
        Ok(json!({
            "baseUrl": config.base_url,
            "model": config.model,
            "target": config.target,
            "hasKey": self.translate_has_key()?,
        }))
    }

    pub fn save_translate(&self, p: &Value) -> Result<Value> {
        let base = p["baseUrl"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .trim_end_matches('/')
            .to_string();
        let model = p["model"].as_str().unwrap_or_default().trim().to_string();
        let target = p["target"].as_str().unwrap_or_default().trim().to_string();
        let lower = base.to_ascii_lowercase();
        ensure!(
            lower.starts_with("http://") || lower.starts_with("https://"),
            "接口地址应以 http:// 或 https:// 开头"
        );
        let host = if lower.starts_with("https://") {
            &base[8..]
        } else {
            &base[7..]
        };
        ensure!(!host.trim_matches('/').is_empty(), "接口地址无效");
        ensure!(
            !model.is_empty() && model.chars().count() <= 200,
            "请填写模型名称"
        );
        ensure!(
            !target.is_empty() && target.chars().count() <= 40,
            "请选择目标语言"
        );
        let db = self.db()?;
        let config = TranslateConfig {
            base_url: base,
            model,
            target,
        };
        db.execute(
            "INSERT OR REPLACE INTO setting(key,value) VALUES('translate_config',?)",
            [serde_json::to_string(&config)?],
        )?;
        if p["clearKey"] == true {
            if let Ok(entry) = keyring::Entry::new(SERVICE, KEY_USER) {
                let _ = entry.delete_credential();
            }
            db.execute(
                "INSERT OR REPLACE INTO setting(key,value) VALUES('translate_key_set','0')",
                [],
            )?;
        } else if let Some(key) = p["key"].as_str().map(str::trim).filter(|k| !k.is_empty()) {
            ensure!(key.chars().count() <= 500, "API Key 过长");
            keyring::Entry::new(SERVICE, KEY_USER)?
                .set_password(key)
                .context("无法写入 系统凭据存储")?;
            db.execute(
                "INSERT OR REPLACE INTO setting(key,value) VALUES('translate_key_set','1')",
                [],
            )?;
        }
        self.translate_public()
    }

    pub fn translate(&self, p: &Value) -> Result<Value> {
        let id = p["id"].as_i64().context("缺少邮件编号")?;
        let subject = p["subject"].as_str().unwrap_or_default().trim().to_string();
        let sender = p["sender"].as_str().unwrap_or_default().trim().to_string();
        let items = p["segments"].as_array().context("缺少待翻译内容")?;
        ensure!(
            !items.is_empty() && items.len() <= MAX_SEGMENTS,
            "待翻译内容无效"
        );
        let mut segments = Vec::with_capacity(items.len());
        for item in items {
            let text = item.as_str().context("待翻译内容无效")?;
            ensure!(text.chars().count() <= MAX_SEGMENT_CHARS, "单段内容过长");
            segments.push(text.to_string());
        }
        let config = self.translate_config()?;
        let hash = fnv1a(
            serde_json::to_string(&json!({
                "base": config.base_url,
                "model": config.model,
                "target": config.target,
                "sender": sender,
                "subject": subject,
                "segments": segments,
            }))?
            .as_bytes(),
        );
        let force = p["force"] == true;
        let db = self.db()?;
        if !force {
            let cached: Option<(String, String)> = db
                .query_row(
                    "SELECT hash,payload FROM translation WHERE mail_id=? AND lang=?",
                    params![id, config.target],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();
            if let Some((saved_hash, payload)) = cached {
                if saved_hash == hash {
                    if let Ok(saved) = serde_json::from_str::<Value>(&payload) {
                        if saved["segments"].is_array() {
                            return Ok(json!({
                                "subject": saved["subject"],
                                "segments": saved["segments"],
                                "cached": true,
                            }));
                        }
                    }
                }
            }
        }
        let key = self.translate_key()?;
        let mut batches: Vec<(usize, usize)> = Vec::new();
        let mut start = 0;
        while start < segments.len() {
            let mut end = start;
            let mut chars = 0;
            while end < segments.len() && end - start < BATCH_SEGMENTS {
                let len = segments[end].chars().count();
                if end > start && chars + len > BATCH_CHARS {
                    break;
                }
                chars += len;
                end += 1;
            }
            batches.push((start, end));
            start = end;
        }
        let start_mode = self.translate_mode();
        let run = |range: &(usize, usize)| -> Result<(String, Vec<String>, usize)> {
            let input = json!({
                "subject": &subject,
                "sender": &sender,
                "segments": &segments[range.0..range.1],
            });
            batch_chat(&config, &key, &input, start_mode)
        };
        let mut outcomes: Vec<(String, Vec<String>, usize)> = Vec::with_capacity(batches.len());
        if batches.len() == 1 {
            outcomes.push(run(&batches[0])?);
        } else {
            for chunk in batches.chunks(MAX_PARALLEL) {
                let mut part: Vec<Result<(String, Vec<String>, usize)>> = Vec::with_capacity(chunk.len());
                std::thread::scope(|scope| {
                    let handles: Vec<_> = chunk
                        .iter()
                        .map(|range| {
                            let run_ref = &run;
                            scope.spawn(move || run_ref(range))
                        })
                        .collect();
                    for handle in handles {
                        part.push(
                            handle
                                .join()
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("翻译任务异常"))),
                        );
                    }
                });
                for item in part {
                    outcomes.push(item?);
                }
            }
        }
        let mut results: Vec<String> = Vec::with_capacity(segments.len());
        let mut translated_subject = subject.clone();
        let mut used_mode = MODE_COUNT;
        for (index, (subj, part, used)) in outcomes.into_iter().enumerate() {
            if index == 0 && !subject.is_empty() {
                translated_subject = subj;
            }
            results.extend(part);
            used_mode = used_mode.min(used);
        }
        if used_mode < MODE_COUNT {
            self.remember_mode(used_mode);
        }
        let payload = json!({
            "subject": translated_subject,
            "segments": results,
        });
        db.execute(
            "INSERT OR REPLACE INTO translation(mail_id,lang,hash,payload,updated) VALUES(?,?,?,?,strftime('%s','now'))",
            params![id, config.target, hash, serde_json::to_string(&payload)?],
        )?;
        Ok(json!({
            "subject": translated_subject,
            "segments": results,
            "cached": false,
        }))
    }

    pub fn translate_test(&self) -> Result<Value> {
        let config = self.translate_config()?;
        let key = self.translate_key()?;
        let input = json!({
            "subject": "Test",
            "sender": "",
            "segments": ["Hello, this is a translation test."],
        });
        let (subject, segments, mode) = batch_chat(&config, &key, &input, 0)?;
        self.remember_mode(mode);
        Ok(json!({
            "subject": subject,
            "sample": segments.first().cloned().unwrap_or_default(),
        }))
    }
}