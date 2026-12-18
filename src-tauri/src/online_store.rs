//! Online store link (eStock is the stock master).
//!
//! The business's website sells the same stock as the shop. eStock Manager is
//! offline-first and sits behind the shop's router, so it always starts the
//! conversation, whenever it has internet:
//!
//!   1. deliver any answers the store has not confirmed yet (from a sync that was cut off)
//!   2. fetch paid online orders not recorded here yet
//!   3. record each one as a normal receipt ("Online store" payment). A line that
//!      cannot be supplied because the shop has run out is reported as "short":
//!      the website refunds that line to the customer's wallet and tells them.
//!   4. send back which lines were recorded and which were short
//!   5. send every item with its selling units, prices and current stock
//!
//! It runs one minute after start-up, then every hour. If the internet is down
//! it tries again every 5 minutes until it gets through. Only this
//! installation (its Install ID) and the sync key made on the website can sync.

use crate::{activity, auth::{self, Role}, db, inventory, units::{self, q6}, AppState};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::Manager;

const FIRST_TRY_AFTER: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(15);
const RETRY_OFFLINE: Duration = Duration::from_secs(5 * 60);
const CASHIER: &str = "Online store";
const METHOD: &str = "Online store";

static RUNNING: AtomicBool = AtomicBool::new(false);
static SYNC_NOW: AtomicBool = AtomicBool::new(false);
static TIMES: Mutex<(Option<Instant>, Option<Instant>)> = Mutex::new((None, None)); // (last ok, last try)

/// Starts the background sync thread. Called once from `setup`.
pub fn start(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_TRY_AFTER);
        loop {
            if SYNC_NOW.swap(false, Ordering::SeqCst) || is_due(&app) {
                let _ = sync_once(&app);
            }
            std::thread::sleep(TICK);
        }
    });
}

fn is_due(app: &tauri::AppHandle) -> bool {
    let state = app.state::<AppState>();
    let Ok(conn) = state.db() else { return false };
    if !db::setting_bool(&conn, "online_store_enabled").unwrap_or(false) { return false; }
    let minutes: u64 = db::setting(&conn, "online_store_interval_min").ok().and_then(|v| v.parse().ok()).filter(|m| *m >= 5).unwrap_or(60);
    drop(conn);
    let (ok, tried) = *TIMES.lock().unwrap_or_else(|e| e.into_inner());
    match (ok, tried) {
        (_, None) => true,
        // Last attempt worked: wait the normal interval (one hour).
        (Some(ok), Some(t)) if t <= ok => ok.elapsed() >= Duration::from_secs(minutes * 60),
        // Last attempt failed (no internet, server down): try again soon.
        (_, Some(t)) => t.elapsed() >= RETRY_OFFLINE,
    }
}

// ------------------------------------------------------------------ wire types

#[derive(Deserialize, Clone)]
struct OnlineLine {
    item_id: String,
    estock_product_id: Option<i64>,
    estock_unit_id: Option<i64>,
    product_name: String,
    quantity: f64,
    unit_price_kobo: i64,
    line_total_kobo: i64,
    #[serde(default)]
    discount_kobo: i64,
}

#[derive(Deserialize, Clone)]
struct OnlineOrder {
    order_id: String,
    order_number: String,
    #[serde(default)]
    customer_name: String,
    #[serde(default)]
    customer_phone: String,
    #[serde(default)]
    customer_email: String,
    #[serde(default)]
    delivery: String,
    items: Vec<OnlineLine>,
}

#[derive(Serialize, Deserialize, Clone)]
struct LineResult { item_id: String, status: String, note: String }

#[derive(Serialize, Deserialize, Clone)]
struct OrderResult { order_id: String, receipt_no: String, items: Vec<LineResult> }

#[derive(Serialize, Clone, Default)]
pub struct SyncSummary {
    pub orders_recorded: usize,
    pub lines_short: usize,
    pub items_sent: usize,
    pub finished_at: String,
}

// ------------------------------------------------------------------ HTTP

struct Client { agent: ureq::Agent, base: String, install: String, key: String, version: String }

