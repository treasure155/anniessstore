//! Activity log: who changed what, and when.
//!
//! New edits (items and prices, customers, staff, settings, categories,
//! payment methods, expenses, suppliers, later payments, pickup status,
//! licence) are written to `activity_log`. The page also reads the records
//! the app already keeps elsewhere (stock movements, voids, returns, held
//! receipts, Excel imports and sign-in/recovery events), so everything is in
//! one list, including history from before this version.

use crate::auth::{self, Role, Session};
use crate::AppState;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

/// One field that changed: shown as "Selling price: ₦500 → ₦550".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Change { pub field: String, pub from: String, pub to: String }

pub fn change(field: &str, from: impl ToString, to: impl ToString) -> Option<Change> {
    let (f, t) = (from.to_string(), to.to_string());
    if f == t { None } else { Some(Change { field: field.into(), from: f, to: t }) }
}

/// Writes one entry. Never fails the caller's work: a log problem must not stop a sale or an edit.
#[allow(clippy::too_many_arguments)]
pub fn log(conn: &Connection, who: Option<&Session>, area: &str, action: &str, entity_id: Option<i64>, entity_name: &str, summary: &str, changes: &[Change]) {
    let (name, role) = who.map(|s| (if s.full_name.trim().is_empty() { s.username.clone() } else { s.full_name.clone() }, s.role.as_str().to_string())).unwrap_or_default();
    let changes = if changes.is_empty() { String::new() } else { serde_json::to_string(changes).unwrap_or_default() };
    let _ = conn.execute(
        "INSERT INTO activity_log(area,action,entity_id,entity_name,summary,changes,user_name,user_role) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![area, action, entity_id, entity_name, summary, changes, name, role],
    );
}

pub fn symbol(conn: &Connection) -> String {
    crate::db::setting(conn, "currency_symbol").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "₦".into())
}
pub fn money(conn: &Connection, kobo: i64) -> String { crate::db::format_money(&symbol(conn), kobo) }

/// Reads one row as (label, value) pairs for before/after comparison. Column
/// aliases are the labels; an alias starting with "₦" is a kobo amount and is
/// shown as money, one starting with "?" is a 0/1 flag shown as Yes/No.
pub fn snapshot(conn: &Connection, sql: &str, id: i64) -> Vec<(String, String)> {
    use rusqlite::types::Value;
    let sym = symbol(conn);
    let Ok(mut stmt) = conn.prepare(sql) else { return vec![] };
    let names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    stmt.query_row([id], |r| {
        let mut out = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let v: Value = r.get(i)?;
            let text = match &v {
                Value::Null => String::new(),
                Value::Integer(x) => x.to_string(),
                Value::Real(x) => { let s = format!("{x}"); s.strip_suffix(".0").map(str::to_string).unwrap_or(s) }
                Value::Text(t) => t.clone(),
                Value::Blob(_) => String::from("(file)"),
            };
            let (label, shown) = if let Some(l) = n.strip_prefix('₦') {
                (l.to_string(), match v { Value::Integer(k) => crate::db::format_money(&sym, k), Value::Real(k) => crate::db::format_money(&sym, k.round() as i64), _ => text })
            } else if let Some(l) = n.strip_prefix('?') {
                (l.to_string(), if text == "1" { "Yes".into() } else { "No".into() })
            } else { (n.clone(), text) };
            out.push((label, shown));
        }
        Ok(out)
    }).unwrap_or_default()
}

/// Field-by-field differences between two snapshots of the same row.
pub fn diff(before: &[(String, String)], after: &[(String, String)]) -> Vec<Change> {
    after.iter().filter_map(|(k, to)| {
        let from = before.iter().find(|(b, _)| b == k).map(|(_, v)| v.clone()).unwrap_or_default();
        change(k, from, to.clone())
    }).collect()
}

/// The value of one labelled field in a snapshot ("Name", usually).
pub fn field(snap: &[(String, String)], label: &str) -> String {
    snap.iter().find(|(k, _)| k == label).map(|(_, v)| v.clone()).unwrap_or_default()
}

/// Logs a create, edit or delete of one row, comparing snapshots taken before and after.
#[allow(clippy::too_many_arguments)]
pub fn log_edit(conn: &Connection, who: &Session, area: &str, id: i64, name: &str, before: &[(String, String)], after: &[(String, String)]) {
    if before.is_empty() && !after.is_empty() {
        log(conn, Some(who), area, "added", Some(id), name, "", &[]);
    } else if after.is_empty() && !before.is_empty() {
        log(conn, Some(who), area, "deleted", Some(id), name, "", &[]);
    } else {
        let changes = diff(before, after);
        if !changes.is_empty() {
            let summary = changes.iter().map(|c| c.field.clone()).collect::<Vec<_>>().join(", ");
            log(conn, Some(who), area, "edited", Some(id), name, &format!("Changed {summary}"), &changes);
        }
    }
}

