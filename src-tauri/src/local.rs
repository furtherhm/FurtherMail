use super::*;

pub fn folder_ids(row: &rusqlite::Row, index: usize) -> rusqlite::Result<Vec<i64>> {
    let data: String = row.get(index)?;
    serde_json::from_str(&data).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub fn folder_order(db: &Connection) -> Vec<i64> {
    db.query_row(
        "SELECT coalesce((SELECT value FROM setting WHERE key='local_folder_order'),'[]')",
        [],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|raw| serde_json::from_str::<Vec<i64>>(&raw).ok())
    .unwrap_or_default()
}

pub fn folders(db: &Connection) -> Result<Value> {
    let mut stmt = db.prepare(
        "WITH boxes(id,name,sort) AS (
            VALUES(-4,'收件箱',1),(-1,'已发送',2),(-2,'草稿箱',3),(-3,'已删除',4),(-5,'垃圾邮件',5)
            UNION ALL SELECT id,name,6 FROM local_folder
        ), counts AS (
            SELECT slot,count(*) AS n,sum(1-seen) AS unread FROM mail_location m
            WHERE NOT (m.slot=-4
                AND coalesce((SELECT value FROM setting WHERE key='hide_classified_inbox'),'0')='1'
                AND EXISTS(SELECT 1 FROM local_membership l WHERE l.mail_id=m.id))
            GROUP BY slot
            UNION ALL
            SELECT a.folder_id,count(*),sum(1-m.seen) FROM local_membership a
            JOIN mail_location m ON m.id=a.mail_id GROUP BY a.folder_id
        )
        SELECT b.id,b.name,coalesce(c.n,0),coalesce(c.unread,0)
        FROM boxes b LEFT JOIN counts c ON b.id=c.slot ORDER BY b.sort,b.id",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id":r.get::<_,i64>(0)?, "name":r.get::<_,String>(1)?,
                "total":r.get::<_,i64>(2)?, "unread":r.get::<_,i64>(3)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let order = folder_order(db);
    let mut system = Vec::new();
    let mut local = Vec::new();
    for row in rows {
        if row["id"].as_i64().unwrap_or_default() < 0 {
            system.push(row);
        } else {
            local.push(row);
        }
    }
    local.sort_by_key(|row| {
        let id = row["id"].as_i64().unwrap_or_default();
        let position = order
            .iter()
            .position(|&known| known == id)
            .unwrap_or(usize::MAX);
        (position, id)
    });
    system.extend(local);
    Ok(json!(system))
}

pub fn change(db: &Connection, op: &str, p: &Value) -> Result<Value> {
    let tx = write_transaction(db)?;
    if op == "folder_reorder" {
        let ids: Vec<i64> = serde_json::from_value(p["ids"].clone()).context("排序列表无效")?;
        let existing: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id FROM local_folder ORDER BY id")?;
            let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut order: Vec<i64> = Vec::with_capacity(existing.len());
        for id in ids {
            if existing.contains(&id) && !order.contains(&id) {
                order.push(id);
            }
        }
        for id in existing {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO setting(key,value) VALUES('local_folder_order',?)",
            [serde_json::to_string(&order)?],
        )?;
        tx.commit()?;
        return Ok(Value::Null);
    }
    let id = p["id"].as_i64().unwrap_or_default();
    let result = if op == "folder_delete" {
        let target = id.to_string();
        ensure!(
            !rules::load(&tx)?.iter().any(|r| r.target == target),
            "有收信规则使用此文件夹，请先修改或删除对应规则"
        );
        ensure!(
            tx.execute("DELETE FROM local_folder WHERE id=?", [id])? == 1,
            "文件夹不存在"
        );
        let order: Vec<i64> = folder_order(&tx).into_iter().filter(|&x| x != id).collect();
        tx.execute(
            "INSERT OR REPLACE INTO setting(key,value) VALUES('local_folder_order',?)",
            [serde_json::to_string(&order)?],
        )?;
        id
    } else {
        let name = p["name"].as_str().unwrap_or_default().trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 60 && !name.chars().any(char::is_control),
            "文件夹名称应为 1 至 60 个可显示字符"
        );
        ensure!(
            !matches!(
                name,
                "收件箱" | "已发送" | "草稿箱" | "已删除" | "垃圾邮件" | "全部邮件" | "星标邮件"
            ),
            "请使用其他文件夹名称"
        );
        ensure!(
            !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM local_folder WHERE name=? AND id<>?)",
                params![name, id],
                |r| r.get::<_, bool>(0)
            )?,
            "已有同名文件夹"
        );
        if op == "folder_create" {
            tx.execute("INSERT INTO local_folder(name) VALUES(?)", [name])?;
            tx.last_insert_rowid()
        } else {
            ensure!(
                tx.execute(
                    "UPDATE local_folder SET name=? WHERE id=?",
                    params![name, id]
                )? == 1,
                "文件夹不存在"
            );
            id
        }
    };
    tx.commit()?;
    Ok(json!(result))
}

pub fn exists(db: &Connection, target: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_folder WHERE CAST(id AS TEXT)=?)",
        [target],
        |r| r.get(0),
    )?)
}

pub fn assign(db: &Connection, id: i64, target: &str) -> Result<usize> {
    Ok(db
        .prepare_cached(
            "INSERT OR IGNORE INTO local_membership(mail_id,folder_id)
        SELECT m.id,l.id FROM mail_location m CROSS JOIN local_folder l
        WHERE m.id=? AND l.id=? AND coalesce(m.slot,0) NOT IN (-2,-3)",
        )?
        .execute(params![id, target])?)
}

pub fn move_mails(db: &Connection, p: &Value) -> Result<Value> {
    let ids: Vec<i64> = serde_json::from_value(p["ids"].clone())?;
    ensure!(!ids.is_empty(), "请选择邮件");
    let target = p["target"].as_str().context("请选择本地文件夹")?;
    let tx = write_transaction(db)?;
    let remove = p["remove"] == true;
    ensure!(exists(&tx, target)?, "本地文件夹不存在");
    let mut n = 0;
    for id in &ids {
        n += if remove {
            tx.execute(
                "DELETE FROM local_membership WHERE mail_id=? AND folder_id=?",
                params![id, target],
            )?
        } else {
            assign(&tx, *id, target)?
        };
    }
    tx.commit()?;
    let action = if remove {
        "已取消本地分类"
    } else {
        "已添加本地分类"
    };
    let skipped = ids.len() - n;
    Ok(json!(if skipped == 0 {
        format!("{action} {n} 封")
    } else {
        format!("{action} {n} 封，{skipped} 封未更改")
    }))
}
