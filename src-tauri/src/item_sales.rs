//! Sales history of one product, stock lot by stock lot.
//!
//! A *stock run* starts when the product's stock goes from nothing to something
//! (opening stock, a delivery, a purchase) and ends when it runs out again.
//! For each run the page shows what was added, what was sold, the sales value,
//! the cost of what was sold and the profit: "10 kg of chicken came in on Monday,
//! it finished on Thursday, here is everything it made".
//!
//! Runs are worked out from the stock history (`stock_movements`), which every
//! stock change already writes, so it works for old data too and needs no new
//! tables. Sales are tied to a run through the sale's own stock movement, so a
//! receipt always lands in exactly one run.

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::auth::{self, Role};
use crate::AppState;

/// Movements that put stock on the shelf and are shown as "added" in a run.
const ADDITIONS: &[&str] = &["opening", "stock_in", "purchase", "adjustment"];
const EPS: f64 = 1e-9;

#[derive(Serialize)]
pub struct ProductInfo { pub id: i64, pub name: String, pub unit: String, pub kind: String, pub stock_qty: f64, pub track_stock: bool }

#[derive(Serialize, Clone)]
pub struct Addition {
    pub at: String,
    pub movement_type: String,
    /// In the product's base stock unit.
    pub qty: f64,
    /// How it was entered, e.g. "2 cartons"; empty when it was entered in the base unit.
    pub unit_label: String,
    pub unit_qty: f64,
    pub unit_cost_kobo: i64,
    pub user_name: String,
    pub note: String,
}

#[derive(Serialize, Default, Clone, PartialEq, Debug)]
pub struct Totals {
    pub receipts: i64,
    /// Net of returns, in the base stock unit.
    pub qty_sold: f64,
    pub sales_kobo: i64,
    pub cost_kobo: i64,
    pub profit_kobo: i64,
}

#[derive(Serialize)]
pub struct StockRun {
    pub start_movement_id: i64,
    pub end_movement_id: Option<i64>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub finished: bool,
    /// Stock already on hand when the history began (older data); normally 0.
    pub carried_in: f64,
    pub added_qty: f64,
    pub additions: Vec<Addition>,
    /// Taken out other than by sales (damaged, expired, used, counted short), base unit.
    pub other_out: f64,
    /// Stock still left (only for the run that has not finished).
    pub left_qty: f64,
    pub totals: Totals,
}

#[derive(Serialize)]
pub struct ProductRuns { pub product: ProductInfo, pub runs: Vec<StockRun> }

#[derive(Serialize)]
pub struct SaleLine {
    pub receipt_id: i64,
    pub receipt_no: String,
    pub created_at: String,
    pub cashier_name: String,
    pub customer_name: String,
    pub sold_as: String,
    /// In the unit it was sold in, after returns.
    pub quantity: f64,
    pub returned_qty: f64,
    /// In the base stock unit, after returns.
    pub base_qty: f64,
    pub unit_price_kobo: i64,
    pub sales_kobo: i64,
    pub cost_kobo: i64,
    pub profit_kobo: i64,
}

#[derive(Serialize)]
pub struct ProductSales { pub lines: Vec<SaleLine>, pub totals: Totals }

/// Which sales to include: a stock run (by movement ids) or calendar dates (local time).
pub enum Span<'a> { Run { from_id: i64, to_id: Option<i64> }, Dates { from: &'a str, to: &'a str } }

fn product_info(conn: &Connection, product_id: i64) -> Result<ProductInfo, String> {
    conn.query_row("SELECT id,name,unit,kind,stock_qty,track_stock FROM products WHERE id=?1", [product_id], |r| {
        Ok(ProductInfo { id: r.get(0)?, name: r.get(1)?, unit: r.get(2)?, kind: r.get(3)?, stock_qty: r.get(4)?, track_stock: r.get::<_, i64>(5)? == 1 })
    }).map_err(|_| "That product no longer exists.".to_string())
}