#[derive(Serialize)]
pub struct ActivityRow {
    pub key: String,
    pub created_at: String,
    pub area: String,
    pub action: String,
    pub entity_name: String,
    pub summary: String,
    pub changes: Vec<Change>,
    pub user_name: String,
    pub reference: String,
}

#[derive(Deserialize, Default)]
pub struct ActivityFilter {
    #[serde(default)] pub from: String,
    #[serde(default)] pub to: String,
    #[serde(default)] pub area: String,
    #[serde(default)] pub user: String,
    #[serde(default)] pub q: String,
    #[serde(default)] pub limit: i64,
    #[serde(default)] pub offset: i64,
}

#[derive(Serialize)]
pub struct ActivityPage { pub rows: Vec<ActivityRow>, pub total: i64, pub areas: Vec<(String, i64)>, pub users: Vec<String> }

/// All sources as one SQL query with the same columns.
const UNION: &str = "
SELECT 'a'||id AS key, created_at, area, action, entity_name, summary, changes, user_name, '' AS reference FROM activity_log
UNION ALL
SELECT 'm'||m.id, m.created_at, 'stock',
  CASE m.movement_type WHEN 'stock_in' THEN 'received' WHEN 'stock_out' THEN 'removed' WHEN 'adjustment' THEN 'corrected' WHEN 'opening' THEN 'opening stock'
    WHEN 'purchase' THEN 'received' WHEN 'flock_issue' THEN 'issued' ELSE m.movement_type END,
  COALESCE(p.name,'(deleted item)'),
  (CASE WHEN m.quantity_delta>0 THEN '+' ELSE '' END) || REPLACE(printf('%g', m.quantity_delta),'.0','') || ' ' || COALESCE(NULLIF(p.unit,''),'') ||
    CASE WHEN m.reason<>'' THEN ' · ' || m.reason ELSE '' END || CASE WHEN m.note<>'' THEN ' · ' || m.note ELSE '' END,
  '', m.user_name, m.reference
FROM stock_movements m LEFT JOIN products p ON p.id=m.product_id WHERE m.movement_type NOT IN ('sale','recipe','void_reversal','return')
UNION ALL
SELECT 'v'||id, COALESCE(voided_at,created_at), 'receipt', 'voided', receipt_no, 'Reason: ' || CASE WHEN void_reason='' THEN '(none given)' ELSE void_reason END, '', voided_by, receipt_no
FROM receipts WHERE payment_status='void'
UNION ALL
SELECT 'r'||t.id, t.created_at, 'return', 'returned', t.return_no, 'Receipt ' || r.receipt_no || ' · value ' || t.value_kobo || CASE WHEN t.reason<>'' THEN ' · ' || t.reason ELSE '' END, '', t.user_name, r.receipt_no
FROM returns t JOIN receipts r ON r.id=t.receipt_id
UNION ALL
SELECT 'h'||id, created_at, 'held receipt', REPLACE(action,'_',' '), receipt_label,
  product_name || CASE WHEN action IN ('increase','decrease','authorized_decrease') THEN ': ' || REPLACE(printf('%g',previous_qty),'.0','') || ' → ' || REPLACE(printf('%g',new_qty),'.0','') ELSE '' END ||
    CASE WHEN note<>'' THEN ' · ' || note ELSE '' END || CASE WHEN authorized_by<>'' THEN ' · approved by ' || authorized_by ELSE '' END,
  '', username, ''
FROM held_sale_audit
UNION ALL
SELECT 'i'||id, created_at, 'import', 'imported', file_name, created_count || ' new, ' || updated_count || ' updated, ' || skipped_count || ' skipped', '', user_name, '' FROM import_log
UNION ALL
SELECT 's'||id, created_at, 'security', REPLACE(event,'_',' '), username, detail, '', username, '' FROM security_events
";

/// Return values are stored as kobo in the SQL above; turn "value 12345" into money.
fn tidy_summary(sym: &str, area: &str, s: String) -> String {
    if area != "return" { return s; }
    match s.split_once(" · value ") {
        Some((head, rest)) => {
            let (num, tail) = rest.split_once(" · ").map(|(a, b)| (a, format!(" · {b}"))).unwrap_or((rest, String::new()));
            match num.trim().parse::<i64>() { Ok(k) => format!("{head} · value {}{tail}", crate::db::format_money(sym, k)), Err(_) => format!("{head} · value {rest}") }
        }
        None => s,
    }
}