impl Client {
    fn req(&self, method: &str, path: &str) -> ureq::Request {
        self.agent
            .request(method, &format!("{}{}", self.base, path))
            .set("Authorization", &format!("Bearer {}", self.key))
            .set("X-Estock-Install", &self.install)
            .set("X-Estock-Version", &self.version)
            // Which app is syncing, so the store never mixes it up with eStock Manager on the same computer.
            .set("X-Estock-App", "annies-cosmetics")
            .set("Accept", "application/json")
    }

    fn read(res: Result<ureq::Response, ureq::Error>) -> Result<serde_json::Value, String> {
        match res {
            Ok(r) => {
                let text = r.into_string().map_err(|e| format!("Could not read the store's reply: {e}"))?;
                serde_json::from_str(&text).map_err(|_| "The store sent a reply Annies Cosmetics could not understand. Check the store address.".to_string())
            }
            Err(ureq::Error::Status(code, r)) => {
                let detail = r.into_string().ok()
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .and_then(|v| v.get("detail").and_then(|d| d.as_str()).map(str::to_string))
                    .unwrap_or_default();
                Err(match code {
                    401 => "The online store did not accept this installation. Check the sync key in Settings → Online store.".into(),
                    404 => "The online store address is wrong (sync page not found).".into(),
                    429 => "The online store asked Annies Cosmetics to slow down. It will try again shortly.".into(),
                    _ => format!("The online store returned an error ({code}). {detail}"),
                })
            }
            Err(e) => Err(format!("No connection to the online store ({e}). Annies Cosmetics will try again when the internet is back.")),
        }
    }

    fn get(&self, path: &str) -> Result<serde_json::Value, String> { Self::read(self.req("GET", path).call()) }

    fn post(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
        Self::read(self.req("POST", path).set("Content-Type", "application/json").send_string(&body.to_string()))
    }
}

/// Accepts https:// addresses, and http:// only for a computer on the same network (testing).
fn clean_url(url: &str) -> Result<String, String> {
    let u = url.trim().trim_end_matches('/').to_string();
    if u.is_empty() { return Ok(u); }
    let local = ["http://localhost", "http://127.0.0.1", "http://192.168.", "http://10."].iter().any(|p| u.starts_with(p));
    if !u.starts_with("https://") && !local { return Err("The store address must start with https:// (for example https://shop.example.com)".into()); }
    if u.len() > 200 || u.contains(' ') { return Err("The store address is not valid".into()); }
    Ok(u)
}

// ------------------------------------------------------------------ one sync

struct RunGuard;
impl Drop for RunGuard { fn drop(&mut self) { RUNNING.store(false, Ordering::SeqCst); } }

pub fn sync_once(app: &tauri::AppHandle) -> Result<SyncSummary, String> {
    if RUNNING.swap(true, Ordering::SeqCst) { return Err("A sync is already running".into()); }
    let _guard = RunGuard;
    if let Ok(mut t) = TIMES.lock() { t.1 = Some(Instant::now()); }

    let state = app.state::<AppState>();
    let result = run(app, &state);
    if let Ok(conn) = state.db() {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        match &result {
            Ok(s) => {
                let _ = db::set_setting(&conn, "online_store_last_sync", &now);
                let _ = db::set_setting(&conn, "online_store_last_result", &format!("{} online order(s) recorded, {} line(s) out of stock, {} item(s) sent", s.orders_recorded, s.lines_short, s.items_sent));
                let _ = db::set_setting(&conn, "online_store_last_error", "");
            }
            Err(e) => { let _ = db::set_setting(&conn, "online_store_last_error", &format!("{now}: {e}")); }
        }
    }
    if result.is_ok() { if let Ok(mut t) = TIMES.lock() { t.0 = Some(Instant::now()); } }
    result
}

