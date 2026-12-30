use super::*;
use mail_parser::MimeHeaders;

#[derive(Serialize, Deserialize)]
pub struct Rule {
    name: String,
    enabled: bool,
    any: bool,
    conditions: Vec<Condition>,
    pub seen: bool,
    pub star: bool,
    pub mute: bool,
    pub target: String,
}

#[derive(Serialize, Deserialize)]
struct Condition {
    field: String,
    value: String,
    exclude: bool,
}

pub fn load(db: &Connection) -> Result<Vec<Rule>> {
    let (data, legacy): (String, bool) = db.query_row(
        "SELECT coalesce((SELECT value FROM setting WHERE key='local_rules'),
                         (SELECT value FROM setting WHERE key='rules'),'[]'),
                NOT EXISTS(SELECT 1 FROM setting WHERE key='local_rules')",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut rules: Vec<Rule> = serde_json::from_str(&data)?;
    // Never interpret an old IMAP mailbox name as a local ID.
    if legacy {
        for rule in &mut rules {
            if !rule.target.is_empty() {
                rule.enabled = false;
                rule.target.clear();
                rule.name.push_str("（请重新选择本地文件夹）");
            }
        }
    }
    Ok(rules)
}

pub fn save(db: &Connection, p: &Value) -> Result<()> {
    let rules: Vec<Rule> = serde_json::from_value(p["rules"].clone())?;
    validate(db, &rules)?;
    db.execute(
        "INSERT OR REPLACE INTO setting VALUES('local_rules',?)",
        [serde_json::to_string(&rules)?],
    )?;
    Ok(())
}

fn validate(db: &Connection, rules: &[Rule]) -> Result<()> {
    for r in rules {
        ensure!(
            !r.name.trim().is_empty() && !r.conditions.is_empty(),
            "请填写规则名称和条件"
        );
        ensure!(
            !r.enabled || r.seen || r.star || r.mute || !r.target.is_empty(),
            "请至少选择一个动作"
        );
        ensure!(
            r.target.is_empty() || local::exists(db, &r.target)?,
            "分类目标不可用，请选择本地文件夹"
        );
        for c in &r.conditions {
            ensure!(
                c.field == "files"
                    || (matches!(
                        c.field.as_str(),
                        "sender" | "subject" | "to" | "cc" | "filename" | "body"
                    ) && !c.value.trim().is_empty()),
                "请填写有效的匹配条件"
            );
        }
    }
    Ok(())
}

impl Rule {
    pub fn matches(&self, m: &mail_parser::Message) -> bool {
        let test = |c: &Condition| {
            let keyword = c.value.trim().to_lowercase();
            let contains = |s: &str| s.to_lowercase().contains(&keyword);
            let hit = match c.field.as_str() {
                "files" => m.attachment_count() > 0,
                "subject" => contains(m.subject().unwrap_or_default()),
                "body" => contains(&m.body_text(0).unwrap_or_default()),
                "filename" => m
                    .attachments()
                    .any(|a| contains(a.attachment_name().unwrap_or_default())),
                field => {
                    let list = match field {
                        "sender" => m.from(),
                        "cc" => m.cc(),
                        _ => m.to(),
                    };
                    list.into_iter().flat_map(|v| v.iter()).any(|a| {
                        contains(a.name().unwrap_or_default())
                            || contains(a.address().unwrap_or_default())
                    })
                }
            };
            hit != c.exclude
        };
        self.enabled
            && if self.any {
                self.conditions.iter().any(test)
            } else {
                self.conditions.iter().all(test)
            }
    }
}

#[derive(Default)]
pub struct Actions {
    pub seen: bool,
    pub star: bool,
    pub mute: bool,
    targets: std::collections::BTreeSet<String>,
}

pub fn matching_actions(rules: &[Rule], mail: &mail_parser::Message) -> Option<Actions> {
    let mut result = None;
    for rule in rules.iter().filter(|r| r.matches(mail)) {
        let actions = result.get_or_insert_with(Actions::default);
        actions.seen |= rule.seen;
        actions.star |= rule.star;
        actions.mute |= rule.mute;
        if !rule.target.is_empty() {
            actions.targets.insert(rule.target.clone());
        }
    }
    result
}

impl Actions {
    pub fn queue(&self, tx: &Connection, id: i64) -> Result<()> {
        for (key, enabled) in [("seen", self.seen), ("star", self.star)] {
            if enabled {
                tx.prepare_cached(
                    "INSERT OR REPLACE INTO pending_flag(mail_id,kind,value)
                     SELECT id,?,1 FROM mail WHERE id=? AND uid IS NOT NULL",
                )?
                .execute(params![key, id])?;
            }
        }
        for target in &self.targets {
            local::assign(tx, id, target)?;
        }
        Ok(())
    }
}

struct Change {
    id: i64,
    file: String,
    previous: Vec<i64>,
    actions: Actions,
}

