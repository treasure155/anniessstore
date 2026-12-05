//! Receipts, payments, voids, returns, pickup tracking, held sales,
//! customers and statements.

use crate::activity;
use crate::{auth::{self, Role, Session}, db, held, inventory, shifts, units::{self, q6}, AppState};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

// ------------------------------------------------------------------ input / output types

#[derive(Deserialize)]
pub struct SaleItemInput {
    pub product_id: i64,
    pub quantity: f64,
    /// Only honoured when price overrides are enabled in Settings.
    pub unit_price_kobo: Option<i64>,
    /// "pack" sells whole packs (e.g. cartons); otherwise single units.
    #[serde(default)]
    pub sell_as: Option<String>,
    /// The selling unit (carton, half bag, cup…). Base unit when empty.
    #[serde(default)]
    pub unit_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct PaymentInput {
    pub method: String,
    pub amount_kobo: i64,
    pub reference: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateReceiptInput {
    pub customer_id: Option<i64>,
    pub customer_name: Option<String>,
    pub customer_phone: Option<String>,
    pub customer_email: Option<String>,
    pub discount_kobo: i64,
    pub note: Option<String>,
    pub collection_date: Option<String>,
    pub items: Vec<SaleItemInput>,
    pub payments: Vec<PaymentInput>,
    /// Completing a held receipt: its protected quantities are checked and
    /// it is closed in the same transaction as the sale.
    #[serde(default)]
    pub held_sale_id: Option<i64>,
}

#[derive(Serialize, Clone)]
pub struct ReceiptLine {
    pub id: i64,
    /// The product this line sold (None for a product deleted since), used to open its sales history.
    pub product_id: Option<i64>,
    pub product_name: String,
    pub product_kind: String,
    pub unit: String,
    pub quantity: f64,
    pub unit_price_kobo: i64,
    pub line_total_kobo: i64,
    pub returned_qty: f64,
    pub sold_as: String,
}

#[derive(Serialize, Clone)]
pub struct ReceiptPayment {
    pub method: String,
    pub amount_kobo: i64,
    pub reference: String,
    pub received_by: String,
    pub created_at: String,
}

#[derive(Serialize, Clone)]
pub struct ReturnInfo {
    pub return_no: String,
    pub value_kobo: i64,
    pub refund_paid_kobo: i64,
    pub refund_method: String,
    pub reason: String,
    pub user_name: String,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct ReceiptDetail {
    pub id: i64,
    pub receipt_no: String,
    pub customer_id: Option<i64>,
    pub customer_name: String,
    pub customer_phone: String,
    pub customer_email: String,
    pub cashier_name: String,
    pub subtotal_kobo: i64,
    pub discount_kobo: i64,
    pub tax_kobo: i64,
    pub total_kobo: i64,
    pub amount_paid_kobo: i64,
    pub change_kobo: i64,
    pub returned_kobo: i64,
    pub refunded_kobo: i64,
    pub balance_kobo: i64,
    pub payment_status: String,
    pub fulfilment_status: String,
    pub collection_date: String,
    pub note: String,
    pub void_reason: String,
    pub voided_by: String,
    pub created_at: String,
    pub items: Vec<ReceiptLine>,
    pub payments: Vec<ReceiptPayment>,
    pub returns: Vec<ReturnInfo>,
}

#[derive(Serialize)]
pub struct ReceiptSummary {
    id: i64,
    receipt_no: String,
    customer_name: String,
    customer_email: String,
    cashier_name: String,
    total_kobo: i64,
    amount_paid_kobo: i64,
    returned_kobo: i64,
    refunded_kobo: i64,
    payment_status: String,
    fulfilment_status: String,
    collection_date: String,
    created_at: String,
    item_count: i64,
}

fn clean(s: &Option<String>, max: usize, field: &str) -> Result<String, String> {
    let v = s.as_deref().unwrap_or("").trim().to_string();
    if v.chars().count() > max { return Err(format!("{field} is too long")); }
    Ok(v)
}

pub fn valid_email(e: &str) -> bool {
    let e = e.trim();
    if e.len() > 254 || e.contains(char::is_whitespace) { return false; }
    match e.split_once('@') {
        Some((local, domain)) => !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.'),
        None => false,
    }
}

/// Status from what is owed after returns and what was kept after refunds.
fn status_for(paid_net: i64, net_total: i64) -> &'static str {
    if paid_net >= net_total { "paid" } else if paid_net > 0 { "partial" } else { "unpaid" }
}

/// SQL for the amount still owed on a receipt row aliased `r`.
pub const OWED_SQL: &str = "MAX(0,(r.total_kobo-r.returned_kobo)-(r.amount_paid_kobo-r.refunded_kobo))";

// ------------------------------------------------------------------ create

/// What these lines cost at list prices, with tax when it is switched on
/// (used for sample sales, which are paid exactly).
pub fn quote_total(tx: &Connection, items: &[SaleItemInput]) -> Result<i64, String> {
    let mut sub = 0i64;
    for item in items {
        let unit = units::resolve(tx, item.product_id, item.unit_id, false)?;
        sub += ((unit.list_price(item.quantity) as f64) * item.quantity).round() as i64;
    }
    let tax_rate: f64 = db::setting(tx, "tax_rate")?.parse().unwrap_or(0.0);
    let tax = if db::setting_bool(tx, "tax_enabled")? && tax_rate > 0.0 { ((sub as f64) * tax_rate / 100.0).round() as i64 } else { 0 };
    Ok(sub + tax)
}

pub fn create_receipt_tx(tx: &Transaction<'_>, input: CreateReceiptInput, cashier: &Session) -> Result<ReceiptDetail, String> {
    if input.items.is_empty() { return Err("Add at least one item to the receipt".into()); }
    if input.items.len() > 500 { return Err("A receipt can hold at most 500 lines".into()); }
    if input.discount_kobo < 0 { return Err("Discount cannot be negative".into()); }

    let allow_override = db::setting_bool(tx, "allow_price_override")?;
    let allow_negative = db::setting_bool(tx, "allow_negative_stock")?;
    let tax_enabled = db::setting_bool(tx, "tax_enabled")?;
    let tax_rate: f64 = db::setting(tx, "tax_rate")?.parse().unwrap_or(0.0);
    let track_collection = db::setting_bool(tx, "track_collection")?;
    let shift_id = shifts::open_shift_id(tx, cashier.user_id)?;
    if db::setting_bool(tx, "require_shift")? && shift_id.is_none() {
        return Err("Open your shift (count the cash in the drawer) before selling.".into());
    }

    let mut customer_name = clean(&input.customer_name, 120, "Customer name")?;
    let mut customer_phone = clean(&input.customer_phone, 40, "Customer phone")?;
    let mut customer_email = clean(&input.customer_email, 254, "Customer email")?;
    if !customer_email.is_empty() && !valid_email(&customer_email) { return Err("Customer email address is not valid".into()); }
    if let Some(cid) = input.customer_id {
        let c: Option<(String, String, String)> = tx.query_row("SELECT name,phone,email FROM customers WHERE id=?1", [cid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(|e| e.to_string())?;
        let (n, p, e) = c.ok_or("Selected customer no longer exists")?;
        if customer_name.is_empty() { customer_name = n; }
        if customer_phone.is_empty() { customer_phone = p; }
        if customer_email.is_empty() { customer_email = e; }
    }
    let note = clean(&input.note, 500, "Note")?;
    let collection_date = clean(&input.collection_date, 20, "Collection date")?;

    // Resolve lines. Stock is checked on base units across all lines of the same item.
    struct Line { pid: i64, name: String, kind: String, unit: String, unit_id: Option<i64>, factor: f64, qty: f64, base_qty: f64, price: i64, cost: i64, total: i64, track: bool, expiry: bool, sold_as: String }
    let mut lines: Vec<Line> = Vec::new();
    let mut subtotal: i64 = 0;
    for item in &input.items {
        if !item.quantity.is_finite() || item.quantity <= 0.0 || item.quantity > 1_000_000.0 { return Err("Every quantity must be greater than zero".into()); }
        let row: Option<(String, String, String, i64, i64, f64, i64)> = tx
            .query_row(
                "SELECT name,kind,unit,cost_price_kobo,track_stock,stock_qty,track_expiry FROM products WHERE id=?1 AND active=1",
                [item.product_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((name, kind, base_unit, base_cost, track, stock, expiry)) = row
            else { return Err("One of the items is no longer available. Refresh and try again.".into()) };
        if kind == "material" { return Err(format!("{name} is an internal stock material and cannot be sold. Change its type to product to sell it.")); }
        let unit = units::resolve(tx, item.product_id, item.unit_id, item.unit_id.is_none() && item.sell_as.as_deref() == Some("pack"))?;
        let list_price = unit.list_price(item.quantity);
        let price = match item.unit_price_kobo {
            Some(p) if p != list_price && p != unit.price_kobo => {
                if !allow_override && cashier.role < Role::Manager { return Err("Price changes at the till are switched off in Settings".into()); }
                if p < 0 { return Err("Price cannot be negative".into()); }
                p
            }
            _ => list_price,
        };
        let base_qty = q6(item.quantity * unit.factor);
        let track = track == 1;
        let already: f64 = lines.iter().filter(|l| l.pid == item.product_id).map(|l| l.base_qty).sum();
        if track && !allow_negative && stock + 1e-9 < already + base_qty {
            return Err(format!("Not enough stock for {name}. Available: {}", units::mixed_label(stock, &base_unit, &units::units_of(tx, item.product_id)?)));
        }
        // Items made from a recipe cost what their ingredients cost.
        let recipe_cost: f64 = tx.query_row("SELECT COALESCE(SUM(ri.quantity*m.cost_price_kobo),0) FROM recipe_items ri JOIN products m ON m.id=ri.material_id WHERE ri.product_id=?1", [item.product_id], |r| r.get(0)).map_err(|e| e.to_string())?;
        let per_base_cost = if recipe_cost > 0.0 { recipe_cost.round() as i64 } else { base_cost };
        let line_total = ((price as f64) * item.quantity).round() as i64;
        subtotal = subtotal.checked_add(line_total).ok_or("Receipt total is too large")?;
        let sold_as = if unit.unit_id.is_some() { unit.sold_as() } else { String::new() };
        lines.push(Line {
            pid: item.product_id, name, kind, unit: unit.name.clone(), unit_id: unit.unit_id, factor: unit.factor, qty: item.quantity, base_qty, price,
            cost: ((per_base_cost as f64) * unit.factor).round() as i64, total: line_total, track, expiry: expiry == 1, sold_as,
        });
    }
    // A held receipt can only be completed with at least its protected quantities.
    if let Some(hid) = input.held_sale_id {
        let mut totals: Vec<(i64, f64)> = Vec::new();
        for l in &lines { match totals.iter_mut().find(|t| t.0 == l.pid) { Some(t) => t.1 = q6(t.1 + l.base_qty), None => totals.push((l.pid, l.base_qty)) } }
        held::check_against_baseline(tx, hid, &totals)?;
    }
    if input.discount_kobo > subtotal { return Err("Discount cannot be more than the subtotal".into()); }
    let taxable = subtotal - input.discount_kobo;
    let tax = if tax_enabled && tax_rate > 0.0 { ((taxable as f64) * tax_rate / 100.0).round() as i64 } else { 0 };
    let total = taxable + tax;

    // Payments: tendered amounts may exceed the total (change is given back);
    // less than the total makes a credit sale, which needs a named customer.
    let mut tendered: i64 = 0;
    let mut payments: Vec<(String, i64, String)> = Vec::new();
    for p in &input.payments {
        if p.amount_kobo <= 0 { continue; }
        let method: Option<String> = tx.query_row("SELECT name FROM payment_methods WHERE name=?1 COLLATE NOCASE AND active=1", [p.method.trim()], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        let method = method.ok_or_else(|| format!("Payment method '{}' is not available", p.method))?;
        let reference = clean(&p.reference, 80, "Payment reference")?;
        tendered = tendered.checked_add(p.amount_kobo).ok_or("Payment total is too large")?;
        payments.push((method, p.amount_kobo, reference));
    }
    let change = (tendered - total).max(0);
    let paid = tendered.min(total);
    if paid < total && customer_name.is_empty() {
        return Err("This sale is not fully paid. Add the customer's name so the balance can be tracked.".into());
    }
    // Change comes back out of the last payment lines so method totals stay accurate.
    let mut to_return = change;
    for p in payments.iter_mut().rev() {
        if to_return == 0 { break; }
        let take = to_return.min(p.1);
        p.1 -= take;
        to_return -= take;
    }
    payments.retain(|p| p.1 > 0);

    let prefix: String = db::setting(tx, "receipt_prefix")?.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>().to_uppercase();
    let prefix = if prefix.is_empty() { "RCP".to_string() } else { prefix };
    let next_id: i64 = tx.query_row("SELECT COALESCE(MAX(id),0)+1 FROM receipts", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let receipt_no = format!("{prefix}-{}-{:05}", chrono::Local::now().format("%y%m"), next_id);
    let status = status_for(paid, total);
    let fulfilment = if track_collection { "pending" } else { "none" };

    tx.execute(
        "INSERT INTO receipts(receipt_no,customer_id,customer_name,customer_phone,customer_email,cashier_id,cashier_name,subtotal_kobo,discount_kobo,tax_kobo,total_kobo,amount_paid_kobo,change_kobo,payment_status,fulfilment_status,collection_date,note)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
        params![receipt_no, input.customer_id, customer_name, customer_phone, customer_email, cashier.user_id, cashier.display_name(), subtotal, input.discount_kobo, tax, total, paid, change, status, fulfilment, collection_date, note],
    )
    .map_err(|e| e.to_string())?;
    let receipt_id = tx.last_insert_rowid();
    let who = cashier.display_name();

    for l in &lines {
        tx.execute(
            "INSERT INTO receipt_items(receipt_id,product_id,product_name,product_kind,unit,quantity,unit_price_kobo,unit_cost_kobo,line_total_kobo,stock_deducted,base_quantity,sold_as,unit_id,unit_factor) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![receipt_id, l.pid, l.name, l.kind, l.unit, l.qty, l.price, l.cost, l.total, l.track as i64, l.base_qty, l.sold_as, l.unit_id, l.factor],
        )
        .map_err(|e| e.to_string())?;
        if l.track {
            tx.execute("UPDATE products SET stock_qty=ROUND(stock_qty-?1,6),updated_at=CURRENT_TIMESTAMP WHERE id=?2", params![l.base_qty, l.pid]).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO stock_movements(product_id,movement_type,quantity_delta,unit_cost_kobo,note,receipt_id,user_name) VALUES(?1,'sale',?2,?3,?4,?5,?6)",
                params![l.pid, -l.base_qty, if l.factor > 0.0 { ((l.cost as f64) / l.factor).round() as i64 } else { l.cost }, format!("Sale {receipt_no}"), receipt_id, who],
            )
            .map_err(|e| e.to_string())?;
            inventory::tag_last_movement(tx, &l.unit, l.qty, "sale", &receipt_no)?;
            if l.expiry { inventory::consume_batches(tx, l.pid, l.base_qty)?; }
        }
        // Recipe ingredients come out of kitchen stock. They may go below zero:
        // a meal is never refused because an ingredient count is behind.
        let mut stmt = tx.prepare("SELECT ri.material_id,ri.quantity,m.cost_price_kobo,m.track_expiry FROM recipe_items ri JOIN products m ON m.id=ri.material_id WHERE ri.product_id=?1 AND m.track_stock=1").map_err(|e| e.to_string())?;
        let ingredients = stmt.query_map([l.pid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        drop(stmt);
        for (mid, per_unit, mcost, mexp) in ingredients {
            let used = per_unit * l.base_qty;
            tx.execute("UPDATE products SET stock_qty=ROUND(stock_qty-?1,6),updated_at=CURRENT_TIMESTAMP WHERE id=?2", params![used, mid]).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO stock_movements(product_id,movement_type,quantity_delta,unit_cost_kobo,note,receipt_id,user_name) VALUES(?1,'recipe',?2,?3,?4,?5,?6)",
                params![mid, -used, mcost, format!("Used for {} ({receipt_no})", l.name), receipt_id, who]).map_err(|e| e.to_string())?;
            if mexp == 1 { inventory::consume_batches(tx, mid, used)?; }
        }
    }
    for (method, amount, reference) in &payments {
        tx.execute("INSERT INTO receipt_payments(receipt_id,method,amount_kobo,reference,received_by,shift_id) VALUES(?1,?2,?3,?4,?5,?6)", params![receipt_id, method, amount, reference, who, shift_id]).map_err(|e| e.to_string())?;
    }
    if let Some(hid) = input.held_sale_id { held::close_completed(tx, hid, &receipt_no, cashier)?; }
    load_receipt(tx, receipt_id)
}

pub fn load_receipt(conn: &Connection, receipt_id: i64) -> Result<ReceiptDetail, String> {
    let mut r = conn
        .query_row(
            "SELECT id,receipt_no,customer_id,customer_name,customer_phone,customer_email,cashier_name,subtotal_kobo,discount_kobo,tax_kobo,total_kobo,amount_paid_kobo,change_kobo,
                    payment_status,fulfilment_status,collection_date,note,void_reason,voided_by,datetime(created_at,'localtime'),returned_kobo,refunded_kobo
             FROM receipts WHERE id=?1",
            [receipt_id],
            |r| {
                let total: i64 = r.get(10)?;
                let paid: i64 = r.get(11)?;
                let status: String = r.get(13)?;
                let returned: i64 = r.get(20)?;
                let refunded: i64 = r.get(21)?;
                Ok(ReceiptDetail {
                    id: r.get(0)?, receipt_no: r.get(1)?, customer_id: r.get(2)?, customer_name: r.get(3)?, customer_phone: r.get(4)?, customer_email: r.get(5)?, cashier_name: r.get(6)?,
                    subtotal_kobo: r.get(7)?, discount_kobo: r.get(8)?, tax_kobo: r.get(9)?, total_kobo: total, amount_paid_kobo: paid, change_kobo: r.get(12)?,
                    returned_kobo: returned, refunded_kobo: refunded,
                    balance_kobo: if status == "void" { 0 } else { ((total - returned) - (paid - refunded)).max(0) }, payment_status: status, fulfilment_status: r.get(14)?, collection_date: r.get(15)?,
                    note: r.get(16)?, void_reason: r.get(17)?, voided_by: r.get(18)?, created_at: r.get(19)?, items: vec![], payments: vec![], returns: vec![],
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("Receipt not found")?;
    let mut stmt = conn.prepare("SELECT id,product_name,product_kind,unit,quantity,unit_price_kobo,line_total_kobo,returned_qty,sold_as,product_id FROM receipt_items WHERE receipt_id=?1 ORDER BY id").map_err(|e| e.to_string())?;
    r.items = stmt
        .query_map([receipt_id], |x| Ok(ReceiptLine { id: x.get(0)?, product_name: x.get(1)?, product_kind: x.get(2)?, unit: x.get(3)?, quantity: x.get(4)?, unit_price_kobo: x.get(5)?, line_total_kobo: x.get(6)?, returned_qty: x.get(7)?, sold_as: x.get(8)?, product_id: x.get(9)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT method,amount_kobo,reference,received_by,datetime(created_at,'localtime') FROM receipt_payments WHERE receipt_id=?1 ORDER BY id").map_err(|e| e.to_string())?;
    r.payments = stmt
        .query_map([receipt_id], |x| Ok(ReceiptPayment { method: x.get(0)?, amount_kobo: x.get(1)?, reference: x.get(2)?, received_by: x.get(3)?, created_at: x.get(4)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT return_no,value_kobo,refund_paid_kobo,refund_method,reason,user_name,datetime(created_at,'localtime') FROM returns WHERE receipt_id=?1 ORDER BY id").map_err(|e| e.to_string())?;
    r.returns = stmt
        .query_map([receipt_id], |x| Ok(ReturnInfo { return_no: x.get(0)?, value_kobo: x.get(1)?, refund_paid_kobo: x.get(2)?, refund_method: x.get(3)?, reason: x.get(4)?, user_name: x.get(5)?, created_at: x.get(6)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(r)
}

/// Cashiers may only open receipts they issued.
fn assert_can_view(conn: &Connection, me: &Session, receipt_id: i64) -> Result<(), String> {
    if me.role >= Role::Manager { return Ok(()); }
    let owner: Option<Option<i64>> = conn.query_row("SELECT cashier_id FROM receipts WHERE id=?1", [receipt_id], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    match owner {
        Some(Some(id)) if id == me.user_id => Ok(()),
        Some(_) => Err("You can only open receipts you issued".into()),
        None => Err("Receipt not found".into()),
    }
}

// ------------------------------------------------------------------ commands

#[tauri::command]
pub fn create_receipt(state: tauri::State<'_, AppState>, session_token: String, input: CreateReceiptInput) -> Result<ReceiptDetail, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let mut conn = state.db()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let receipt = create_receipt_tx(&tx, input, &me)?;
    tx.commit().map_err(|e| format!("Could not save the sale: {e}"))?;
    Ok(receipt)
}

#[derive(Deserialize, Default)]
pub struct ReceiptFilter {
    search: Option<String>,
    status: Option<String>,
    fulfilment: Option<String>,
    from: Option<String>,
    to: Option<String>,
    customer_id: Option<i64>,
}

#[tauri::command]
pub fn list_receipts(state: tauri::State<'_, AppState>, session_token: String, filter: Option<ReceiptFilter>) -> Result<Vec<ReceiptSummary>, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let f = filter.unwrap_or_default();
    let conn = state.db()?;
    let term = format!("%{}%", f.search.unwrap_or_default().trim().replace(['%', '_'], ""));
    let only_cashier: Option<i64> = if me.role < Role::Manager { Some(me.user_id) } else { None };
    let mut stmt = conn
        .prepare(
            "SELECT r.id,r.receipt_no,r.customer_name,r.customer_email,r.cashier_name,r.total_kobo,r.amount_paid_kobo,r.returned_kobo,r.refunded_kobo,r.payment_status,r.fulfilment_status,r.collection_date,
                    datetime(r.created_at,'localtime'),(SELECT COUNT(*) FROM receipt_items i WHERE i.receipt_id=r.id)
             FROM receipts r
             WHERE (r.receipt_no LIKE ?1 OR r.customer_name LIKE ?1 OR r.customer_phone LIKE ?1 OR r.customer_email LIKE ?1)
               AND (?2 IS NULL OR r.payment_status=?2 OR (?2='owing' AND r.payment_status IN ('partial','unpaid')) OR (?2='returned' AND r.returned_kobo>0))
               AND (?3 IS NULL OR r.fulfilment_status=?3)
               AND (?4 IS NULL OR date(r.created_at,'localtime')>=?4)
               AND (?5 IS NULL OR date(r.created_at,'localtime')<=?5)
               AND (?6 IS NULL OR r.cashier_id=?6)
               AND (?7 IS NULL OR r.customer_id=?7)
             ORDER BY r.id DESC LIMIT 1000",
        )
        .map_err(|e| e.to_string())?;
    let nz = |s: Option<String>| s.filter(|v| !v.is_empty());
    let rows = stmt
        .query_map(params![term, nz(f.status), nz(f.fulfilment), nz(f.from), nz(f.to), only_cashier, f.customer_id], |r| {
            Ok(ReceiptSummary { id: r.get(0)?, receipt_no: r.get(1)?, customer_name: r.get(2)?, customer_email: r.get(3)?, cashier_name: r.get(4)?, total_kobo: r.get(5)?, amount_paid_kobo: r.get(6)?, returned_kobo: r.get(7)?, refunded_kobo: r.get(8)?, payment_status: r.get(9)?, fulfilment_status: r.get(10)?, collection_date: r.get(11)?, created_at: r.get(12)?, item_count: r.get(13)? })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_receipt(state: tauri::State<'_, AppState>, session_token: String, receipt_id: i64) -> Result<ReceiptDetail, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let conn = state.db()?;
    assert_can_view(&conn, &me, receipt_id)?;
    load_receipt(&conn, receipt_id)
}

pub fn record_payment_tx(tx: &Transaction<'_>, me: &Session, receipt_id: i64, method: &str, amount_kobo: i64, reference: &str) -> Result<ReceiptDetail, String> {
    if amount_kobo <= 0 { return Err("Enter an amount greater than zero".into()); }
    let (total, paid, returned, refunded, status): (i64, i64, i64, i64, String) = tx.query_row("SELECT total_kobo,amount_paid_kobo,returned_kobo,refunded_kobo,payment_status FROM receipts WHERE id=?1", [receipt_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional().map_err(|e| e.to_string())?.ok_or("Receipt not found")?;
    if status == "void" { return Err("This receipt has been voided".into()); }
    let balance = (total - returned) - (paid - refunded);
    if balance <= 0 { return Err("This receipt is already fully paid".into()); }
    if amount_kobo > balance { return Err(format!("Amount is more than the balance of {}", db::format_money(&db::setting(tx, "currency_symbol")?, balance))); }
    let method: String = tx.query_row("SELECT name FROM payment_methods WHERE name=?1 COLLATE NOCASE AND active=1", [method.trim()], |r| r.get(0)).optional().map_err(|e| e.to_string())?.ok_or("Choose an available payment method")?;
    if reference.chars().count() > 80 { return Err("Payment reference is too long".into()); }
    let shift_id = shifts::open_shift_id(tx, me.user_id)?;
    tx.execute("INSERT INTO receipt_payments(receipt_id,method,amount_kobo,reference,received_by,shift_id) VALUES(?1,?2,?3,?4,?5,?6)", params![receipt_id, method, amount_kobo, reference.trim(), me.display_name(), shift_id]).map_err(|e| e.to_string())?;
    let new_paid = paid + amount_kobo;
    tx.execute("UPDATE receipts SET amount_paid_kobo=?1,payment_status=?2 WHERE id=?3", params![new_paid, status_for(new_paid - refunded, total - returned), receipt_id]).map_err(|e| e.to_string())?;
    load_receipt(tx, receipt_id)
}

#[tauri::command]
pub fn record_payment(state: tauri::State<'_, AppState>, session_token: String, receipt_id: i64, method: String, amount_kobo: i64, reference: Option<String>) -> Result<ReceiptDetail, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let mut conn = state.db()?;
    assert_can_view(&conn, &me, receipt_id)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let r = record_payment_tx(&tx, &me, receipt_id, &method, amount_kobo, reference.as_deref().unwrap_or(""))?;
    let no: String = tx.query_row("SELECT receipt_no FROM receipts WHERE id=?1", [receipt_id], |x| x.get(0)).unwrap_or_default();
    activity::log(&tx, Some(&me), "payment", "payment taken", Some(receipt_id), &no,
        &format!("{} by {}{}", activity::money(&tx, amount_kobo), method.trim(), reference.as_deref().filter(|x| !x.trim().is_empty()).map(|x| format!(" · ref {}", x.trim())).unwrap_or_default()), &[]);
    tx.commit().map_err(|e| e.to_string())?;
    Ok(r)
}

pub fn void_receipt_tx(tx: &Transaction<'_>, me: &Session, receipt_id: i64, reason: &str) -> Result<ReceiptDetail, String> {
    let reason = reason.trim();
    if reason.chars().count() < 3 || reason.chars().count() > 200 { return Err("Give a short reason for voiding this receipt".into()); }
    let (no, status, returned): (String, String, i64) = tx.query_row("SELECT receipt_no,payment_status,returned_kobo FROM receipts WHERE id=?1", [receipt_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(|e| e.to_string())?.ok_or("Receipt not found")?;
    if status == "void" { return Err("This receipt is already void".into()); }
    if returned > 0 { return Err("Some items on this receipt were already returned. Return the remaining items instead of voiding.".into()); }
    // Reverse every stock movement the sale made: the items and any recipe ingredients.
    let mut stmt = tx.prepare("SELECT product_id,quantity_delta,unit_cost_kobo FROM stock_movements WHERE receipt_id=?1 AND movement_type IN ('sale','recipe')").map_err(|e| e.to_string())?;
    let moves = stmt.query_map([receipt_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, i64>(2)?))).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    drop(stmt);
    for (pid, delta, cost) in moves {
        let qty = -delta;
        tx.execute("UPDATE products SET stock_qty=ROUND(stock_qty+?1,6),updated_at=CURRENT_TIMESTAMP WHERE id=?2", params![qty, pid]).map_err(|e| e.to_string())?;
        tx.execute("INSERT INTO stock_movements(product_id,movement_type,quantity_delta,unit_cost_kobo,note,receipt_id,user_name) VALUES(?1,'void_reversal',?2,?3,?4,?5,?6)", params![pid, qty, cost, format!("Void {no}: {reason}"), receipt_id, me.display_name()]).map_err(|e| e.to_string())?;
    }
    tx.execute("UPDATE receipts SET payment_status='void',void_reason=?1,voided_by=?2,voided_at=CURRENT_TIMESTAMP WHERE id=?3", params![reason, me.display_name(), receipt_id]).map_err(|e| e.to_string())?;
    load_receipt(tx, receipt_id)
}

#[tauri::command]
pub fn void_receipt(state: tauri::State<'_, AppState>, session_token: String, receipt_id: i64, reason: String) -> Result<ReceiptDetail, String> {
    let me = auth::require(&state, &session_token, Role::Manager)?;
    let mut conn = state.db()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let r = void_receipt_tx(&tx, &me, receipt_id, &reason)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(r)
}

#[tauri::command]
pub fn update_fulfilment(state: tauri::State<'_, AppState>, session_token: String, receipt_id: i64, status: String) -> Result<ReceiptDetail, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    if !["pending", "ready", "collected"].contains(&status.as_str()) { return Err("Status must be pending, ready or collected".into()); }
    let conn = state.db()?;
    assert_can_view(&conn, &me, receipt_id)?;
    let (no, old): (String, String) = conn.query_row("SELECT receipt_no,fulfilment_status FROM receipts WHERE id=?1", [receipt_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or_default();
    let n = conn.execute("UPDATE receipts SET fulfilment_status=?1 WHERE id=?2 AND payment_status<>'void'", params![status, receipt_id]).map_err(|e| e.to_string())?;
    if n == 0 { return Err("Receipt not found or voided".into()); }
    if let Some(c) = activity::change("Pickup status", &old, &status) {
        activity::log(&conn, Some(&me), "pickup", "status changed", Some(receipt_id), &no, &format!("{} → {}", c.from, c.to), &[c]);
    }
    load_receipt(&conn, receipt_id)
}

// ------------------------------------------------------------------ returns

#[derive(Deserialize)]
pub struct ReturnLineInput { pub receipt_item_id: i64, pub quantity: f64 }

#[derive(Deserialize)]
pub struct ReturnInput {
    pub receipt_id: i64,
    pub lines: Vec<ReturnLineInput>,
    pub refund_method: String,
    pub reason: String,
    /// Put returned goods back on the shelf (false for spoilt or damaged goods).
    #[serde(default = "yes")]
    pub restock: bool,
}
fn yes() -> bool { true }

/// Returns part (or all) of a receipt. The value returned comes off what the
/// customer owes first; anything they had already paid beyond the new total
/// is refunded with the chosen method.
pub fn create_return_tx(tx: &Transaction<'_>, me: &Session, input: &ReturnInput) -> Result<ReceiptDetail, String> {
    let reason = input.reason.trim();
    if reason.chars().count() < 3 || reason.chars().count() > 200 { return Err("Give a short reason for the return".into()); }
    if input.lines.is_empty() { return Err("Choose at least one item to return".into()); }
    let (no, status, subtotal, total, paid, returned, refunded): (String, String, i64, i64, i64, i64, i64) = tx
        .query_row("SELECT receipt_no,payment_status,subtotal_kobo,total_kobo,amount_paid_kobo,returned_kobo,refunded_kobo FROM receipts WHERE id=?1", [input.receipt_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
        .optional().map_err(|e| e.to_string())?.ok_or("Receipt not found")?;
    if status == "void" { return Err("This receipt has been voided".into()); }
    // Discount and tax are shared across the lines in proportion to their value.
    let scale = if subtotal > 0 { total as f64 / subtotal as f64 } else { 0.0 };
    let next: i64 = tx.query_row("SELECT COALESCE(MAX(id),0)+1 FROM returns", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let return_no = format!("RTN-{}-{:05}", chrono::Local::now().format("%y%m"), next);
    tx.execute("INSERT INTO returns(return_no,receipt_id,value_kobo,refund_method,reason,shift_id,user_name) VALUES(?1,?2,0,?3,?4,?5,?6)",
        params![return_no, input.receipt_id, input.refund_method.trim(), reason, shifts::open_shift_id(tx, me.user_id)?, me.display_name()]).map_err(|e| e.to_string())?;
    let return_id = tx.last_insert_rowid();
    let mut value: i64 = 0;
    for l in &input.lines {
        if !l.quantity.is_finite() || l.quantity <= 0.0 { continue; }
        let (pid, name, qty, base_qty, line_total, unit_cost, returned_qty, deducted): (Option<i64>, String, f64, f64, i64, i64, f64, i64) = tx
            .query_row("SELECT product_id,product_name,quantity,base_quantity,line_total_kobo,unit_cost_kobo,returned_qty,stock_deducted FROM receipt_items WHERE id=?1 AND receipt_id=?2",
                params![l.receipt_item_id, input.receipt_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))
            .optional().map_err(|e| e.to_string())?.ok_or("One of the lines is not on this receipt")?;
        if l.quantity > qty - returned_qty + 1e-9 {
            return Err(format!("Only {} of {name} can still be returned", db::format_qty(qty - returned_qty)));
        }
        let share = l.quantity / qty;
        let line_value = ((line_total as f64) * share * scale).round() as i64;
        let cost = ((unit_cost as f64) * l.quantity).round() as i64;
        value += line_value;
        tx.execute("UPDATE receipt_items SET returned_qty=returned_qty+?1 WHERE id=?2", params![l.quantity, l.receipt_item_id]).map_err(|e| e.to_string())?;
        let restock = input.restock && deducted == 1 && pid.is_some();
        tx.execute("INSERT INTO return_items(return_id,receipt_item_id,quantity,value_kobo,cost_kobo,restocked) VALUES(?1,?2,?3,?4,?5,?6)", params![return_id, l.receipt_item_id, l.quantity, line_value, cost, restock as i64]).map_err(|e| e.to_string())?;
        if let (true, Some(pid)) = (restock, pid) {
            let base = base_qty * share;
            tx.execute("UPDATE products SET stock_qty=ROUND(stock_qty+?1,6),updated_at=CURRENT_TIMESTAMP WHERE id=?2", params![base, pid]).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO stock_movements(product_id,movement_type,quantity_delta,unit_cost_kobo,note,receipt_id,user_name) VALUES(?1,'return',?2,?3,?4,?5,?6)",
                params![pid, base, if qty > 0.0 { ((unit_cost as f64) / (base_qty / qty)).round() as i64 } else { unit_cost }, format!("{return_no} from {no}: {reason}"), input.receipt_id, me.display_name()]).map_err(|e| e.to_string())?;
        }
    }
    if value == 0 { return Err("Enter a quantity to return".into()); }
    let new_returned = (returned + value).min(total);
    // Money already kept beyond the new total is paid back.
    let refund_due = ((paid - refunded) - (total - new_returned)).max(0);
    if refund_due > 0 {
        let ok: Option<String> = tx.query_row("SELECT name FROM payment_methods WHERE name=?1 COLLATE NOCASE", [input.refund_method.trim()], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        ok.ok_or("Choose how the refund is paid back")?;
    }
    tx.execute("UPDATE returns SET value_kobo=?1,refund_paid_kobo=?2 WHERE id=?3", params![value, refund_due, return_id]).map_err(|e| e.to_string())?;
    let new_refunded = refunded + refund_due;
    tx.execute("UPDATE receipts SET returned_kobo=?1,refunded_kobo=?2,payment_status=?3 WHERE id=?4",
        params![new_returned, new_refunded, status_for(paid - new_refunded, total - new_returned), input.receipt_id]).map_err(|e| e.to_string())?;
    load_receipt(tx, input.receipt_id)
}

#[tauri::command]
pub fn create_return(state: tauri::State<'_, AppState>, session_token: String, input: ReturnInput) -> Result<ReceiptDetail, String> {
    let me = auth::require(&state, &session_token, Role::Manager)?;
    let mut conn = state.db()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let r = create_return_tx(&tx, &me, &input)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(r)
}

// ------------------------------------------------------------------ customers

#[derive(Serialize)]
pub struct Customer {
    id: i64,
    name: String,
    phone: String,
    email: String,
    address: String,
    notes: String,
    receipt_count: i64,
    total_spent_kobo: i64,
    balance_kobo: i64,
}

#[tauri::command]
pub fn list_customers(state: tauri::State<'_, AppState>, session_token: String, search: Option<String>) -> Result<Vec<Customer>, String> {
    auth::require(&state, &session_token, Role::Cashier)?;
    let conn = state.db()?;
    let term = format!("%{}%", search.unwrap_or_default().trim().replace(['%', '_'], ""));
    let sql = format!(
        "SELECT c.id,c.name,c.phone,c.email,c.address,c.notes,
                COUNT(r.id), COALESCE(SUM(r.total_kobo-r.returned_kobo),0), COALESCE(SUM({OWED_SQL}),0)
         FROM customers c LEFT JOIN receipts r ON r.customer_id=c.id AND r.payment_status<>'void'
         WHERE c.name LIKE ?1 OR c.phone LIKE ?1 OR c.email LIKE ?1
         GROUP BY c.id ORDER BY c.name COLLATE NOCASE LIMIT 1000");
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([term], |r| Ok(Customer { id: r.get(0)?, name: r.get(1)?, phone: r.get(2)?, email: r.get(3)?, address: r.get(4)?, notes: r.get(5)?, receipt_count: r.get(6)?, total_spent_kobo: r.get(7)?, balance_kobo: r.get(8)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub struct CustomerInput {
    id: Option<i64>,
    name: String,
    phone: String,
    email: String,
    address: String,
    notes: String,
}

#[tauri::command]
pub fn save_customer(state: tauri::State<'_, AppState>, session_token: String, input: CustomerInput) -> Result<i64, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 120 { return Err("Enter the customer's name (up to 120 characters)".into()); }
    if input.phone.trim().chars().count() > 40 || input.address.chars().count() > 300 || input.notes.chars().count() > 500 { return Err("One of the fields is too long".into()); }
    let email = input.email.trim();
    if !email.is_empty() && !valid_email(email) { return Err("Email address is not valid".into()); }
    let conn = state.db()?;
    let before = input.id.map(|id| activity::snapshot(&conn, CUSTOMER_SNAPSHOT, id)).unwrap_or_default();
    let id = match input.id {
        Some(id) => {
            if me.role < Role::Manager { return Err("Only managers can edit saved customers".into()); }
            conn.execute("UPDATE customers SET name=?1,phone=?2,email=?3,address=?4,notes=?5,updated_at=CURRENT_TIMESTAMP WHERE id=?6", params![name, input.phone.trim(), email, input.address.trim(), input.notes.trim(), id]).map_err(|e| e.to_string())?;
            id
        }
        None => {
            conn.execute("INSERT INTO customers(name,phone,email,address,notes) VALUES(?1,?2,?3,?4,?5)", params![name, input.phone.trim(), email, input.address.trim(), input.notes.trim()]).map_err(|e| e.to_string())?;
            conn.last_insert_rowid()
        }
    };
    activity::log_edit(&conn, &me, "customer", id, name, &before, &activity::snapshot(&conn, CUSTOMER_SNAPSHOT, id));
    Ok(id)
}

const CUSTOMER_SNAPSHOT: &str = "SELECT name AS \"Name\", phone AS \"Phone\", email AS \"Email\", address AS \"Address\", notes AS \"Notes\" FROM customers WHERE id=?1";

#[tauri::command]
pub fn delete_customer(state: tauri::State<'_, AppState>, session_token: String, id: i64) -> Result<(), String> {
    let me = auth::require(&state, &session_token, Role::Manager)?;
    let conn = state.db()?;
    let owing: i64 = conn.query_row(&format!("SELECT COALESCE(SUM({OWED_SQL}),0) FROM receipts r WHERE r.customer_id=?1 AND r.payment_status IN ('partial','unpaid')"), [id], |r| r.get(0)).map_err(|e| e.to_string())?;
    if owing > 0 { return Err("This customer still owes money. Clear the balance before deleting.".into()); }
    // Receipts keep the customer's name and contact details as written at the time of sale.
    let name: String = conn.query_row("SELECT name FROM customers WHERE id=?1", [id], |r| r.get(0)).unwrap_or_default();
    conn.execute("DELETE FROM customers WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    activity::log(&conn, Some(&me), "customer", "deleted", Some(id), &name, "", &[]);
    Ok(())
}

// ------------------------------------------------------------------ statements of account

#[derive(Serialize)]
pub struct StatementLine { date: String, kind: String, reference: String, description: String, debit_kobo: i64, credit_kobo: i64, balance_kobo: i64 }

#[derive(Serialize)]
pub struct Statement { customer_name: String, customer_phone: String, customer_email: String, customer_address: String, from: String, to: String, opening_kobo: i64, closing_kobo: i64, lines: Vec<StatementLine> }

/// A customer's running account: sales add to what they owe; payments and
/// returns reduce it; refunds paid back add to it again.
#[tauri::command]
pub fn customer_statement(state: tauri::State<'_, AppState>, session_token: String, customer_id: i64, from: String, to: String) -> Result<Statement, String> {
    auth::require(&state, &session_token, Role::Cashier)?;
    let valid = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok();
    if !valid(&from) || !valid(&to) || from > to { return Err("Choose a valid date range".into()); }
    let conn = state.db()?;
    let (name, phone, email, address): (String, String, String, String) = conn.query_row("SELECT name,phone,email,address FROM customers WHERE id=?1", [customer_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional().map_err(|e| e.to_string())?.ok_or("Customer not found")?;
    // (local datetime, kind, reference, description, debit, credit)
    let sql = "
        SELECT datetime(r.created_at,'localtime'),'Sale',r.receipt_no,(SELECT COUNT(*) FROM receipt_items i WHERE i.receipt_id=r.id)||' item(s)',r.total_kobo,0 FROM receipts r WHERE r.customer_id=?1 AND r.payment_status<>'void'
        UNION ALL
        SELECT datetime(p.created_at,'localtime'),'Payment',r.receipt_no,p.method||CASE WHEN p.reference<>'' THEN ' ('||p.reference||')' ELSE '' END,0,p.amount_kobo FROM receipt_payments p JOIN receipts r ON r.id=p.receipt_id WHERE r.customer_id=?1 AND r.payment_status<>'void'
        UNION ALL
        SELECT datetime(t.created_at,'localtime'),'Return',t.return_no,'Returned goods from '||r.receipt_no,0,t.value_kobo FROM returns t JOIN receipts r ON r.id=t.receipt_id WHERE r.customer_id=?1
        UNION ALL
        SELECT datetime(t.created_at,'localtime'),'Refund',t.return_no,'Refund paid by '||t.refund_method,t.refund_paid_kobo,0 FROM returns t JOIN receipts r ON r.id=t.receipt_id WHERE r.customer_id=?1 AND t.refund_paid_kobo>0
        ORDER BY 1";
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let all = stmt.query_map([customer_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?)))
        .map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let mut balance = 0i64;
    let mut opening = 0i64;
    let mut lines = Vec::new();
    for (date, kind, reference, description, debit, credit) in all {
        let day = &date[..10.min(date.len())];
        balance += debit - credit;
        if day < from.as_str() { opening = balance; continue; }
        if day > to.as_str() { break; }
        lines.push(StatementLine { date, kind, reference, description, debit_kobo: debit, credit_kobo: credit, balance_kobo: balance });
    }
    let closing = lines.last().map(|l| l.balance_kobo).unwrap_or(opening);
    Ok(Statement { customer_name: name, customer_phone: phone, customer_email: email, customer_address: address, from, to, opening_kobo: opening, closing_kobo: closing, lines })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn cashier() -> Session { Session { user_id: 1, username: "c".into(), full_name: "Cashier".into(), role: Role::Cashier, last_seen: Instant::now() } }
    fn manager() -> Session { Session { role: Role::Manager, ..cashier() } }

    fn setup() -> Connection {
        let conn = db::test_conn();
        conn.execute("INSERT INTO users(username,password_hash,role) VALUES('c','x','cashier')", []).unwrap();
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty) VALUES('A','Rice','product','plate',150000,70000,1,10)", []).unwrap();
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,track_stock) VALUES('S','Shirt wash','service','piece',70000,0)", []).unwrap();
        conn.execute("INSERT INTO products(sku,name,kind,unit,cost_price_kobo,track_stock,stock_qty) VALUES('M','Detergent','material','bag',100,1,5)", []).unwrap();
        conn
    }

    fn sale(items: Vec<(i64, f64)>, pays: Vec<(&str, i64)>, name: &str) -> CreateReceiptInput {
        CreateReceiptInput {
            customer_id: None, customer_name: Some(name.into()), customer_phone: None, customer_email: None, discount_kobo: 0, note: None, collection_date: None,
            items: items.into_iter().map(|(p, q)| SaleItemInput { product_id: p, quantity: q, unit_price_kobo: None, sell_as: None, unit_id: None }).collect(),
            payments: pays.into_iter().map(|(m, a)| PaymentInput { method: m.into(), amount_kobo: a, reference: None }).collect(),
            held_sale_id: None,
        }
    }

    fn stock(conn: &Connection, id: i64) -> f64 { conn.query_row("SELECT stock_qty FROM products WHERE id=?1", [id], |x| x.get(0)).unwrap() }

    #[test]
    fn cash_sale_gives_change_and_deducts_stock_only_for_tracked_items() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        let r = create_receipt_tx(&tx, sale(vec![(1, 2.0), (2, 1.0)], vec![("cash", 400000)], ""), &cashier()).unwrap();
        tx.commit().unwrap();
        assert_eq!(r.total_kobo, 370000);
        assert_eq!(r.change_kobo, 30000);
        assert_eq!(r.payment_status, "paid");
        assert_eq!(r.payments[0].amount_kobo, 370000);
        assert_eq!(stock(&conn, 1), 8.0);
    }

    #[test]
    fn credit_sale_needs_customer_and_can_be_settled() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        assert!(create_receipt_tx(&tx, sale(vec![(1, 1.0)], vec![], ""), &cashier()).is_err());
        let r = create_receipt_tx(&tx, sale(vec![(1, 1.0)], vec![("Bank transfer", 50000)], "Chief Okon"), &cashier()).unwrap();
        assert_eq!(r.payment_status, "partial");
        assert_eq!(r.balance_kobo, 100000);
        assert!(record_payment_tx(&tx, &cashier(), r.id, "Cash", 200000, "").is_err());
        let r = record_payment_tx(&tx, &cashier(), r.id, "Cash", 100000, "").unwrap();
        assert_eq!(r.payment_status, "paid");
    }

    #[test]
    fn materials_cannot_be_sold_and_stock_is_enforced() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        assert!(create_receipt_tx(&tx, sale(vec![(3, 1.0)], vec![("Cash", 100)], ""), &cashier()).is_err());
        assert!(create_receipt_tx(&tx, sale(vec![(1, 6.0), (1, 6.0)], vec![("Cash", 2_000_000)], ""), &cashier()).is_err());
    }

    #[test]
    fn price_override_blocked_for_cashier_unless_enabled() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        let mut input = sale(vec![(1, 1.0)], vec![("Cash", 100000)], "");
        input.items[0].unit_price_kobo = Some(100000);
        assert!(create_receipt_tx(&tx, input, &cashier()).is_err());
        db::set_setting(&tx, "allow_price_override", "1").unwrap();
        let mut input = sale(vec![(1, 1.0)], vec![("Cash", 100000)], "");
        input.items[0].unit_price_kobo = Some(100000);
        assert_eq!(create_receipt_tx(&tx, input, &cashier()).unwrap().total_kobo, 100000);
    }

    #[test]
    fn tax_is_applied_after_discount() {
        let mut conn = setup();
        db::set_setting(&conn, "tax_enabled", "1").unwrap();
        let tx = conn.transaction().unwrap();
        let mut input = sale(vec![(1, 2.0)], vec![("Cash", 400000)], "");
        input.discount_kobo = 100000;
        let r = create_receipt_tx(&tx, input, &cashier()).unwrap();
        assert_eq!(r.tax_kobo, 15000);
        assert_eq!(r.total_kobo, 215000);
    }

    #[test]
    fn void_restocks_items_and_ingredients() {
        let mut conn = setup();
        conn.execute("INSERT INTO recipe_items(product_id,material_id,quantity) VALUES(1,3,0.5)", []).unwrap();
        let tx = conn.transaction().unwrap();
        let r = create_receipt_tx(&tx, sale(vec![(1, 3.0)], vec![("Cash", 450000)], ""), &cashier()).unwrap();
        assert_eq!(stock(&tx, 3), 3.5);
        let v = void_receipt_tx(&tx, &manager(), r.id, "Customer returned").unwrap();
        assert_eq!(v.payment_status, "void");
        assert_eq!(stock(&tx, 1), 10.0);
        assert_eq!(stock(&tx, 3), 5.0);
        assert!(void_receipt_tx(&tx, &manager(), r.id, "again").is_err());
    }

    #[test]
    fn packs_and_wholesale_prices() {
        let mut conn = setup();
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty,pack_unit,pack_size,pack_price_kobo,wholesale_price_kobo,wholesale_min_qty) VALUES('N','Noodles','product','piece',30000,24000,1,100,'carton',40,1150000,28000,10)", []).unwrap();
        let tx = conn.transaction().unwrap();
        let mut input = sale(vec![(4, 2.0)], vec![("Cash", 2_300_000)], "");
        input.items[0].sell_as = Some("pack".into());
        let r = create_receipt_tx(&tx, input, &cashier()).unwrap();
        assert_eq!(r.total_kobo, 2_300_000);
        assert_eq!(r.items[0].unit, "carton");
        assert_eq!(stock(&tx, 4), 20.0);
        let r = create_receipt_tx(&tx, sale(vec![(4, 10.0)], vec![("Cash", 280000)], ""), &cashier()).unwrap();
        assert_eq!(r.total_kobo, 280000);
    }

    #[test]
    fn partial_return_refunds_and_restocks() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        let r = create_receipt_tx(&tx, sale(vec![(1, 4.0)], vec![("Cash", 600000)], ""), &cashier()).unwrap();
        let item = r.items[0].id;
        let ret = |q: f64| ReturnInput { receipt_id: r.id, lines: vec![ReturnLineInput { receipt_item_id: item, quantity: q }], refund_method: "Cash".into(), reason: "Wrong order".into(), restock: true };
        let after = create_return_tx(&tx, &manager(), &ret(1.0)).unwrap();
        assert_eq!(after.returned_kobo, 150000);
        assert_eq!(after.refunded_kobo, 150000);
        assert_eq!(after.payment_status, "paid");
        assert_eq!(stock(&tx, 1), 7.0);
        assert!(create_return_tx(&tx, &manager(), &ret(4.0)).is_err());
        assert!(void_receipt_tx(&tx, &manager(), r.id, "mistake").is_err());
    }

    #[test]
    fn return_on_credit_sale_reduces_debt_before_refunding() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        let r = create_receipt_tx(&tx, sale(vec![(1, 2.0)], vec![("Cash", 100000)], "Mama Ngozi"), &cashier()).unwrap();
        assert_eq!(r.balance_kobo, 200000);
        let after = create_return_tx(&tx, &manager(), &ReturnInput { receipt_id: r.id, lines: vec![ReturnLineInput { receipt_item_id: r.items[0].id, quantity: 1.0 }], refund_method: "Cash".into(), reason: "Spoilt".into(), restock: false }).unwrap();
        assert_eq!(after.refunded_kobo, 0);
        assert_eq!(after.balance_kobo, 50000);
        assert_eq!(stock(&tx, 1), 8.0);
    }

    #[test]
    fn require_shift_blocks_selling_until_opened() {
        let mut conn = setup();
        db::set_setting(&conn, "require_shift", "1").unwrap();
        let tx = conn.transaction().unwrap();
        assert!(create_receipt_tx(&tx, sale(vec![(2, 1.0)], vec![("Cash", 70000)], ""), &cashier()).is_err());
        tx.execute("INSERT INTO shifts(user_id,user_name,opening_float_kobo) VALUES(1,'Cashier',500000)", []).unwrap();
        create_receipt_tx(&tx, sale(vec![(2, 1.0)], vec![("Cash", 100000)], ""), &cashier()).unwrap();
        let rep = shifts::report(&tx, 1).unwrap();
        assert_eq!(rep.expected_cash_kobo_for_test(), 570000);
    }

    // ---------------------------------------------------------------- v3.6 selling units

    fn unit_item(conn: &Connection, sku: &str, name: &str, base: &str, base_price: i64, stock: f64, units_: &[(&str, f64, i64)]) -> (i64, Vec<units::ProductUnit>) {
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty) VALUES(?1,?2,'product',?3,?4,100,1,?5)", params![sku, name, base, base_price, stock]).unwrap();
        let id = conn.last_insert_rowid();
        let list: Vec<units::ProductUnit> = units_.iter().enumerate().map(|(i, (n, f, p))| units::ProductUnit { id: None, name: (*n).into(), factor: *f, price_kobo: *p, wholesale_price_kobo: 0, wholesale_min_qty: 0.0, barcode: String::new(), is_purchase: i == 0 }).collect();
        units::save_units(conn, id, base, &list).unwrap();
        (id, units::units_of(conn, id).unwrap())
    }
    fn uid(us: &[units::ProductUnit], name: &str) -> Option<i64> { us.iter().find(|u| u.name == name).and_then(|u| u.id) }
    fn sell(conn: &mut Connection, pid: i64, unit: Option<i64>, q: f64) -> ReceiptDetail {
        let mut input = sale(vec![(pid, q)], vec![("Cash", 100_000_000)], "");
        input.items[0].unit_id = unit;
        let tx = conn.transaction().unwrap();
        let r = create_receipt_tx(&tx, input, &cashier()).unwrap();
        tx.commit().unwrap();
        r
    }

    #[test]
    fn rice_sales_deduct_exact_cups_per_brand() {
        let mut conn = setup();
        let rice = units::rice_units();
        let spec: Vec<(&str, f64, i64)> = rice.iter().map(|u| (u.name.as_str(), u.factor, 1000)).collect();
        let (ofada, ou) = unit_item(&conn, "OF", "Ofada Rice", "cup", 30000, 500.0 * 228.0, &spec);
        let (abak, _) = unit_item(&conn, "AB", "Abakaliki Rice", "cup", 30000, 228.0, &spec);
        assert_eq!(stock(&conn, ofada), 114_000.0);
        sell(&mut conn, ofada, None, 1.0);
        assert_eq!(stock(&conn, ofada), 113_999.0);
        assert_eq!(units::mixed_label(stock(&conn, ofada), "cup", &ou), "499 bags, 227 cups");
        sell(&mut conn, ofada, uid(&ou, "half custard"), 1.0);
        assert_eq!(stock(&conn, ofada), 113_989.5);
        sell(&mut conn, ofada, uid(&ou, "quarter bag"), 1.0);
        assert_eq!(stock(&conn, ofada), 113_932.5);
        sell(&mut conn, ofada, uid(&ou, "half bag"), 1.0);
        assert_eq!(stock(&conn, ofada), 113_818.5);
        sell(&mut conn, ofada, uid(&ou, "custard"), 2.0);
        assert_eq!(stock(&conn, ofada), 113_780.5);
        let r = sell(&mut conn, ofada, uid(&ou, "bag"), 1.0);
        assert_eq!(stock(&conn, ofada), 113_552.5);
        // The receipt shows the unit sold and keeps the conversion used.
        assert_eq!(r.items[0].unit, "bag");
        let factor: f64 = conn.query_row("SELECT unit_factor FROM receipt_items WHERE receipt_id=?1", [r.id], |x| x.get(0)).unwrap();
        assert_eq!(factor, 228.0);
        // Another brand is untouched.
        assert_eq!(stock(&conn, abak), 228.0);
        // 20 half custards in a row stay exact.
        for _ in 0..20 { sell(&mut conn, ofada, uid(&ou, "half custard"), 1.0); }
        assert_eq!(stock(&conn, ofada), 113_362.5);
        // The ledger records the unit and quantity as sold.
        let (label, q, base): (String, f64, f64) = conn.query_row("SELECT unit_label,unit_qty,quantity_delta FROM stock_movements WHERE product_id=?1 ORDER BY id DESC LIMIT 1", [ofada], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?))).unwrap();
        assert_eq!((label.as_str(), q, base), ("half custard", 1.0, -9.5));
    }

    #[test]
    fn cartons_half_cartons_and_pieces_share_one_stock() {
        let mut conn = setup();
        type Case<'a> = (&'a str, &'a str, &'a str, f64, Vec<(&'a str, f64, i64)>);
        let cases: [Case; 4] = [
            ("IN", "Indomie", "packet", 800.0, vec![("carton", 40.0, 1_150_000), ("half carton", 20.0, 590_000), ("quarter carton", 10.0, 300_000)]),
            ("PO", "Power Oil 1L", "bottle", 120.0, vec![("carton", 12.0, 2_900_000), ("half carton", 6.0, 1_480_000)]),
            ("BI", "Cabin Biscuit", "piece", 480.0, vec![("carton", 48.0, 960_000), ("roll", 8.0, 170_000)]),
            ("CU", "Custom Sachet Water", "sachet", 400.0, vec![("bag", 20.0, 30_000), ("half bag", 10.0, 16_000)]),
        ];
        for (sku, name, base, start, us) in cases {
            let (id, units_) = unit_item(&conn, sku, name, base, 3000, start, &us);
            let mut expected = start;
            for (u, f, price) in &us {
                let r = sell(&mut conn, id, uid(&units_, u), 1.0);
                expected -= f;
                assert_eq!(stock(&conn, id), expected, "{name} {u}");
                assert_eq!(r.items[0].unit_price_kobo, *price, "{name} {u} has its own price");
            }
            sell(&mut conn, id, None, 1.0);
            assert_eq!(stock(&conn, id), expected - 1.0, "{name} {base}");
        }
    }

    #[test]
    fn not_enough_stock_shows_a_mixed_count() {
        let mut conn = setup();
        let (id, us) = unit_item(&conn, "IN", "Indomie", "packet", 3000, 50.0, &[("carton", 40.0, 1_150_000)]);
        let mut input = sale(vec![(id, 2.0)], vec![("Cash", 10_000_000)], "");
        input.items[0].unit_id = uid(&us, "carton");
        let tx = conn.transaction().unwrap();
        let e = create_receipt_tx(&tx, input, &cashier()).err().unwrap();
        assert!(e.contains("1 carton, 10 packets"), "{e}");
    }

    #[test]
    fn held_receipt_completion_respects_the_protected_quantity() {
        let mut conn = setup();
        let (id, us) = unit_item(&conn, "IN", "Indomie", "packet", 3000, 800.0, &[("carton", 40.0, 1_150_000)]);
        let carton = uid(&us, "carton");
        let cart = serde_json::json!({"lines":[{"product_id": id, "qty": 3, "unitId": carton}]});
        conn.execute("INSERT INTO held_sales(label,item_count,total_kobo,cart_json,baseline_json,user_name) VALUES('T',3,0,?1,'','c')", [cart.to_string()]).unwrap();
        let held = conn.last_insert_rowid();
        held::upgrade_baselines(&conn).unwrap();
        // 2 cartons: below the 3 cartons held.
        let mut input = sale(vec![(id, 2.0)], vec![("Cash", 10_000_000)], "");
        input.items[0].unit_id = carton;
        input.held_sale_id = Some(held);
        { let tx = conn.transaction().unwrap(); let e = create_receipt_tx(&tx, input, &cashier()).err().unwrap(); assert!(e.starts_with("HELD_PROTECTED:"), "{e}"); }
        assert_eq!(stock(&conn, id), 800.0);
        // 120 packets = 3 cartons: allowed; the held receipt is closed and logged.
        let mut input = sale(vec![(id, 120.0)], vec![("Cash", 10_000_000)], "");
        input.held_sale_id = Some(held);
        let tx = conn.transaction().unwrap();
        let r = create_receipt_tx(&tx, input, &cashier()).unwrap();
        tx.commit().unwrap();
        assert_eq!(stock(&conn, id), 680.0);
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM held_sales", [], |x| x.get(0)).unwrap();
        assert_eq!(left, 0);
        let no: String = conn.query_row("SELECT receipt_no FROM held_sale_audit WHERE action='completed'", [], |x| x.get(0)).unwrap();
        assert_eq!(no, r.receipt_no);
    }

    #[test]
    fn email_validation() {
        assert!(valid_email("ada@example.com"));
        assert!(!valid_email("ada@example"));
        assert!(!valid_email("a da@example.com"));
    }
}