fn run(app: &tauri::AppHandle, state: &tauri::State<'_, AppState>) -> Result<SyncSummary, String> {
    let (url, key, enabled) = {
        let conn = state.db()?;
        (db::setting(&conn, "online_store_url")?, db::setting(&conn, "online_store_key")?, db::setting_bool(&conn, "online_store_enabled")?)
    };
    if !enabled || url.is_empty() || key.is_empty() { return Err("The online store link is not set up".into()); }
    let install = state.license.lock().ok().and_then(|g| g.as_ref().map(|l| l.install_id.clone())).unwrap_or_default();
    if install.is_empty() { return Err("Install ID not ready yet".into()); }

    let client = Client {
        agent: ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout(Duration::from_secs(90)).build(),
        base: format!("{url}/api/estock/v1"),
        install,
        key,
        version: app.package_info().version.to_string(),
    };
    let mut summary = SyncSummary::default();

    // 1. Answers from an earlier, interrupted sync.
    deliver_answers(&client, state)?;

    // 2. Hello (also tells us how often to sync).
    let business = { let conn = state.db()?; db::setting(&conn, "business_name").unwrap_or_default() };
    let hello = client.post("/handshake", &serde_json::json!({ "app_version": client.version, "business_name": business }))?;
    if let Some(m) = hello.get("sync_interval_minutes").and_then(|v| v.as_i64()).filter(|m| *m >= 5 && *m <= 1440) {
        let conn = state.db()?;
        db::set_setting(&conn, "online_store_interval_min", &m.to_string())?;
    }

    // 3. Paid online orders → receipts. Several rounds in case there are many.
    for _ in 0..10 {
        let data = client.get("/orders?limit=50")?;
        let orders: Vec<OnlineOrder> = serde_json::from_value(data.get("orders").cloned().unwrap_or_default())
            .map_err(|e| format!("Could not read the online orders: {e}"))?;
        if orders.is_empty() { break; }
        for order in &orders {
            let mut conn = state.db()?;
            let res = record_order(&mut conn, order)?;
            summary.lines_short += res.items.iter().filter(|l| l.status == "short").count();
            if res.items.iter().any(|l| l.status == "applied") { summary.orders_recorded += 1; }
        }
        // 4. Tell the store (short lines are refunded to the customer's wallet there).
        deliver_answers(&client, state)?;
        if orders.len() < 50 { break; }
    }

    // 5. Every item with its units, prices and stock.
    let products = { let conn = state.db()?; catalogue(&conn)? };
    summary.items_sent = products.len();
    client.post("/catalogue", &serde_json::json!({ "full": true, "products": products }))?;

    if summary.orders_recorded > 0 || summary.lines_short > 0 {
        let conn = state.db()?;
        activity::log(&conn, None, "online_store", "sync", None, CASHIER,
            &format!("{} online order(s) recorded as receipts; {} line(s) could not be supplied and were refunded online", summary.orders_recorded, summary.lines_short), &[]);
    }
    summary.finished_at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    Ok(summary)
}

