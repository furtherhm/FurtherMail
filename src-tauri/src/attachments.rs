use super::*;
use mail_parser::{MessageParser, MimeHeaders};
use std::io::Write;

use html5ever::tokenizer::{BufferQueue, StartTag, Token, TokenSink, TokenSinkResult, Tokenizer};
use std::{cell::RefCell, collections::HashSet};

#[derive(Default)]
struct ImageRefs(RefCell<HashSet<String>>);

fn cid_key(value: &str) -> String {
    let decoded = percent_encoding::percent_decode_str(value).decode_utf8();
    decoded.as_deref().unwrap_or(value).trim().trim_matches(['<', '>']).to_owned()
}

impl TokenSink for ImageRefs {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        if let Token::TagToken(tag) = token {
            if tag.kind == StartTag && &*tag.name == "img" {
                if let Some(src) = tag.attrs.iter().find(|a| &*a.name.local == "src") {
                    let value = src.value.trim();
                    if value.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("cid:")) {
                        self.0.borrow_mut().insert(cid_key(&value[4..]));
                    }
                }
            }
        }
        TokenSinkResult::Continue
    }
}

fn image_refs(m: &mail_parser::Message) -> HashSet<String> {
    if !m.attachments().any(|part| part.content_id().is_some()) {
        return HashSet::new();
    }
    let Some(html) = m.body_html(0) else { return HashSet::new() };
    let input = BufferQueue::default();
    input.push_back(html.as_ref().into());
    let parser = Tokenizer::new(ImageRefs::default(), Default::default());
    let _ = parser.feed(&input);
    parser.end();
    parser.sink.0.into_inner()
}

pub struct Entry {
    name: String,
    bytes: usize,
    category: &'static str,
    inline: bool,
}

pub fn entries(m: &mail_parser::Message) -> Vec<Entry> {
    let mut refs = image_refs(m);
    m.attachments()
        .map(|part| {
            let name = message::filename(part);
            let image = message::image_type(part.contents()).is_some();
            let category = if image {
                "图片"
            } else {
                match name
                    .rsplit('.')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "xls" | "xlsx" | "xlsm" | "csv" | "ods" => "表格",
                    "doc" | "docx" | "rtf" | "txt" | "odt" => "文档",
                    "ppt" | "pptx" | "odp" => "演示",
                    "pdf" => "PDF",
                    "zip" | "7z" | "rar" | "tar" | "gz" => "压缩包",
                    _ => "其他",
                }
            };
            Entry {
                name,
                bytes: part.contents().len(),
                category,
                inline: image && part.content_id().is_some_and(|cid| refs.remove(&cid_key(cid))),
            }
        })
        .collect()
}

pub fn index(db: &Connection, id: i64, entries: Vec<Entry>) -> Result<()> {
    db.execute("DELETE FROM attachment_index WHERE mail_id=?", [id])?;
    // Keep the MIME ordinal for save/preview, but count only separate files.
    let files = entries.iter().filter(|entry| !entry.inline).count() as i64;
    db.execute("UPDATE mail SET files=?1 WHERE id=?2 AND files<>?1", params![files, id])?;
    let mut stmt = db.prepare_cached("INSERT INTO attachment_index VALUES(?,?,?,?,?,?)")?;
    for (i, e) in entries.into_iter().enumerate() {
        stmt.execute(params![
            id,
            i as i64,
            e.name,
            e.bytes as i64,
            e.category,
            e.inline
        ])?;
    }
    Ok(())
}

pub fn list(db: &Connection, p: &Value) -> Result<Value> {
    let mut stmt=db.prepare(
        "SELECT m.id,a.idx,a.name,a.bytes,a.category,m.sender,m.subject,m.stamp,
        s.name IS NOT NULL, count(*) OVER()
        FROM attachment_index a JOIN mail m ON a.mail_id=m.id
        JOIN folder f ON f.id=m.folder AND f.validity=m.validity
        LEFT JOIN sent_source s ON s.name=f.name
        WHERE (?1 OR NOT a.inline_image) AND (?2='' OR a.category=?2)
        AND (?3='' OR instr(lower(a.name),lower(?3)) OR instr(lower(m.subject),lower(?3)) OR instr(lower(m.sender),lower(?3)))
        AND (?4='' OR (?4='sent')=(s.name IS NOT NULL))
        AND m.stamp>=?5 AND a.bytes>=?6
        ORDER BY CASE WHEN ?7 THEN a.bytes END DESC,m.stamp DESC,m.id DESC,a.idx LIMIT 50 OFFSET ?8")?;
    let field = |key: &str| p[key].as_str().unwrap_or_default().trim();
    let mut total = 0i64;
    let rows=stmt.query_map(params![p["inline"]==true,field("category"),field("q"),field("direction"),
        p["since"].as_i64().unwrap_or(0),p["min"].as_i64().unwrap_or(0),p["largest"]==true,p["offset"].as_i64().unwrap_or(0)], |r|{
        total=r.get(9)?;
        Ok(json!({"id":r.get::<_,i64>(0)?,"index":r.get::<_,i64>(1)?,"name":r.get::<_,String>(2)?,
            "bytes":r.get::<_,i64>(3)?,"category":r.get::<_,String>(4)?,"sender":r.get::<_,String>(5)?,
            "subject":r.get::<_,String>(6)?,"stamp":r.get::<_,i64>(7)?,"sent":r.get::<_,bool>(8)?}))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"rows":rows,"total":total}))
}

impl Store {
    pub fn save_attachments(&self, p: &Value) -> Result<Value> {
        let items: Vec<(i64, u32)> = serde_json::from_value(p["items"].clone())?;
        ensure!((1..=50).contains(&items.len()), "请选择当前页附件");
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return Ok(Value::Null);
        };
        let mut saved = 0;
        let mut failure = String::new();
        for (id, idx) in items {
            let result = (|| -> Result<()> {
                let raw = fs::read(self.path(id)?)?;
                let m = MessageParser::default()
                    .parse(&raw)
                    .context("无法解析邮件")?;
                let part = m.attachment(idx).context("附件不存在")?;
                let name = message::filename(part);
                let safe = name.trim_end_matches([' ', '.']);
                ensure!(
                    !safe.is_empty() && !safe.chars().any(char::is_control),
                    "文件名无效"
                );
                // Prefix also prevents Windows device names and collisions across messages.
                let path = dir.join(format!("{id}-{idx}-{safe}"));
                let mut file = fs::File::create_new(&path)?;
                if let Err(e) = file.write_all(part.contents()) {
                    drop(file);
                    let _ = fs::remove_file(path);
                    return Err(e.into());
                }
                Ok(())
            })();
            match result {
                Ok(()) => saved += 1,
                Err(e) => failure = e.to_string(),
            }
        }
        Ok(json!({"saved":saved,"failure":failure}))
    }
}
