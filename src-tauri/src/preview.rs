use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use calamine::{Data, Dimensions, Reader, Xls, Xlsx};
use mail_parser::MessageParser;
use std::io::{Cursor, Read};
use zip::ZipArchive;

const MB: usize = 1024 * 1024;
const LIMIT: &str = "内容超出预览范围，请另存为后打开";

pub fn inspect(store: &Store, id: i64, p: &Value) -> Result<Value> {
    let index = p["index"].as_u64().context("缺少附件序号")? as usize;
    let raw = fs::read(store.path(id)?)?;
    let mail = MessageParser::default()
        .parse(&raw)
        .context("无法解析邮件")?;
    let part = mail.attachment(index.try_into()?).context("附件不存在")?;
    let bytes = part.contents();
    ensure!(bytes.len() <= 32 * MB, "附件超过 32 MB，请另存为后打开");
    let name = message::filename(part);
    let ext = name
        .rsplit_once('.')
        .map(|x| x.1)
        .unwrap_or("")
        .to_ascii_lowercase();
    let sheet = p["sheet"].as_u64().unwrap_or(0) as usize;
    match ext.as_str() {
        "xlsx" | "xlsm" | "xls" => {
            workbook(bytes, sheet).context("无法读取表格，请检查文件是否加密或损坏")
        }
        "docx" => word(bytes).context("无法读取 Word 文档，请检查文件是否加密或损坏"),
        "pdf" => {
            ensure!(
                bytes.windows(5).take(1024).any(|b| b == b"%PDF-"),
                "不是有效的 PDF 文件"
            );
            Ok(json!(STANDARD.encode(bytes)))
        }
        "txt" | "log" | "json" | "xml" | "csv" | "tsv" | "ini" | "sql" => {
            ensure!(bytes.len() <= 8 * MB, "文本超过 8 MB，请另存为后打开");
            Ok(json!(STANDARD.encode(bytes)))
        }
        _ => anyhow::bail!("该附件暂不支持预览"),
    }
}

fn archive(bytes: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() <= 4096, "{LIMIT}");
    let mut left = 96 * MB as u64;
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i)?;
        left = left.checked_sub(file.size()).context(LIMIT)?;
        ensure!(file.size() <= 48 * MB as u64, "{LIMIT}");
    }
    Ok(zip)
}

// Only return document content, image references and raster data. Never extract paths to disk.
fn word(bytes: &[u8]) -> Result<Value> {
    let mut zip = archive(bytes)?;
    let mut media = serde_json::Map::new();
    let mut document = String::new();
    let mut rels = String::new();
    let mut remaining = 16 * MB;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        let path = file.name()?.into_owned();
        if path == "word/document.xml" || path == "word/_rels/document.xml.rels" {
            let target = if path == "word/document.xml" {
                &mut document
            } else {
                &mut rels
            };
            file.by_ref()
                .take(4 * MB as u64 + 1)
                .read_to_string(target)?;
            ensure!(target.len() <= 4 * MB, "{LIMIT}");
        } else if let Some(key) = path.strip_prefix("word/media/") {
            if remaining == 0 || key.contains('/') {
                continue;
            }
            let mut buf = Vec::new();
            file.take(remaining as u64 + 1).read_to_end(&mut buf)?;
            if buf.len() > remaining {
                remaining = 0;
                continue;
            }
            remaining -= buf.len();
            if let Some(kind) = message::image_type(&buf) {
                media.insert(
                    key.into(),
                    json!(format!(
                        "data:image/{kind};base64,{}",
                        STANDARD.encode(&buf)
                    )),
                );
            }
        }
    }
    ensure!(!document.is_empty(), "缺少正文");
    Ok(json!({"document":document,"rels":rels,"media":media}))
}

#[derive(Default, Serialize)]
struct Grid {
    rows: Vec<Vec<String>>,
    merges: Vec<[u32; 4]>,
    truncated: bool,
    #[serde(skip)]
    size: usize,
}

impl Grid {
    fn add(&mut self, (r, c): (u32, u32), data: &Data, format: &str) -> bool {
        if matches!(data, Data::Empty) {
            return true;
        }
        if r >= 20000 || c >= 256 {
            self.truncated = true;
            return r < 20000;
        }
        let text = match data {
            Data::DateTime(d) if d.is_datetime() => d
                .as_datetime()
                .map(|v| v.to_string().trim_end_matches(" 00:00:00").to_string())
                .unwrap_or_else(|| data.to_string()),
            Data::Float(v) if format.contains('%') => {
                let digits = format
                    .split_once('.')
                    .map(|(_, tail)| tail.chars().take_while(|c| *c == '0').count().min(8))
                    .unwrap_or(0);
                format!("{:.*}%", digits, v * 100.)
            }
            _ => data.to_string(),
        };
        let (r, c) = (r as usize, c as usize);
        if self.rows.len() <= r {
            self.rows.resize_with(r + 1, Vec::new);
        }
        let row = &mut self.rows[r];
        self.size += text.len() + 3 * (c + 1).saturating_sub(row.len());
        if self.size > 8 * MB {
            self.truncated = true;
            return false;
        }
        if row.len() <= c {
            row.resize(c + 1, String::new());
        }
        row[c] = text;
        true
    }
    fn merge(&mut self, dims: Vec<Dimensions>) {
        for d in dims.into_iter().take(5000) {
            let ((r, c), (y, x)) = (d.start, d.end);
            if r <= y && c <= x && y < 20000 && x < 256 && (y - r + 1) * (x - c + 1) <= 512 {
                self.merges.push([r, c, y, x]);
            }
        }
    }
}

fn workbook(bytes: &[u8], sheet: usize) -> Result<Value> {
    let mut grid = Grid::default();
    let names;
    if bytes.starts_with(b"PK") {
        archive(bytes)?;
        let mut book = Xlsx::new(Cursor::new(bytes))?;
        names = book.sheet_names();
        let name = names.get(sheet).context("工作表不存在")?;
        grid.merge(book.merge_cells_by_sheet_name(name)?);
        let mut reader = book.worksheet_cells_reader(name)?;
        while let Some((cell, id)) = reader.next_cell_with_style_id()? {
            let fmt = reader
                .styles()
                .get(id)
                .and_then(|s| s.number_format.as_ref())
                .map(|f| f.format_code.as_str())
                .unwrap_or("");
            if !grid.add(cell.get_position(), &cell.get_value().clone().into(), fmt) {
                break;
            }
        }
    } else {
        ensure!(
            bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) && bytes.len() <= 12 * MB,
            "不支持的 Excel 格式或文件过大"
        );
        let mut book = Xls::new(Cursor::new(bytes))?;
        names = book.sheet_names();
        let name = names.get(sheet).context("工作表不存在")?;
        grid.merge(book.merge_cells_by_sheet_name(name)?);
        let range = book.worksheet_range(name)?;
        let (top, left) = range.start().unwrap_or_default();
        for (r, c, value) in range.used_cells() {
            if !grid.add((top + r as u32, left + c as u32), value, "") {
                break;
            }
        }
    }
    Ok(json!({"names":names,"grid":grid}))
}