fn deliver_answers(client: &Client, state: &tauri::State<'_, AppState>) -> Result<(), String> {
    let pending: Vec<(String, String)> = {
        let conn = state.db()?;
        let mut stmt = conn.prepare("SELECT order_id,result_json FROM online_orders WHERE acked_at IS NULL ORDER BY received_at LIMIT 200").map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        rows
    };
    if pending.is_empty() { return Ok(()); }
    let results: Vec<serde_json::Value> = pending.iter().filter_map(|(_, j)| serde_json::from_str(j).ok()).collect();
    client.post("/orders/ack", &serde_json::json!({ "results": results }))?;
    let conn = state.db()?;
    for (id, _) in &pending {
        conn.execute("UPDATE online_orders SET acked_at=CURRENT_TIMESTAMP WHERE order_id=?1", [id]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Records one online order as a receipt, in one transaction. Lines the shop
/// cannot supply are left out of the receipt and reported as "short".
/// Recording the same order again returns the first answer (never two receipts).
fn record_order(conn: &mut Connection, o: &OnlineOrder) -> Result<OrderResult, String> {
    if let Some(json) = conn.query_row("SELECT result_json FROM online_orders WHERE order_id=?1", [&o.order_id], |r| r.get::<_, String>(0)).optional().map_err(|e| e.to_string())? {
        return serde_json::from_str(&json).map_err(|e| e.to_string());
    }
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let allow_negative = db::setting_bool(&tx, "allow_negative_stock")?;

    struct Line { pid: i64, name: String, kind: String, unit: String, unit_id: Option<i64>, factor: f64, qty: f64, base_qty: f64, price: i64, cost: i64, total: i64, discount: i64, track: bool, expiry: bool, sold_as: String }
    let mut lines: Vec<Line> = Vec::new();
    let mut results: Vec<LineResult> = Vec::new();

    for item in &o.items {
        let short = |note: String| LineResult { item_id: item.item_id.clone(), status: "short".into(), note };
        let Some(pid) = item.estock_product_id else { results.push(short(format!("{} is not an item in Annies Cosmetics", item.product_name))); continue };
        if !item.quantity.is_finite() || item.quantity <= 0.0 { results.push(short("Invalid quantity".into())); continue; }
        let row: Option<(String, String, String, i64, i64, f64, i64)> = tx
            .query_row("SELECT name,kind,unit,cost_price_kobo,track_stock,stock_qty,track_expiry FROM products WHERE id=?1 AND active=1", [pid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
            .optional().map_err(|e| e.to_string())?;
        let Some((name, kind, base_unit, base_cost, track, stock, expiry)) = row else { results.push(short(format!("{} is no longer sold in the shop", item.product_name))); continue };
        if kind == "material" { results.push(short(format!("{name} is not for sale"))); continue; }
        let unit = match units::resolve(&tx, pid, item.estock_unit_id, false) { Ok(u) => u, Err(e) => { results.push(short(e)); continue } };
        let base_qty = q6(item.quantity * unit.factor);
        let track = track == 1;
        let already: f64 = lines.iter().filter(|l| l.pid == pid).map(|l| l.base_qty).sum();
        if track && !allow_negative && stock + 1e-9 < already + base_qty {
            let left = (stock - already).max(0.0);
            results.push(short(format!("Only {} of {name} left in the shop", units::mixed_label(left, &base_unit, &units::units_of(&tx, pid)?))));
            continue;
        }
        let sold_as = if unit.unit_id.is_some() { unit.sold_as() } else { String::new() };
        lines.push(Line {
            pid, name, kind, unit: unit.name.clone(), unit_id: unit.unit_id, factor: unit.factor,
            qty: item.quantity, base_qty, price: item.unit_price_kobo.max(0), cost: ((base_cost as f64) * unit.factor).round() as i64,
            total: item.line_total_kobo.max(0), discount: item.discount_kobo.max(0), track, expiry: expiry == 1, sold_as,
        });
        results.push(LineResult { item_id: item.item_id.clone(), status: "applied".into(), note: String::new() });
    }

    let mut receipt_no = String::new();
    let mut receipt_id: Option<i64> = None;
    if !lines.is_empty() {
        let subtotal: i64 = lines.iter().map(|l| l.total).sum();
        let discount: i64 = lines.iter().map(|l| l.discount).sum::<i64>().min(subtotal);
        let total = subtotal - discount;
        let prefix: String = db::setting(&tx, "receipt_prefix")?.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>().to_uppercase();
        let prefix = if prefix.is_empty() { "RCP".to_string() } else { prefix };
        let next_id: i64 = tx.query_row("SELECT COALESCE(MAX(id),0)+1 FROM receipts", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        receipt_no = format!("{prefix}-{}-{:05}", chrono::Local::now().format("%y%m"), next_id);
        let fulfilment = if db::setting_bool(&tx, "track_collection")? { "pending" } else { "none" };
        let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
        let note = cut(&format!("Online order {} · Deliver to: {}", o.order_number, o.delivery), 500);
        let email = if crate::sales::valid_email(&o.customer_email) { cut(&o.customer_email, 254) } else { String::new() };
        tx.execute(
            "INSERT INTO receipts(receipt_no,customer_id,customer_name,customer_phone,customer_email,cashier_id,cashier_name,subtotal_kobo,discount_kobo,tax_kobo,total_kobo,amount_paid_kobo,change_kobo,payment_status,fulfilment_status,collection_date,note)
             VALUES(?1,NULL,?2,?3,?4,NULL,?5,?6,?7,0,?8,?8,0,'paid',?9,'',?10)",
            params![receipt_no, cut(&o.customer_name, 120), cut(&o.customer_phone, 40), email, CASHIER, subtotal, discount, total, fulfilment, note],
        ).map_err(|e| e.to_string())?;
        let rid = tx.last_insert_rowid();
        receipt_id = Some(rid);
        for l in &lines {
            tx.execute(
                "INSERT INTO receipt_items(receipt_id,product_id,product_name,product_kind,unit,quantity,unit_price_kobo,unit_cost_kobo,line_total_kobo,stock_deducted,base_quantity,sold_as,unit_id,unit_factor) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                params![rid, l.pid, l.name, l.kind, l.unit, l.qty, l.price, l.cost, l.total, l.track as i64, l.base_qty, l.sold_as, l.unit_id, l.factor],
            ).map_err(|e| e.to_string())?;
            if l.track {
                tx.execute("UPDATE products SET stock_qty=ROUND(stock_qty-?1,6),updated_at=CURRENT_TIMESTAMP WHERE id=?2", params![l.base_qty, l.pid]).map_err(|e| e.to_string())?;
                tx.execute(
                    "INSERT INTO stock_movements(product_id,movement_type,quantity_delta,unit_cost_kobo,note,receipt_id,user_name) VALUES(?1,'sale',?2,?3,?4,?5,?6)",
                    params![l.pid, -l.base_qty, if l.factor > 0.0 { ((l.cost as f64) / l.factor).round() as i64 } else { l.cost }, format!("Online sale {receipt_no} ({})", o.order_number), rid, CASHIER],
                ).map_err(|e| e.to_string())?;
                inventory::tag_last_movement(&tx, &l.unit, l.qty, "sale", &receipt_no)?;
                if l.expiry { inventory::consume_batches(&tx, l.pid, l.base_qty)?; }
            }
        }
        if total > 0 {
            tx.execute("INSERT OR IGNORE INTO payment_methods(name,active,sort_order) VALUES(?1,0,99)", [METHOD]).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO receipt_payments(receipt_id,method,amount_kobo,reference,received_by) VALUES(?1,?2,?3,?4,?5)",
                params![rid, METHOD, total, cut(&o.order_number, 80), CASHIER]).map_err(|e| e.to_string())?;
        }
    }

    let result = OrderResult { order_id: o.order_id.clone(), receipt_no: receipt_no.clone(), items: results };
    let applied = result.items.iter().filter(|l| l.status == "applied").count() as i64;
    let short = result.items.len() as i64 - applied;
    tx.execute(
        "INSERT INTO online_orders(order_id,order_number,receipt_id,receipt_no,applied_lines,short_lines,result_json) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![o.order_id, o.order_number, receipt_id, receipt_no, applied, short, serde_json::to_string(&result).map_err(|e| e.to_string())?],
    ).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

/// Every sellable item with its selling units, prices (kobo) and stock (base units).
fn catalogue(conn: &Connection) -> Result<Vec<serde_json::Value>, String> {
    let mut units_by: std::collections::HashMap<i64, Vec<serde_json::Value>> = std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT id,product_id,name,factor,price_kobo,wholesale_price_kobo,wholesale_min_qty,barcode,is_purchase,active FROM product_units ORDER BY product_id,sort_order,id").map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(1)?, serde_json::json!({
            "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(2)?, "factor": r.get::<_, f64>(3)?, "price_kobo": r.get::<_, i64>(4)?,
            "wholesale_price_kobo": r.get::<_, i64>(5)?, "wholesale_min_qty": r.get::<_, f64>(6)?, "barcode": r.get::<_, String>(7)?,
            "is_purchase": r.get::<_, i64>(8)? == 1, "active": r.get::<_, i64>(9)? == 1,
        })))).map_err(|e| e.to_string())?;
        for row in rows { let (pid, u) = row.map_err(|e| e.to_string())?; units_by.entry(pid).or_default().push(u); }
    }
    let mut stmt = conn.prepare(
        "SELECT p.id,p.sku,p.name,p.brand,COALESCE(c.name,''),p.variant,p.size,p.unit,p.selling_price_kobo,p.cost_price_kobo,p.wholesale_price_kobo,p.wholesale_min_qty,
                p.stock_qty,p.reorder_level,p.barcode,p.description,p.kind,p.track_stock,p.active
         FROM products p LEFT JOIN categories c ON c.id=p.category_id ORDER BY p.id",
    ).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        let id: i64 = r.get(0)?;
        Ok((id, serde_json::json!({
            "id": id, "sku": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?, "brand": r.get::<_, String>(3)?, "category": r.get::<_, String>(4)?,
            "variant": r.get::<_, String>(5)?, "size": r.get::<_, String>(6)?, "unit": r.get::<_, String>(7)?,
            "selling_price_kobo": r.get::<_, i64>(8)?, "cost_price_kobo": r.get::<_, i64>(9)?, "wholesale_price_kobo": r.get::<_, i64>(10)?,
            "wholesale_min_qty": r.get::<_, f64>(11)?, "stock_qty": q6(r.get::<_, f64>(12)?), "reorder_level": r.get::<_, f64>(13)?,
            "barcode": r.get::<_, String>(14)?, "description": r.get::<_, String>(15)?, "kind": r.get::<_, String>(16)?,
            "track_stock": r.get::<_, i64>(17)? == 1, "active": r.get::<_, i64>(18)? == 1,
        })))
    }).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (id, mut p) = row.map_err(|e| e.to_string())?;
        p["units"] = serde_json::Value::Array(units_by.remove(&id).unwrap_or_default());
        out.push(p);
    }
    Ok(out)
}