#[tauri::command]
pub fn list_activity(state: tauri::State<'_, AppState>, session_token: String, filter: ActivityFilter) -> Result<ActivityPage, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    let conn = state.db()?;
    let limit = if filter.limit <= 0 { 100 } else { filter.limit.min(500) };
    let offset = filter.offset.max(0);
    let valid = |d: &str| d.is_empty() || chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok();
    if !valid(&filter.from) || !valid(&filter.to) { return Err("Choose valid dates".into()); }
    let from = if filter.from.is_empty() { "0000-01-01".to_string() } else { filter.from.clone() };
    let to = if filter.to.is_empty() { "9999-12-31".to_string() } else { filter.to.clone() };
    let q = format!("%{}%", filter.q.trim().to_lowercase());
    let sym = symbol(&conn);
    let where_sql = "date(created_at,'localtime') BETWEEN ?1 AND ?2 AND (?3='' OR area=?3) AND (?4='' OR user_name=?4)
        AND (?5='%%' OR lower(entity_name||' '||summary||' '||changes||' '||action||' '||reference) LIKE ?5)";
    let total: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM ({UNION}) WHERE {where_sql}"), params![from, to, filter.area, filter.user, q], |r| r.get(0)).map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare(&format!("SELECT key,created_at,area,action,entity_name,summary,changes,user_name,reference FROM ({UNION}) WHERE {where_sql} ORDER BY created_at DESC, key DESC LIMIT ?6 OFFSET ?7")).map_err(|e| e.to_string())?;
    let rows = stmt.query_map(params![from, to, filter.area, filter.user, q, limit, offset], |r| {
        let area: String = r.get(2)?;
        let changes: String = r.get(6)?;
        Ok(ActivityRow {
            key: r.get(0)?, created_at: r.get(1)?, summary: tidy_summary(&sym, &area, r.get(5)?), area, action: r.get(3)?, entity_name: r.get(4)?,
            changes: if changes.is_empty() { vec![] } else { serde_json::from_str(&changes).unwrap_or_default() },
            user_name: r.get(7)?, reference: r.get(8)?,
        })
    }).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare(&format!("SELECT area, COUNT(*) FROM ({UNION}) GROUP BY area ORDER BY 2 DESC")).map_err(|e| e.to_string())?;
    let areas = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare(&format!("SELECT DISTINCT user_name FROM ({UNION}) WHERE user_name<>'' ORDER BY user_name COLLATE NOCASE")).map_err(|e| e.to_string())?;
    let users = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    Ok(ActivityPage { rows, total, areas, users })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_skips_equal_values() {
        assert!(change("Price", 5, 5).is_none());
        assert_eq!(change("Price", "₦500", "₦550").unwrap().to, "₦550");
    }

    #[test]
    fn union_query_runs_on_a_fresh_database() {
        let conn = crate::db::test_conn();
        log(&conn, None, "item", "edited", Some(1), "Peak Milk", "Price changed", &[change("Selling price", "₦500", "₦550").unwrap()]);
        let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM ({UNION})"), [], |r| r.get(0)).unwrap();
        assert!(n >= 1);
        let s: String = conn.query_row(&format!("SELECT changes FROM ({UNION}) WHERE area='item'"), [], |r| r.get(0)).unwrap();
        assert!(s.contains("Selling price"));
    }

    #[test]
    fn item_price_edit_is_recorded_with_before_and_after() {
        use crate::inventory::ITEM_SNAPSHOT;
        let conn = crate::db::test_conn();
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock) VALUES('P1','Peak Milk','product','piece',50000,40000,1)", []).unwrap();
        let id = conn.last_insert_rowid();
        let before = snapshot(&conn, ITEM_SNAPSHOT, id);
        assert_eq!(field(&before, "Name"), "Peak Milk");
        conn.execute("UPDATE products SET selling_price_kobo=55000, reorder_level=10 WHERE id=?1", [id]).unwrap();
        let after = snapshot(&conn, ITEM_SNAPSHOT, id);
        let d = diff(&before, &after);
        let names: Vec<_> = d.iter().map(|c| c.field.as_str()).collect();
        assert_eq!(names, vec!["Selling price", "Reorder level"]);
        assert!(d[0].from.contains("500.00") && d[0].to.contains("550.00"), "{:?}", d[0]);
        let who = Session { user_id: 1, username: "o".into(), full_name: "Owner".into(), role: Role::Owner, last_seen: std::time::Instant::now() };
        log_edit(&conn, &who, "item", id, "Peak Milk", &before, &after);
        let (summary, user): (String, String) = conn.query_row("SELECT summary,user_name FROM activity_log WHERE area='item'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(summary, "Changed Selling price, Reorder level");
        assert_eq!(user, "Owner");
    }

    #[test]
    fn return_value_is_shown_as_money() {
        let out = tidy_summary("₦", "return", "Receipt R-1 · value 150000 · spoilt".into());
        assert!(out.contains("1,500.00"), "{out}");
        assert!(out.ends_with(" · spoilt"));
    }
}
