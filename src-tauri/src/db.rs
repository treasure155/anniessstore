//! Database bootstrap, versioned migrations and small shared helpers.

use rusqlite::{params, Connection, OptionalExtension};
use std::{collections::HashMap, fs, path::PathBuf};
use tauri::Manager;

/// The database keeps its original file name and app identifier so that
/// installations of the earlier Eatery Manager upgrade in place.
pub const DB_FILE: &str = "eatery-manager.sqlite3";
#[cfg_attr(not(test), allow(dead_code))]
pub const SCHEMA_VERSION: i64 = 9;

pub fn db_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create app data directory: {e}"))?;
    Ok(dir.join(DB_FILE))
}

pub fn open(path: &PathBuf) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| format!("Could not open database: {e}"))?;
    configure(&conn)?;
    pre_upgrade_copy(&conn, path)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Before an existing database is upgraded, a full copy is written next to it
/// (pre-upgrade-schema4-20261128-1015.sqlite3). If an upgrade ever failed, that
/// copy can be restored from Settings → Backup. The newest three are kept.
fn pre_upgrade_copy(conn: &Connection, path: &std::path::Path) -> Result<(), String> {
    let version = user_version(conn)?;
    let has_data: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='settings')", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if version == 0 || version >= SCHEMA_VERSION || !has_data { return Ok(()); }
    let dir = path.parent().ok_or("Database folder not found")?;
    let target = dir.join(format!("pre-upgrade-schema{version}-{}.sqlite3", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    conn.execute("VACUUM INTO ?1", [target.to_string_lossy().to_string()])
        .map_err(|e| format!("Could not make a safety copy before upgrading, so nothing was changed: {e}"))?;
    let mut copies: Vec<PathBuf> = fs::read_dir(dir).map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("pre-upgrade-schema") && n.ends_with(".sqlite3")))
        .collect();
    copies.sort();
    while copies.len() > 3 { let _ = fs::remove_file(copies.remove(0)); }
    Ok(())
}

pub fn configure(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;",
    )
    .map_err(|e| format!("Database configuration failed: {e}"))
}

/// Applies migrations in order. 001 is idempotent (CREATE IF NOT EXISTS) and
/// runs only on a fresh database; later migrations are gated on `PRAGMA user_version`.
pub fn migrate(conn: &Connection) -> Result<(), String> {
    let version = user_version(conn)?;
    if version < 2 {
        conn.execute_batch(include_str!("../migrations/001_initial.sql"))
            .map_err(|e| format!("Database initialization failed: {e}"))?;
        run_migration(conn, include_str!("../migrations/002_universal.sql"), 2, true)?;
    }
    if user_version(conn)? < 3 {
        run_migration(conn, include_str!("../migrations/003_recovery.sql"), 3, false)?;
    }
    if user_version(conn)? < 4 {
        run_migration(conn, include_str!("../migrations/004_v2.sql"), 4, true)?;
    }
    // 005 is the same file that shipped in 3.5.0, so databases upgraded by
    // 3.5.0 and by this version end up identical.
    if user_version(conn)? < 5 {
        run_migration(conn, include_str!("../migrations/005_held_sale_protection.sql"), 5, false)?;
    }
    if user_version(conn)? < 6 {
        run_migration(conn, include_str!("../migrations/006_units_catalogue.sql"), 6, false)?;
    }
    if user_version(conn)? < 7 {
        run_migration(conn, include_str!("../migrations/007_activity_log.sql"), 7, false)?;
    }
    if user_version(conn)? < 8 {
        run_migration(conn, include_str!("../migrations/008_online_store.sql"), 8, false)?;
    }
    if user_version(conn)? < 9 {
        run_migration(conn, include_str!("../migrations/009_clothing_line.sql"), 9, false)?;
    }
    // Data steps that need code rather than SQL. Each is safe to repeat.
    crate::held::upgrade_baselines(conn)?;
    crate::catalogue::seed(conn)?;
    Ok(())
}

fn user_version(conn: &Connection) -> Result<i64, String> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())
}

/// Runs one migration in a transaction. Table rebuilds need foreign keys off;
/// that PRAGMA is a no-op inside a transaction, so it is toggled around it.
fn run_migration(conn: &Connection, sql: &str, version: i64, rebuilds_tables: bool) -> Result<(), String> {
    if rebuilds_tables { conn.execute_batch("PRAGMA foreign_keys = OFF;").map_err(|e| e.to_string())?; }
    let result = (|| -> Result<(), String> {
        conn.execute_batch("BEGIN IMMEDIATE;").map_err(|e| e.to_string())?;
        if let Err(e) = conn.execute_batch(sql) {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(format!("Upgrade to schema {version} failed: {e}"));
        }
        let violations: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if violations > 0 {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(format!("Upgrade aborted: {violations} foreign key problems found"));
        }
        conn.execute_batch(&format!("PRAGMA user_version = {version}; COMMIT;")).map_err(|e| e.to_string())
    })();
    if rebuilds_tables { conn.execute_batch("PRAGMA foreign_keys = ON;").map_err(|e| e.to_string())?; }
    result
}