// ------------------------------------------------------------------ commands (Settings → Online store)

#[derive(Serialize)]
pub struct OnlineStoreStatus {
    enabled: bool,
    url: String,
    key_set: bool,
    install_id: String,
    interval_min: String,
    last_sync: String,
    last_result: String,
    last_error: String,
    waiting_answers: i64,
    orders_recorded: i64,
    lines_short: i64,
    syncing: bool,
}

fn status_of(conn: &Connection, state: &tauri::State<'_, AppState>) -> Result<OnlineStoreStatus, String> {
    let n = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
    Ok(OnlineStoreStatus {
        enabled: db::setting_bool(conn, "online_store_enabled")?,
        url: db::setting(conn, "online_store_url")?,
        key_set: !db::setting(conn, "online_store_key")?.is_empty(),
        install_id: state.license.lock().ok().and_then(|g| g.as_ref().map(|l| l.install_id.clone())).unwrap_or_default(),
        interval_min: db::setting(conn, "online_store_interval_min")?,
        last_sync: db::setting(conn, "online_store_last_sync")?,
        last_result: db::setting(conn, "online_store_last_result")?,
        last_error: db::setting(conn, "online_store_last_error")?,
        waiting_answers: n("SELECT COUNT(*) FROM online_orders WHERE acked_at IS NULL"),
        orders_recorded: n("SELECT COUNT(*) FROM online_orders WHERE applied_lines>0"),
        lines_short: n("SELECT COALESCE(SUM(short_lines),0) FROM online_orders"),
        syncing: RUNNING.load(Ordering::SeqCst),
    })
}