/// Sales lines of a product in a span, newest first, with returns taken off.
pub fn sales(conn: &Connection, product_id: i64, span: &Span) -> Result<ProductSales, String> {
    let (filter, a, b): (&str, String, String) = match span {
        // The receipt belongs to the run that holds its sale movement for this product.
        Span::Run { from_id, to_id } => (
            "r.id IN (SELECT m.receipt_id FROM stock_movements m WHERE m.product_id=?1 AND m.movement_type='sale' AND m.receipt_id IS NOT NULL AND m.id BETWEEN ?2 AND ?3)",
            from_id.to_string(), to_id.unwrap_or(i64::MAX).to_string()),
        Span::Dates { from, to } => ("date(r.created_at,'localtime') BETWEEN ?2 AND ?3", from.to_string(), to.to_string()),
    };
    let sql = format!(
        "SELECT r.id,r.receipt_no,r.created_at,r.cashier_name,r.customer_name,
                CASE WHEN i.sold_as<>'' THEN i.sold_as ELSE i.unit END,
                i.quantity,i.returned_qty,i.base_quantity,i.unit_price_kobo,i.line_total_kobo,i.unit_cost_kobo
         FROM receipt_items i JOIN receipts r ON r.id=i.receipt_id
         WHERE i.product_id=?1 AND r.payment_status<>'void' AND {filter}
         ORDER BY r.created_at DESC, r.id DESC, i.id");
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt.query_map(params![product_id, a, b], |r| {
        let qty: f64 = r.get(6)?;
        let returned: f64 = r.get(7)?;
        let base: f64 = r.get(8)?;
        let line_total: i64 = r.get(10)?;
        let unit_cost: i64 = r.get(11)?;
        let kept = (qty - returned).max(0.0);
        let share = if qty > 0.0 { kept / qty } else { 0.0 };
        let sales_kobo = (line_total as f64 * share).round() as i64;
        let cost_kobo = (unit_cost as f64 * kept).round() as i64;
        Ok(SaleLine {
            receipt_id: r.get(0)?, receipt_no: r.get(1)?, created_at: r.get(2)?, cashier_name: r.get(3)?, customer_name: r.get(4)?, sold_as: r.get(5)?,
            quantity: kept, returned_qty: returned, base_qty: if base > 0.0 { base * share } else { kept }, unit_price_kobo: r.get(9)?,
            sales_kobo, cost_kobo, profit_kobo: sales_kobo - cost_kobo,
        })
    }).map_err(|e| e.to_string())?;
    let lines = rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let mut t = Totals::default();
    let mut seen = std::collections::HashSet::new();
    for l in &lines {
        if seen.insert(l.receipt_id) { t.receipts += 1; }
        t.qty_sold += l.base_qty; t.sales_kobo += l.sales_kobo; t.cost_kobo += l.cost_kobo;
    }
    t.qty_sold = (t.qty_sold * 1000.0).round() / 1000.0;
    t.profit_kobo = t.sales_kobo - t.cost_kobo;
    Ok(ProductSales { lines, totals: t })
}

/// Every stock run of a product, newest first.
pub fn runs(conn: &Connection, product_id: i64) -> Result<ProductRuns, String> {
    let product = product_info(conn, product_id)?;
    struct Mv { id: i64, kind: String, delta: f64, cost: i64, label: String, unit_qty: f64, user: String, note: String, at: String }
    let mut stmt = conn.prepare(
        "SELECT id,movement_type,quantity_delta,unit_cost_kobo,unit_label,unit_qty,user_name,
                CASE WHEN reason<>'' AND note<>'' THEN reason||': '||note WHEN reason<>'' THEN reason ELSE note END,created_at
         FROM stock_movements WHERE product_id=?1 ORDER BY id").map_err(|e| e.to_string())?;
    let mvs = stmt.query_map([product_id], |r| Ok(Mv { id: r.get(0)?, kind: r.get(1)?, delta: r.get(2)?, cost: r.get(3)?, label: r.get(4)?, unit_qty: r.get(5)?, user: r.get(6)?, note: r.get(7)?, at: r.get(8)? }))
        .map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    if mvs.is_empty() { return Ok(ProductRuns { product, runs: Vec::new() }); }

    // Stock that existed before the history began (data from very old versions).
    let total: f64 = mvs.iter().map(|m| m.delta).sum();
    let carried = if (product.stock_qty - total).abs() > 1e-6 { product.stock_qty - total } else { 0.0 };
    let mut balance = carried;
    let mut out: Vec<StockRun> = Vec::new();
    let mut cur: Option<StockRun> = None;
    let new_run = |m: &Mv, carried_in: f64| StockRun {
        start_movement_id: m.id, end_movement_id: None, started_at: m.at.clone(), ended_at: None, finished: false,
        carried_in, added_qty: 0.0, additions: Vec::new(), other_out: 0.0, left_qty: 0.0, totals: Totals::default(),
    };
    if carried > EPS { cur = Some(new_run(&mvs[0], carried)); }
    for m in &mvs {
        let before = balance;
        balance += m.delta;
        if cur.is_none() && before <= EPS && balance > EPS { cur = Some(new_run(m, 0.0)); }
        if let Some(run) = cur.as_mut() {
            if m.delta > 0.0 && ADDITIONS.contains(&m.kind.as_str()) {
                run.added_qty += m.delta;
                run.additions.push(Addition {
                    at: m.at.clone(), movement_type: m.kind.clone(), qty: m.delta, unit_label: m.label.clone(), unit_qty: m.unit_qty,
                    unit_cost_kobo: m.cost, user_name: m.user.clone(), note: m.note.clone(),
                });
            } else if m.delta < 0.0 && !matches!(m.kind.as_str(), "sale" | "recipe") {
                run.other_out += -m.delta;
            }
            if balance <= EPS && before > EPS {
                run.end_movement_id = Some(m.id);
                run.ended_at = Some(m.at.clone());
                run.finished = true;
                out.push(cur.take().unwrap());
            }
        }
    }
    if let Some(mut run) = cur { run.left_qty = balance.max(0.0); out.push(run); }
    for run in out.iter_mut() {
        run.added_qty = (run.added_qty * 1000.0).round() / 1000.0;
        run.other_out = (run.other_out.max(0.0) * 1000.0).round() / 1000.0;
        run.totals = sales(conn, product_id, &Span::Run { from_id: run.start_movement_id, to_id: run.end_movement_id })?.totals;
    }
    out.reverse();
    Ok(ProductRuns { product, runs: out })
}

#[tauri::command]
pub fn product_stock_runs(state: tauri::State<'_, AppState>, session_token: String, product_id: i64) -> Result<ProductRuns, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    let conn = state.db()?;
    runs(&conn, product_id)
}

/// Sales of one product: for a stock run (`from_movement`/`to_movement`) or for dates (`from`/`to`, YYYY-MM-DD).
#[tauri::command]
pub fn product_sales(state: tauri::State<'_, AppState>, session_token: String, product_id: i64, from_movement: Option<i64>, to_movement: Option<i64>, from: Option<String>, to: Option<String>) -> Result<ProductSales, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    let conn = state.db()?;
    product_info(&conn, product_id)?;
    if let Some(from_id) = from_movement { return sales(&conn, product_id, &Span::Run { from_id, to_id: to_movement }); }
    let (from, to) = (from.unwrap_or_default(), to.unwrap_or_default());
    let valid = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok();
    if !valid(&from) || !valid(&to) { return Err("Choose a valid date range".into()); }
    if from > to { return Err("The start date must be before the end date".into()); }
    sales(&conn, product_id, &Span::Dates { from: &from, to: &to })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn product(conn: &Connection) -> i64 {
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,stock_qty) VALUES('CH1','Chicken','product','kg',500000,300000,0)", []).unwrap();
        conn.last_insert_rowid()
    }
    fn mv(conn: &Connection, p: i64, kind: &str, delta: f64, receipt: Option<i64>) {
        conn.execute("INSERT INTO stock_movements(product_id,movement_type,quantity_delta,unit_cost_kobo,receipt_id) VALUES(?1,?2,?3,300000,?4)", params![p, kind, delta, receipt]).unwrap();
        conn.execute("UPDATE products SET stock_qty=stock_qty+?1 WHERE id=?2", params![delta, p]).unwrap();
    }
    fn sell(conn: &Connection, p: i64, no: &str, qty: f64, status: &str) -> i64 {
        conn.execute("INSERT INTO receipts(receipt_no,cashier_name,subtotal_kobo,total_kobo,amount_paid_kobo,payment_status) VALUES(?1,'Ada',?2,?2,?2,?3)", params![no, (qty * 500000.0) as i64, status]).unwrap();
        let rid = conn.last_insert_rowid();
        conn.execute("INSERT INTO receipt_items(receipt_id,product_id,product_name,product_kind,unit,quantity,base_quantity,unit_price_kobo,unit_cost_kobo,line_total_kobo) VALUES(?1,?2,'Chicken','product','kg',?3,?3,500000,300000,?4)",
            params![rid, p, qty, (qty * 500000.0) as i64]).unwrap();
        mv(conn, p, "sale", -qty, Some(rid));
        rid
    }

    #[test]
    fn each_delivery_until_it_runs_out_is_one_run() {
        let conn = db::test_conn();
        let p = product(&conn);
        // Run 1: 10 kg in, sold 4 + 6 → finished. Run 2: 5 kg in, sold 2, still open.
        mv(&conn, p, "stock_in", 10.0, None);
        sell(&conn, p, "R1", 4.0, "paid");
        sell(&conn, p, "R2", 6.0, "paid");
        mv(&conn, p, "stock_in", 5.0, None);
        sell(&conn, p, "R3", 2.0, "paid");
        let r = runs(&conn, p).unwrap();
        assert_eq!(r.runs.len(), 2);
        let (open, done) = (&r.runs[0], &r.runs[1]);
        assert!(done.finished && done.ended_at.is_some());
        assert_eq!(done.added_qty, 10.0);
        assert_eq!(done.totals, Totals { receipts: 2, qty_sold: 10.0, sales_kobo: 5_000_000, cost_kobo: 3_000_000, profit_kobo: 2_000_000 });
        assert!(!open.finished);
        assert_eq!(open.left_qty, 3.0);
        assert_eq!(open.totals.qty_sold, 2.0);
        assert_eq!(open.totals.profit_kobo, 400_000);
        // The list for a run is exactly that run's receipts.
        let lines = sales(&conn, p, &Span::Run { from_id: done.start_movement_id, to_id: done.end_movement_id }).unwrap().lines;
        let nos: Vec<&str> = lines.iter().map(|l| l.receipt_no.as_str()).collect();
        assert_eq!(nos, vec!["R2", "R1"]);
    }

    #[test]
    fn top_ups_before_running_out_stay_in_the_same_run_and_voids_and_returns_count_right() {
        let conn = db::test_conn();
        let p = product(&conn);
        mv(&conn, p, "opening", 3.0, None);
        sell(&conn, p, "R1", 2.0, "paid");
        mv(&conn, p, "purchase", 4.0, None); // topped up while 1 kg was left
        let void = sell(&conn, p, "R2", 1.0, "paid");
        conn.execute("UPDATE receipts SET payment_status='void' WHERE id=?1", [void]).unwrap();
        mv(&conn, p, "void_reversal", 1.0, Some(void));
        let rid = sell(&conn, p, "R3", 2.0, "paid");
        conn.execute("UPDATE receipt_items SET returned_qty=1 WHERE receipt_id=?1", [rid]).unwrap();
        mv(&conn, p, "stock_out", -1.0, None); // 1 kg damaged
        let r = runs(&conn, p).unwrap();
        assert_eq!(r.runs.len(), 1);
        let run = &r.runs[0];
        assert_eq!(run.added_qty, 7.0);
        assert_eq!(run.additions.len(), 2);
        assert_eq!(run.other_out, 1.0);
        // R1 2 kg + R3 2 kg less 1 returned; the voided R2 is left out.
        assert_eq!(run.totals.receipts, 2);
        assert_eq!(run.totals.qty_sold, 3.0);
        assert_eq!(run.totals.sales_kobo, 1_500_000);
        assert_eq!(run.totals.cost_kobo, 900_000);
    }

    #[test]
    fn stock_from_before_the_history_is_its_own_run_and_dates_work() {
        let conn = db::test_conn();
        let p = product(&conn);
        conn.execute("UPDATE products SET stock_qty=5 WHERE id=?1", [p]).unwrap(); // no movement for it
        sell(&conn, p, "R1", 5.0, "paid");
        let r = runs(&conn, p).unwrap();
        assert_eq!(r.runs.len(), 1);
        assert!(r.runs[0].finished);
        assert_eq!(r.runs[0].carried_in, 5.0);
        assert_eq!(r.runs[0].totals.qty_sold, 5.0);
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let d = sales(&conn, p, &Span::Dates { from: &today, to: &today }).unwrap();
        assert_eq!(d.totals.receipts, 1);
        assert_eq!(d.totals.profit_kobo, 1_000_000);
    }
}