pub fn setting(conn: &Connection, key: &str) -> Result<String, String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get::<_, String>(0))
        .optional()
        .map_err(|e| e.to_string())
        .map(|v| v.unwrap_or_default())
}

pub fn setting_bool(conn: &Connection, key: &str) -> Result<bool, String> {
    Ok(setting(conn, key)? == "1")
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn all_settings(conn: &Connection) -> Result<HashMap<String, String>, String> {
    let mut stmt = conn.prepare("SELECT key,value FROM settings").map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<HashMap<_, _>, _>>().map_err(|e| e.to_string())
}

/// Formats kobo as a currency string, e.g. `₦ 12,500.00`.
pub fn format_money(symbol: &str, kobo: i64) -> String {
    let negative = kobo < 0;
    let abs = kobo.unsigned_abs();
    let whole = (abs / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let sym = if symbol.trim().is_empty() { "₦" } else { symbol.trim() };
    format!("{}{} {}.{:02}", if negative { "-" } else { "" }, sym, grouped, abs % 100)
}

pub fn format_qty(q: f64) -> String {
    if (q - q.round()).abs() < 1e-9 {
        format!("{}", q.round() as i64)
    } else {
        let s = format!("{:.3}", q);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn now_local() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

#[cfg(test)]
pub fn test_conn() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    migrate(&conn).unwrap();
    conn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_formatting() {
        assert_eq!(format_money("₦", 1250000), "₦ 12,500.00");
        assert_eq!(format_money("", 5), "₦ 0.05");
        assert_eq!(format_money("$", 123456789), "$ 1,234,567.89");
    }

    #[test]
    fn fresh_database_reaches_latest_schema() {
        let conn = test_conn();
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        assert_eq!(setting(&conn, "theme_primary").unwrap(), "#C8961E");
        // Running migrate again is a no-op.
        migrate(&conn).unwrap();
    }

    /// A 3.4.0 database (schema 4) with a carton item, sales and a held sale.
    fn schema4() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("../migrations/001_initial.sql")).unwrap();
        run_migration(&conn, include_str!("../migrations/002_universal.sql"), 2, true).unwrap();
        run_migration(&conn, include_str!("../migrations/003_recovery.sql"), 3, false).unwrap();
        run_migration(&conn, include_str!("../migrations/004_v2.sql"), 4, true).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;
            INSERT INTO users(username,password_hash,role) VALUES('boss','x','owner');
            INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty,pack_unit,pack_size,pack_price_kobo) VALUES('N','Noodles','product','piece',30000,24000,1,400,'carton',40,1150000);
            INSERT INTO receipts(receipt_no,subtotal_kobo,total_kobo,amount_paid_kobo,payment_status) VALUES('R-1',1150000,1150000,1150000,'paid');
            INSERT INTO receipt_items(receipt_id,product_id,product_name,product_kind,unit,quantity,unit_price_kobo,line_total_kobo,base_quantity,sold_as) VALUES(1,1,'Noodles','product','carton',1,1150000,1150000,40,'pack');
            INSERT INTO held_sales(label,item_count,total_kobo,cart_json,user_name) VALUES('Table 2',2,0,'{\"lines\":[{\"product_id\":1,\"qty\":2,\"sellAs\":\"pack\",\"override\":null}],\"discount\":0}','c');").unwrap();
        conn
    }

    #[test]
    fn upgrade_from_3_4_keeps_data_and_adds_units() {
        let conn = schema4();
        migrate(&conn).unwrap();
        assert_eq!(user_version(&conn).unwrap(), SCHEMA_VERSION);
        let (name, factor, price, purchase): (String, f64, i64, i64) = conn.query_row("SELECT name,factor,price_kobo,is_purchase FROM product_units WHERE product_id=1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!((name.as_str(), factor, price, purchase), ("carton", 40.0, 1150000, 1));
        let f: f64 = conn.query_row("SELECT unit_factor FROM receipt_items WHERE id=1", [], |r| r.get(0)).unwrap();
        assert_eq!(f, 40.0);
        let stock: f64 = conn.query_row("SELECT stock_qty FROM products WHERE id=1", [], |r| r.get(0)).unwrap();
        assert_eq!(stock, 400.0);
        let base: String = conn.query_row("SELECT baseline_json FROM held_sales", [], |r| r.get(0)).unwrap();
        assert_eq!(base, r#"{"min":[[1,80.0]],"v":2}"#);
        let users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap();
        assert_eq!(users, 1);
        let fk: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 0);
    }

    #[test]
    fn upgrade_from_3_5_keeps_the_held_password() {
        let conn = schema4();
        run_migration(&conn, include_str!("../migrations/005_held_sale_protection.sql"), 5, false).unwrap();
        // 3.5.0 stored the cart as first held, and the password hash under this key.
        conn.execute_batch("UPDATE held_sales SET baseline_json=cart_json;
            INSERT INTO settings(key,value) VALUES('held_sale_edit_password_hash','$argon2id$v=19$m=19456,t=2,p=1$x$y');
            INSERT INTO held_sale_audit(held_sale_id,receipt_label,product_id,product_name,previous_qty,new_qty,action) VALUES(1,'Table 2',1,'Noodles',2,3,'increase');").unwrap();
        migrate(&conn).unwrap();
        assert_eq!(user_version(&conn).unwrap(), SCHEMA_VERSION);
        assert!(setting(&conn, "held_sale_edit_password_hash").unwrap().starts_with("$argon2"));
        let base: String = conn.query_row("SELECT baseline_json FROM held_sales", [], |r| r.get(0)).unwrap();
        assert_eq!(base, r#"{"min":[[1,80.0]],"v":2}"#);
        let audit: i64 = conn.query_row("SELECT COUNT(*) FROM held_sale_audit", [], |r| r.get(0)).unwrap();
        assert_eq!(audit, 1);
    }

    #[test]
    fn a_copy_is_made_before_upgrading() {
        let dir = std::env::temp_dir().join(format!("estock-upgrade-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(DB_FILE);
        { let c = schema4(); c.execute("VACUUM INTO ?1", [path.to_string_lossy().to_string()]).unwrap(); }
        let conn = open(&path).unwrap();
        assert_eq!(user_version(&conn).unwrap(), SCHEMA_VERSION);
        let copies: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("pre-upgrade-schema4-")).collect();
        assert_eq!(copies.len(), 1);
        let old = Connection::open(copies[0].path()).unwrap();
        assert_eq!(user_version(&old).unwrap(), 4);
        drop(conn);
        // Opening the upgraded database again makes no new copy.
        let _again = open(&path).unwrap();
        let n = fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("pre-upgrade-")).count();
        assert_eq!(n, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_eatery_database_preserving_data() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("../migrations/001_initial.sql")).unwrap();
        conn.execute_batch(
            "INSERT INTO users(username,password_hash) VALUES('admin','x');
             UPDATE settings SET value='Mama Put' WHERE key='eatery_name';
             INSERT INTO products(sku,name,kind,unit,selling_price_kobo,stock_qty) VALUES('JR1','Jollof rice','finished','plate',150000,10);
             INSERT INTO products(sku,name,kind,unit,stock_qty) VALUES('RICE','Rice','ingredient','kg',50);
             INSERT INTO receipts(receipt_no,subtotal_kobo,total_kobo) VALUES('EAT-1',300000,300000);
             INSERT INTO receipt_items(receipt_id,product_id,product_name,product_kind,unit,quantity,unit_price_kobo,line_total_kobo) VALUES(1,1,'Jollof rice','finished','plate',2,150000,300000);
             INSERT INTO receipt_payments(receipt_id,method,amount_kobo) VALUES(1,'transfer',300000);
             INSERT INTO stock_movements(product_id,movement_type,quantity_delta) VALUES(1,'sale',-2);",
        )
        .unwrap();
        migrate(&conn).unwrap();
        let role: String = conn.query_row("SELECT role FROM users", [], |r| r.get(0)).unwrap();
        assert_eq!(role, "owner");
        let kinds: Vec<String> = conn
            .prepare("SELECT kind FROM products ORDER BY id").unwrap()
            .query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(kinds, vec!["product", "material"]);
        assert_eq!(setting(&conn, "business_name").unwrap(), "Mama Put");
        assert_eq!(setting(&conn, "business_type").unwrap(), "eatery");
        let method: String = conn.query_row("SELECT method FROM receipt_payments", [], |r| r.get(0)).unwrap();
        assert_eq!(method, "Bank transfer");
        let paid: i64 = conn.query_row("SELECT amount_paid_kobo FROM receipts", [], |r| r.get(0)).unwrap();
        assert_eq!(paid, 300000);
        let fk: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 0);
    }
}