#[tauri::command]
pub fn online_store_status(state: tauri::State<'_, AppState>, session_token: String) -> Result<OnlineStoreStatus, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    let conn = state.db()?;
    status_of(&conn, &state)
}

#[derive(Deserialize)]
pub struct OnlineStoreInput { url: String, key: Option<String>, enabled: bool }

#[tauri::command]
pub fn online_store_save(state: tauri::State<'_, AppState>, session_token: String, input: OnlineStoreInput) -> Result<OnlineStoreStatus, String> {
    let me = auth::require(&state, &session_token, Role::Owner)?;
    let url = clean_url(&input.url)?;
    let conn = state.db()?;
    if let Some(k) = input.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        if !k.starts_with("estk_") || k.len() < 20 || k.len() > 120 || k.contains(char::is_whitespace) {
            return Err("The sync key should start with estk_. Copy it again from the website: Admin → eStock Sync.".into());
        }
        db::set_setting(&conn, "online_store_key", k)?;
    }
    if input.enabled && (url.is_empty() || db::setting(&conn, "online_store_key")?.is_empty()) {
        return Err("Enter the store address and the sync key first.".into());
    }
    db::set_setting(&conn, "online_store_url", &url)?;
    db::set_setting(&conn, "online_store_enabled", if input.enabled { "1" } else { "0" })?;
    activity::log(&conn, Some(&me), "online_store", if input.enabled { "connected" } else { "paused" }, None, "Online store", &url, &[]);
    if input.enabled { SYNC_NOW.store(true, Ordering::SeqCst); }
    status_of(&conn, &state)
}

/// Starts a sync straight away (in the background so the screen stays usable).
#[tauri::command]
pub fn online_store_sync_now(app: tauri::AppHandle, state: tauri::State<'_, AppState>, session_token: String) -> Result<(), String> {
    auth::require(&state, &session_token, Role::Manager)?;
    {
        let conn = state.db()?;
        if !db::setting_bool(&conn, "online_store_enabled")? { return Err("Turn on the online store link first.".into()); }
    }
    if RUNNING.load(Ordering::SeqCst) { return Err("A sync is already running.".into()); }
    std::thread::spawn(move || { let _ = sync_once(&app); });
    Ok(())
}

