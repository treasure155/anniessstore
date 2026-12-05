//! Selling units. Every item keeps its stock in one base unit (`products.unit`,
//! e.g. packet, bottle, cup). Extra units say how many base units they hold:
//! a carton of Indomie = 40 packets, a bag of rice = 228 cups, a half custard
//! = 9.5 cups. Sales, deliveries and stock changes are converted to the base
//! unit before the stock count changes, so all units share one stock balance.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_UNITS: usize = 20;

/// Quantities are kept to 6 decimal places, so repeated sales of 9.5 cups or
/// 0.25 kg never drift (no 0.30000000000000004).
pub fn q6(x: f64) -> f64 { (x * 1_000_000.0).round() / 1_000_000.0 }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProductUnit {
    #[serde(default)] pub id: Option<i64>,
    pub name: String,
    /// Base units in one of this unit.
    pub factor: f64,
    /// 0 means base price × factor.
    #[serde(default)] pub price_kobo: i64,
    #[serde(default)] pub wholesale_price_kobo: i64,
    #[serde(default)] pub wholesale_min_qty: f64,
    #[serde(default)] pub barcode: String,
    /// The unit stock is normally bought in (carton, bag).
    #[serde(default)] pub is_purchase: bool,
}

/// What one line is sold, bought or counted in.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitInfo {
    pub unit_id: Option<i64>,
    pub name: String,
    pub factor: f64,
    pub price_kobo: i64,
    pub wholesale_price_kobo: i64,
    pub wholesale_min_qty: f64,
}

impl UnitInfo {
    /// List price for `qty` of this unit (wholesale once the threshold is reached).
    pub fn list_price(&self, qty: f64) -> i64 {
        if self.wholesale_price_kobo > 0 && self.wholesale_min_qty > 0.0 && qty + 1e-9 >= self.wholesale_min_qty { self.wholesale_price_kobo } else { self.price_kobo }
    }
    pub fn sold_as(&self) -> String { self.unit_id.map(|id| format!("unit:{id}")).unwrap_or_default() }
}