pub struct Preview {
    token: String,
    rules: Vec<Rule>,
    changes: Vec<Change>,
}

// Header-only rules should not read or decode large MIME attachments.
fn read_message(path: &Path, headers_only: bool) -> Result<Vec<u8>> {
    use std::io::{BufRead, BufReader};
    if !headers_only {
        return Ok(fs::read(path)?);
    }
    let mut input = BufReader::new(fs::File::open(path)?);
    let mut data = Vec::new();
    loop {
        let start = data.len();
        if input.read_until(b'\n', &mut data)? == 0 || matches!(&data[start..], b"\r\n" | b"\n") {
            return Ok(data);
        }
    }
}

impl Store {
    pub fn preview_rules(&self, p: &Value) -> Result<Value> {
        let db = self.db()?;
        let mut rules: Vec<Rule> = serde_json::from_value(p["rules"].clone())?;
        rules.retain(|r| r.enabled);
        ensure!(!rules.is_empty(), "请先启用要执行的规则");
        validate(&db, &rules)?;
        let headers_only = rules.iter().all(|r| {
            r.conditions
                .iter()
                .all(|c| matches!(c.field.as_str(), "sender" | "to" | "cc" | "subject"))
        });
        let rows = {
            let mut stmt =
                db.prepare("SELECT id,file,seen,star,local_ids FROM mail_location WHERE slot=-4")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                    local::folder_ids(r, 4)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let scanned = rows.len();
        let parser = mail_parser::MessageParser::default();
        let mut changes = Vec::new();
        let (mut failed, mut matched, mut moves, mut seen, mut stars) = (0, 0, 0, 0, 0);
        let mut links = 0usize;
        for (id, file, was_seen, was_star, previous) in rows {
            let message = uuid::Uuid::parse_str(&file).ok().and_then(|name| {
                let path = self.root.join("eml").join(format!("{name}.eml"));
                read_message(&path, headers_only).ok()
            });
            let Some(mail) = message.as_ref().and_then(|raw| {
                if headers_only {
                    parser.parse_headers(raw)
                } else {
                    parser.parse(raw)
                }
            }) else {
                failed += 1;
                continue;
            };
            let Some(mut actions) = matching_actions(&rules, &mail) else {
                continue;
            };
            matched += 1;
            for folder in &previous {
                actions.targets.remove(&folder.to_string());
            }
            actions.seen &= !was_seen;
            actions.star &= !was_star;
            if actions.targets.is_empty() && !actions.seen && !actions.star {
                continue;
            }
            moves += i64::from(!actions.targets.is_empty());
            links += actions.targets.len();
            seen += i64::from(actions.seen);
            stars += i64::from(actions.star);
            changes.push(Change {
                id,
                file,
                previous,
                actions,
            });
        }
        let token = uuid::Uuid::new_v4().to_string();
        let result = json!({"token":token,"scanned":scanned,"matched":matched,"changed":changes.len(),
            "failed":failed,"moves":moves,"links":links,"seen":seen,"stars":stars});
        *self.job.rule_preview.lock().unwrap() = Some(Preview {
            token,
            rules,
            changes,
        });
        Ok(result)
    }

    pub fn finish_rules(&self, p: &Value) -> Result<Value> {
        let preview = {
            let mut pending = self.job.rule_preview.lock().unwrap();
            ensure!(
                pending
                    .as_ref()
                    .is_some_and(|v| Some(v.token.as_str()) == p["token"].as_str()),
                "预览已失效，请重新执行"
            );
            pending.take().unwrap()
        };
        if p["apply"] != true {
            return Ok(Value::Null);
        }
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        validate(&tx, &preview.rules)?;
        let mut applied = 0;
        let mut flags = false;
        // Limit writes to the preview snapshot. Exclude new arrivals and messages classified since then.
        for change in &preview.changes {
            let action = &change.actions;
            let updated = tx
                .prepare_cached(
                    "UPDATE mail SET seen=seen OR ?1, star=star OR ?2
                 WHERE id=?3 AND file=?4 AND EXISTS(
                    SELECT 1 FROM mail_location WHERE id=?3 AND slot=-4 AND local_ids=?6
                 ) AND (?5 OR (?1 AND seen=0) OR (?2 AND star=0))",
                )?
                .execute(params![
                    action.seen,
                    action.star,
                    change.id,
                    change.file,
                    !action.targets.is_empty(),
                    serde_json::to_string(&change.previous)?
                ])?;
            if updated == 0 {
                continue;
            }
            action.queue(&tx, change.id)?;
            applied += 1;
            flags |= action.seen || action.star;
        }
        tx.commit()?;
        if flags {
            self.job.request(background::FLAGS);
        }
        self.notify_changed();
        self.update_tray();
        Ok(json!({"applied":applied,"skipped":preview.changes.len()-applied}))
    }
}