#[tauri::command]
pub fn online_store_disconnect(state: tauri::State<'_, AppState>, session_token: String) -> Result<OnlineStoreStatus, String> {
    let me = auth::require(&state, &session_token, Role::Owner)?;
    let conn = state.db()?;
    db::set_setting(&conn, "online_store_enabled", "0")?;
    db::set_setting(&conn, "online_store_key", "")?;
    activity::log(&conn, Some(&me), "online_store", "disconnected", None, "Online store", "Sync key removed", &[]);
    status_of(&conn, &state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shop() -> Connection {
        let conn = db::test_conn();
        conn.execute_batch(
            "INSERT INTO users(username,password_hash,role) VALUES('boss','x','owner');
             INSERT INTO products(id,sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty) VALUES(1,'RICE','Ofada Rice','product','cup',30000,26000,1,300);
             INSERT INTO product_units(id,product_id,name,factor,price_kobo,is_purchase) VALUES(10,1,'bag',228,6500000,1),(11,1,'custard',19,560000,0);",
        ).unwrap();
        conn
    }

    fn order(id: &str, lines: Vec<(Option<i64>, Option<i64>, f64, i64)>) -> OnlineOrder {
        OnlineOrder {
            order_id: id.into(), order_number: format!("ORD-{id}"), customer_name: "Ada".into(), customer_phone: "0803".into(),
            customer_email: "ada@example.com".into(), delivery: "1 Road (GRA)".into(),
            items: lines.into_iter().enumerate().map(|(i, (p, u, q, price))| OnlineLine {
                item_id: format!("{id}-{i}"), estock_product_id: p, estock_unit_id: u, product_name: "Ofada Rice".into(),
                quantity: q, unit_price_kobo: price, line_total_kobo: (price as f64 * q) as i64, discount_kobo: 0,
            }).collect(),
        }
    }

    #[test]
    fn records_receipt_and_reports_shortage_once() {
        let mut conn = shop();
        // 1 bag (228 cups) fits in 300 cups; 5 custards (95 cups) after that do not.
        let o = order("a", vec![(Some(1), Some(10), 1.0, 6500000), (Some(1), Some(11), 5.0, 560000)]);
        let r = record_order(&mut conn, &o).unwrap();
        assert_eq!(r.items[0].status, "applied");
        assert_eq!(r.items[1].status, "short");
        assert!(!r.receipt_no.is_empty());
        let stock: f64 = conn.query_row("SELECT stock_qty FROM products WHERE id=1", [], |x| x.get(0)).unwrap();
        assert!((stock - 72.0).abs() < 1e-6);
        let paid: i64 = conn.query_row("SELECT amount_kobo FROM receipt_payments", [], |x| x.get(0)).unwrap();
        assert_eq!(paid, 6500000);
        // Same order again: same answer, no second receipt.
        let again = record_order(&mut conn, &o).unwrap();
        assert_eq!(again.receipt_no, r.receipt_no);
        let receipts: i64 = conn.query_row("SELECT COUNT(*) FROM receipts", [], |x| x.get(0)).unwrap();
        assert_eq!(receipts, 1);
    }

    #[test]
    fn unlinked_or_unknown_items_are_short_without_receipt() {
        let mut conn = shop();
        let r = record_order(&mut conn, &order("b", vec![(None, None, 1.0, 100), (Some(999), None, 1.0, 100)])).unwrap();
        assert!(r.items.iter().all(|l| l.status == "short"));
        assert!(r.receipt_no.is_empty());
    }

    #[test]
    fn catalogue_lists_units_and_stock() {
        let conn = shop();
        let c = catalogue(&conn).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0]["units"].as_array().unwrap().len(), 2);
        assert_eq!(c[0]["stock_qty"].as_f64().unwrap(), 300.0);
    }

    #[test]
    fn store_address_must_be_https() {
        assert!(clean_url("http://shop.example.com").is_err());
        assert_eq!(clean_url("https://shop.example.com/").unwrap(), "https://shop.example.com");
        assert!(clean_url("http://localhost:8020").is_ok());
    }
}