/// Finds the unit for a line. `unit_id` wins; `legacy_pack` is the old
/// "sell by the carton" switch from 2.x–3.5 (now the purchase unit).
pub fn resolve(conn: &Connection, product_id: i64, unit_id: Option<i64>, legacy_pack: bool) -> Result<UnitInfo, String> {
    let (name, base_unit, base_price, w_price, w_min): (String, String, i64, i64, f64) = conn
        .query_row("SELECT name,unit,selling_price_kobo,wholesale_price_kobo,wholesale_min_qty FROM products WHERE id=?1", [product_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .optional().map_err(|e| e.to_string())?
        .ok_or("One of the items no longer exists. Refresh and try again.")?;
    type Row = (i64, String, f64, i64, i64, f64);
    let pick = |sql: &str, arg: i64| -> Result<Option<Row>, String> {
        conn.query_row(sql, params![product_id, arg], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).optional().map_err(|e| e.to_string())
    };
    let row = match unit_id {
        Some(uid) => Some(pick("SELECT id,name,factor,price_kobo,wholesale_price_kobo,wholesale_min_qty FROM product_units WHERE product_id=?1 AND id=?2 AND active=1", uid)?
            .ok_or_else(|| format!("That selling unit of {name} was removed. Choose the unit again."))?),
        None if legacy_pack => match pick("SELECT id,name,factor,price_kobo,wholesale_price_kobo,wholesale_min_qty FROM product_units WHERE product_id=?1 AND active=1 AND factor>?2 ORDER BY is_purchase DESC, factor DESC LIMIT 1", 1)? {
            Some(r) => Some(r),
            // An item whose pack was written straight into the old columns.
            None => {
                let (pu, ps, pp): (String, f64, i64) = conn.query_row("SELECT pack_unit,pack_size,pack_price_kobo FROM products WHERE id=?1", [product_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(|e| e.to_string())?;
                if pu.is_empty() || ps <= 1.0 { return Err(format!("{name} is not set up to sell by the pack")); }
                return Ok(UnitInfo { unit_id: None, name: pu, factor: ps, price_kobo: if pp > 0 { pp } else { ((base_price as f64) * ps).round() as i64 }, wholesale_price_kobo: 0, wholesale_min_qty: 0.0 });
            }
        },
        None => None,
    };
    Ok(match row {
        Some((id, uname, factor, price, wp, wm)) => UnitInfo {
            unit_id: Some(id), name: uname, factor,
            price_kobo: if price > 0 { price } else { ((base_price as f64) * factor).round() as i64 },
            wholesale_price_kobo: wp, wholesale_min_qty: wm,
        },
        None => UnitInfo { unit_id: None, name: base_unit, factor: 1.0, price_kobo: base_price, wholesale_price_kobo: w_price, wholesale_min_qty: w_min },
    })
}

/// Units of every item, for the item list.
pub fn all_units(conn: &Connection) -> Result<HashMap<i64, Vec<ProductUnit>>, String> {
    let mut stmt = conn.prepare("SELECT product_id,id,name,factor,price_kobo,wholesale_price_kobo,wholesale_min_qty,barcode,is_purchase FROM product_units WHERE active=1 ORDER BY product_id, factor DESC, sort_order, id").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, ProductUnit {
        id: Some(r.get(1)?), name: r.get(2)?, factor: r.get(3)?, price_kobo: r.get(4)?, wholesale_price_kobo: r.get(5)?, wholesale_min_qty: r.get(6)?, barcode: r.get(7)?, is_purchase: r.get::<_, i64>(8)? == 1,
    }))).map_err(|e| e.to_string())?;
    let mut out: HashMap<i64, Vec<ProductUnit>> = HashMap::new();
    for row in rows { let (pid, u) = row.map_err(|e| e.to_string())?; out.entry(pid).or_default().push(u); }
    Ok(out)
}

pub fn units_of(conn: &Connection, product_id: i64) -> Result<Vec<ProductUnit>, String> {
    Ok(all_units(conn)?.remove(&product_id).unwrap_or_default())
}

fn norm(s: &str) -> String { s.trim().to_lowercase() }

/// Saves an item's extra units. Units left out are switched off (never deleted:
/// old receipts keep the name and conversion they were sold with).
pub fn save_units(conn: &Connection, product_id: i64, base_unit: &str, units: &[ProductUnit]) -> Result<(), String> {
    if units.len() > MAX_UNITS { return Err(format!("An item can have at most {MAX_UNITS} selling units")); }
    let mut seen: Vec<String> = vec![norm(base_unit)];
    let mut purchase_count = 0;
    for u in units {
        let name = u.name.trim();
        if name.is_empty() { return Err("Every selling unit needs a name, e.g. carton, half bag, cup".into()); }
        if name.chars().count() > 24 { return Err(format!("Unit name “{name}” is too long (24 characters at most)")); }
        if seen.contains(&norm(name)) { return Err(format!("The unit “{name}” is listed twice. Each unit needs its own name.")); }
        seen.push(norm(name));
        if !u.factor.is_finite() || u.factor <= 0.0 || u.factor > 10_000_000.0 { return Err(format!("Enter how many {base_unit} are in one {name} (more than 0)")); }
        if (q6(u.factor) - 1.0).abs() < 1e-9 && norm(name) == norm(base_unit) { return Err(format!("{name} is already the base unit")); }
        if u.price_kobo < 0 || u.wholesale_price_kobo < 0 || !u.wholesale_min_qty.is_finite() || u.wholesale_min_qty < 0.0 { return Err("Unit prices must be zero or more".into()); }
        if u.wholesale_price_kobo > 0 && u.wholesale_min_qty <= 0.0 { return Err(format!("Enter from how many {name} the wholesale price applies")); }
        if u.barcode.trim().len() > 64 { return Err("A unit barcode is too long".into()); }
        if u.is_purchase { purchase_count += 1; }
    }
    if purchase_count > 1 { return Err("Choose only one unit that stock is bought in".into()); }
    // Barcodes must point to exactly one item and unit.
    for u in units.iter().filter(|u| !u.barcode.trim().is_empty()) {
        let code = u.barcode.trim();
        let clash: Option<String> = conn.query_row(
            "SELECT name FROM products WHERE barcode=?1 AND barcode<>'' AND id<>?2
             UNION ALL SELECT p.name FROM product_units pu JOIN products p ON p.id=pu.product_id WHERE pu.barcode=?1 AND pu.active=1 AND NOT (pu.product_id=?2 AND pu.id=COALESCE(?3,-1)) LIMIT 1",
            params![code, product_id, u.id], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        if let Some(other) = clash { return Err(format!("Barcode {code} is already used by {other}")); }
    }
    if units.iter().filter(|u| !u.barcode.trim().is_empty()).map(|u| u.barcode.trim()).collect::<std::collections::HashSet<_>>().len()
        != units.iter().filter(|u| !u.barcode.trim().is_empty()).count() { return Err("Two units have the same barcode".into()); }

    let keep: Vec<i64> = units.iter().filter_map(|u| u.id).collect();
    let mut stmt = conn.prepare("SELECT id FROM product_units WHERE product_id=?1 AND active=1").map_err(|e| e.to_string())?;
    let existing: Vec<i64> = stmt.query_map([product_id], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    drop(stmt);
    for id in existing.iter().filter(|id| !keep.contains(id)) {
        conn.execute("UPDATE product_units SET active=0,updated_at=CURRENT_TIMESTAMP WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    }
    for (i, u) in units.iter().enumerate() {
        let fields = params![u.name.trim(), q6(u.factor), u.price_kobo, u.wholesale_price_kobo, q6(u.wholesale_min_qty), u.barcode.trim(), u.is_purchase as i64, i as i64, product_id];
        match u.id.filter(|id| existing.contains(id)) {
            // A changed conversion is a new unit version: history keeps the old factor on each line.
            Some(id) => { conn.execute("UPDATE product_units SET name=?1,factor=?2,price_kobo=?3,wholesale_price_kobo=?4,wholesale_min_qty=?5,barcode=?6,is_purchase=?7,sort_order=?8,updated_at=CURRENT_TIMESTAMP WHERE id=?10 AND product_id=?9",
                params![u.name.trim(), q6(u.factor), u.price_kobo, u.wholesale_price_kobo, q6(u.wholesale_min_qty), u.barcode.trim(), u.is_purchase as i64, i as i64, product_id, id]).map_err(|e| e.to_string())?; }
            None => { conn.execute("INSERT INTO product_units(name,factor,price_kobo,wholesale_price_kobo,wholesale_min_qty,barcode,is_purchase,sort_order,product_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", fields).map_err(|e| e.to_string())?; }
        }
    }
    sync_pack_columns(conn, product_id)
}

/// The 2.x pack columns mirror the purchase unit (or the largest unit), so
/// older screens, labels and reports keep working.
pub fn sync_pack_columns(conn: &Connection, product_id: i64) -> Result<(), String> {
    let pack: Option<(String, f64, i64)> = conn.query_row(
        "SELECT name,factor,price_kobo FROM product_units WHERE product_id=?1 AND active=1 AND factor>1 ORDER BY is_purchase DESC, factor DESC, id LIMIT 1",
        [product_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(|e| e.to_string())?;
    let (unit, size, price) = pack.unwrap_or((String::new(), 0.0, 0));
    conn.execute("UPDATE products SET pack_unit=?1,pack_size=?2,pack_price_kobo=?3 WHERE id=?4", params![unit, size, price, product_id]).map_err(|e| e.to_string())?;
    Ok(())
}

/// For callers that still send only the old pack fields (templates, older
/// clients): the pack becomes the purchase unit.
pub fn units_from_pack(conn: &Connection, product_id: i64, pack_unit: &str, pack_size: f64, pack_price: i64) -> Result<(), String> {
    let mut units = units_of(conn, product_id)?;
    let pack_name = pack_unit.trim();
    if pack_name.is_empty() || pack_size <= 1.0 {
        units.retain(|u| !u.is_purchase);
    } else if let Some(u) = units.iter_mut().find(|u| u.is_purchase || norm(&u.name) == norm(pack_name)) {
        u.name = pack_name.into(); u.factor = pack_size; u.price_kobo = pack_price; u.is_purchase = true;
    } else {
        units.push(ProductUnit { id: None, name: pack_name.into(), factor: pack_size, price_kobo: pack_price, wholesale_price_kobo: 0, wholesale_min_qty: 0.0, barcode: String::new(), is_purchase: true });
    }
    let base: String = conn.query_row("SELECT unit FROM products WHERE id=?1", [product_id], |r| r.get(0)).map_err(|e| e.to_string())?;
    save_units(conn, product_id, &base, &units)
}

/// "2 bags", "1 bag", "9.5 cups".
/// "half carton" = carton ÷ 2, "quarter bag" = bag ÷ 4, "half roll" = roll ÷ 2,
/// once the carton, bag or roll size is known. `size_of` looks the bigger unit up.
pub fn derived_factor(name: &str, size_of: impl Fn(&str) -> Option<f64>) -> Option<f64> {
    let n = name.trim().to_lowercase();
    let (rest, div) = match (n.strip_prefix("half "), n.strip_prefix("quarter ")) { (Some(r), _) => (r, 2.0), (_, Some(r)) => (r, 4.0), _ => return None };
    size_of(rest.trim()).filter(|v| *v > 0.0).map(|v| q6(v / div))
}

pub fn plural(n: f64, name: &str) -> String {
    let fmt = crate::db::format_qty;
    if ((n.abs()) - 1.0).abs() < 1e-9 || name.is_empty() { format!("{} {}", fmt(n), name) } else { format!("{} {}", fmt(n), plural_name(name)) }
}

/// bag → bags, box → boxes, loaf → loaves (same rules as the screen).
pub fn plural_name(name: &str) -> String {
    let (head, last) = match name.rsplit_once(' ') { Some((h, l)) => (format!("{h} "), l), None => (String::new(), name) };
    let lower = last.to_lowercase();
    let irregular = [("loaf", "loaves"), ("half", "halves"), ("knife", "knives"), ("leaf", "leaves"), ("shelf", "shelves"), ("person", "people")];
    let p = if lower.ends_with('s') || last.chars().any(|c| c.is_ascii_digit()) || ["ml", "cl", "g", "kg", "l"].contains(&lower.as_str()) { last.to_string() }
        else if let Some((_, pl)) = irregular.iter().find(|(s, _)| *s == lower) { pl.to_string() }
        else if ["x", "z", "ch", "sh"].iter().any(|e| lower.ends_with(e)) { format!("{last}es") }
        else if lower.ends_with('y') && !lower.ends_with("ay") && !lower.ends_with("ey") && !lower.ends_with("oy") && !lower.ends_with("uy") { format!("{}ies", &last[..last.len() - 1]) }
        else { format!("{last}s") };
    format!("{head}{p}")
}

/// "499 bags, 227 cups": stock shown in the biggest unit plus what is left in
/// base units. Fractions of a base unit are kept (9.5 cups stays 9.5).
pub fn mixed_label(base_qty: f64, base_unit: &str, units: &[ProductUnit]) -> String {
    let big = units.iter().filter(|u| u.factor > 1.0).max_by(|a, b| (a.is_purchase, a.factor).partial_cmp(&(b.is_purchase, b.factor)).unwrap_or(std::cmp::Ordering::Equal));
    match big {
        Some(u) if base_qty.abs() + 1e-9 >= u.factor => {
            let neg = base_qty < 0.0;
            let abs = q6(base_qty.abs());
            let whole = (abs / u.factor + 1e-9).floor();
            let rest = q6(abs - whole * u.factor);
            let sign = if neg { "−" } else { "" };
            if rest <= 1e-9 { format!("{sign}{}", plural(whole, &u.name)) } else { format!("{sign}{}, {}", plural(whole, &u.name), plural(rest, base_unit)) }
        }
        _ => plural(q6(base_qty), base_unit),
    }
}

/// Ready-made selling units for the Add item form (base unit, units).
#[tauri::command]
pub fn unit_preset(name: String) -> Result<(String, Vec<ProductUnit>), String> {
    match name.as_str() {
        "rice" => Ok(("cup".into(), rice_units())),
        _ => Err("Unknown preset".into()),
    }
}

/// Rice: stock in cups. 1 bag = 12 custards = 228 cups; 1 custard = 19 cups.
pub fn rice_units() -> Vec<ProductUnit> {
    let u = |name: &str, factor: f64, purchase: bool| ProductUnit { id: None, name: name.into(), factor, price_kobo: 0, wholesale_price_kobo: 0, wholesale_min_qty: 0.0, barcode: String::new(), is_purchase: purchase };
    vec![u("bag", 228.0, true), u("half bag", 114.0, false), u("quarter bag", 57.0, false), u("custard", 19.0, false), u("half custard", 9.5, false)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    pub fn rice(conn: &Connection, name: &str, bags: f64) -> i64 {
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty) VALUES(?1,?2,'product','cup',30000,20000,1,?3)", params![format!("R-{name}"), name, bags * 228.0]).unwrap();
        let id = conn.last_insert_rowid();
        let mut units = rice_units();
        for (u, p) in units.iter_mut().zip([6_500_000, 3_300_000, 1_700_000, 600_000, 310_000]) { u.price_kobo = p; }
        save_units(conn, id, "cup", &units).unwrap();
        id
    }

    #[test]
    fn rice_conversions_match_the_supplied_table() {
        let units = rice_units();
        let f = |n: &str| units.iter().find(|u| u.name == n).unwrap().factor;
        assert_eq!(f("bag"), 228.0);
        assert_eq!(f("bag") / f("custard"), 12.0);
        assert_eq!(f("custard"), 19.0);
        assert_eq!(f("half custard"), 9.5);
        assert_eq!(f("half bag") / f("custard"), 6.0);
        assert_eq!(f("quarter bag") / f("custard"), 3.0);
        assert_eq!(f("quarter bag"), 57.0);
        assert_eq!(f("half bag"), 114.0);
    }

    #[test]
    fn mixed_stock_label() {
        assert_eq!(plural(12.0, "loaf"), "12 loaves");
        assert_eq!(plural(2.0, "box"), "2 boxes");
        assert_eq!(plural(2.0, "half custard"), "2 half custards");
        assert_eq!(plural(1.0, "bag"), "1 bag");
        let units = rice_units();
        assert_eq!(mixed_label(500.0 * 228.0 - 1.0, "cup", &units), "499 bags, 227 cups");
        assert_eq!(mixed_label(228.0 * 2.0, "cup", &units), "2 bags");
        assert_eq!(mixed_label(9.5, "cup", &units), "9.5 cups");
        assert_eq!(mixed_label(228.0 + 9.5, "cup", &units), "1 bag, 9.5 cups");
    }

    #[test]
    fn units_save_validate_and_sync_pack_columns() {
        let conn = db::test_conn();
        let id = rice(&conn, "Ofada Rice", 1.0);
        let (pu, ps): (String, f64) = conn.query_row("SELECT pack_unit,pack_size FROM products WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((pu.as_str(), ps), ("bag", 228.0));
        let dup = vec![ProductUnit { id: None, name: "Bag".into(), factor: 228.0, price_kobo: 0, wholesale_price_kobo: 0, wholesale_min_qty: 0.0, barcode: String::new(), is_purchase: false }; 2];
        assert!(save_units(&conn, id, "cup", &dup).is_err());
        let zero = vec![ProductUnit { id: None, name: "bag".into(), factor: 0.0, price_kobo: 0, wholesale_price_kobo: 0, wholesale_min_qty: 0.0, barcode: String::new(), is_purchase: false }];
        assert!(save_units(&conn, id, "cup", &zero).is_err());
        // Removing a unit switches it off but keeps it for history.
        let mut units = units_of(&conn, id).unwrap();
        units.retain(|u| u.name != "half custard");
        save_units(&conn, id, "cup", &units).unwrap();
        assert_eq!(units_of(&conn, id).unwrap().len(), 4);
        let all: i64 = conn.query_row("SELECT COUNT(*) FROM product_units WHERE product_id=?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(all, 5);
    }

    #[test]
    fn resolve_prices() {
        let conn = db::test_conn();
        let id = rice(&conn, "Abakaliki Rice", 1.0);
        let units = units_of(&conn, id).unwrap();
        let hc = units.iter().find(|u| u.name == "half custard").unwrap();
        let u = resolve(&conn, id, hc.id, false).unwrap();
        assert_eq!((u.factor, u.price_kobo), (9.5, 310_000));
        let cup = resolve(&conn, id, None, false).unwrap();
        assert_eq!((cup.name.as_str(), cup.factor, cup.price_kobo), ("cup", 1.0, 30000));
        let legacy = resolve(&conn, id, None, true).unwrap();
        assert_eq!(legacy.name, "bag");
    }

    #[test]
    fn q6_removes_float_drift() {
        let mut stock = 100.0;
        for _ in 0..1000 { stock = q6(stock - 0.1); }
        assert_eq!(stock, 0.0);
        assert_eq!(q6(114000.0 - 9.5 - 57.0 - 114.0 - 1.0), 113818.5);
    }
}
