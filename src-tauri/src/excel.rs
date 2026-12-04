//! Excel product template, import (with a preview) and export. Works offline.
//!
//! One row per selling unit. Rows with the same Product key belong to one
//! item, so "Indomie Onion" can have a packet row, a carton row and a half
//! carton row, all drawing on the same stock. Import never changes the stock
//! of an existing item; opening stock is only used for new items and is
//! recorded as an "Opening stock" movement.

use crate::{auth::{self, Role}, catalogue, db, inventory::{self, ProductInput}, reports, units::{self, q6, ProductUnit}, AppState};
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use rust_xlsxwriter::{Color, Format, Workbook, Worksheet, XlsxError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const HEADERS: [&str; 20] = [
    "Product key", "Product name", "Brand", "Category", "Variant", "Size", "Purchase unit", "Base stock unit", "Conversion quantity",
    "Selling unit", "Selling-unit conversion quantity", "Purchase price", "Selling price", "Wholesale price", "Wholesale from quantity",
    "Opening stock", "Reorder level", "Barcode", "SKU", "Product description",
];
const MAX_ROWS: usize = 5000;
const MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Col { Key, Name, Brand, Category, Variant, Size, PurchaseUnit, BaseUnit, Conversion, SellUnit, SellFactor, PurchasePrice, SellPrice, Wholesale, WholesaleMin, Opening, Reorder, Barcode, Sku, Description }
const COLS: [Col; 20] = [Col::Key, Col::Name, Col::Brand, Col::Category, Col::Variant, Col::Size, Col::PurchaseUnit, Col::BaseUnit, Col::Conversion, Col::SellUnit, Col::SellFactor, Col::PurchasePrice, Col::SellPrice, Col::Wholesale, Col::WholesaleMin, Col::Opening, Col::Reorder, Col::Barcode, Col::Sku, Col::Description];

fn xerr(e: XlsxError) -> String { format!("Could not build the Excel file: {e}") }

// ------------------------------------------------------------------ reading

struct Row { line: usize, cells: HashMap<usize, String>, notes: Vec<String> }
impl Row {
    fn get(&self, map: &HashMap<usize, usize>, c: Col) -> String {
        let idx = COLS.iter().position(|x| *x == c).unwrap_or(0);
        map.get(&idx).and_then(|col| self.cells.get(col)).map(|s| s.trim().to_string()).unwrap_or_default()
    }
}

fn cell_text(d: &calamine::Data) -> String {
    use calamine::Data;
    match d {
        Data::Int(i) => i.to_string(),
        Data::Float(f) => if (f - f.round()).abs() < 1e-9 { format!("{}", f.round() as i64) } else { format!("{f}") },
        Data::String(s) => s.clone(),
        Data::Bool(b) => if *b { "yes".into() } else { "no".into() },
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::DateTime(d) => d.to_string(),
        Data::Error(_) | Data::Empty => String::new(),
    }
}

fn open_book(bytes: &[u8]) -> Result<calamine::Sheets<std::io::Cursor<Vec<u8>>>, String> {
    if bytes.len() > MAX_BYTES { return Err("The file is too large (10 MB at most)".into()); }
    calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes.to_vec())).map_err(|_| "This is not an Excel file Annies Cosmetics can read. Save it as .xlsx and try again.".to_string())
}

/// The eStock template, or a supermarket price list (Rice Price List /
/// Other Products / Chicken & Fish sheets), turned into template rows.
fn read_any(conn: &Connection, bytes: &[u8]) -> Result<(Vec<Row>, HashMap<usize, usize>), String> {
    if let Some(rows) = pricelist::read(conn, &mut open_book(bytes)?)? {
        let map = (0..COLS.len()).map(|i| (i, i)).collect();
        return Ok((rows, map));
    }
    read_rows(bytes)
}

/// Header position → template column; unknown headers are ignored, so an
/// edited template with moved or extra columns still imports.
fn read_rows(bytes: &[u8]) -> Result<(Vec<Row>, HashMap<usize, usize>), String> {
    use calamine::Reader;
    let mut wb = open_book(bytes)?;
    let names = wb.sheet_names().to_vec();
    let sheet = names.iter().find(|n| n.trim().eq_ignore_ascii_case("products")).or(names.first()).cloned().ok_or("The file has no sheets")?;
    let range = wb.worksheet_range(&sheet).map_err(|e| format!("Could not read the sheet “{sheet}”: {e}"))?;
    let mut rows = range.rows();
    let header = rows.next().ok_or("The sheet is empty")?;
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let mut map = HashMap::new();
    for (i, cell) in header.iter().enumerate() {
        let h = norm(&cell_text(cell));
        if let Some(t) = HEADERS.iter().position(|x| norm(x) == h) { map.insert(t, i); }
    }
    let name_idx = 1;
    if !map.contains_key(&name_idx) { return Err("The first row must have the column headings from the template (at least “Product name”). Download the template to see them.".into()); }
    let mut out = Vec::new();
    for (n, r) in rows.enumerate() {
        let cells: HashMap<usize, String> = r.iter().enumerate().map(|(i, c)| (i, cell_text(c))).filter(|(_, s)| !s.trim().is_empty()).collect();
        if cells.is_empty() { continue; }
        out.push(Row { line: n + 2, cells, notes: Vec::new() });
        if out.len() > MAX_ROWS { return Err(format!("The file has more than {MAX_ROWS} rows. Split it into smaller files.")); }
    }
    Ok((out, map))
}

/// "₦12,500.50", "12500.5", "NGN 1,200" → 12500.5. Empty → None.
fn number(s: &str) -> Result<Option<f64>, String> {
    let t: String = s.trim().trim_start_matches("NGN").trim_start_matches("ngn").chars().filter(|c| !matches!(c, '₦' | ',' | ' ' | '\u{a0}')).collect();
    if t.is_empty() { return Ok(None); }
    let v: f64 = t.parse().map_err(|_| format!("“{s}” is not a number"))?;
    if !v.is_finite() || v < 0.0 { return Err(format!("“{s}” must be zero or more")); }
    Ok(Some(v))
}
fn numv(r: &Row, map: &HashMap<usize, usize>, c: Col, what: &str, errors: &mut Vec<String>) -> Option<f64> {
    match number(&r.get(map, c)) { Ok(v) => v, Err(e) => { errors.push(format!("Row {}: {what} {e}", r.line)); None } }
}
fn kobo(v: Option<f64>) -> i64 { v.map(|n| (n * 100.0).round() as i64).unwrap_or(0) }

// ------------------------------------------------------------------ supermarket price list

/// Reads a supermarket price list workbook laid out like
/// "Pinky_Updated_Rice_Chicken_Fish_Stock.xlsx": a rice sheet (one row per
/// brand, prices per cup, half custard, custard, quarter bag, half bag and
/// bag, stock in bags), an "Other Products" sheet (prices per piece, roll,
/// pack, carton, half carton, dozen or another unit, the main stock unit and
/// how many base units are in it) and a chicken & fish sheet sold by the kg.
/// Each product becomes template rows, so the normal checks and preview apply.
mod pricelist {
    use super::*;
    use calamine::{Data, Reader};

    fn norm(s: &str) -> String { s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect() }

    struct Sheet { rows: Vec<Vec<Data>>, head: usize, cols: HashMap<String, usize> }
    impl Sheet {
        fn text(&self, r: &[Data], key: &str) -> String { self.cols.get(key).and_then(|&i| r.get(i)).map(cell_text).unwrap_or_default().trim().to_string() }
        /// A number, or None when empty or not a number (formulas without a value, notes).
        fn num(&self, r: &[Data], key: &str) -> Option<f64> { number(&self.text(r, key)).ok().flatten() }
    }

    /// Finds the sheet whose heading row (in the first 15 rows) has `first`.
    fn find(wb: &mut calamine::Sheets<std::io::Cursor<Vec<u8>>>, first: &str) -> Option<Sheet> {
        for name in wb.sheet_names().to_vec() {
            let Ok(range) = wb.worksheet_range(&name) else { continue };
            let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
            for (i, r) in rows.iter().take(15).enumerate() {
                let heads: Vec<String> = r.iter().map(|c| norm(&cell_text(c))).collect();
                if heads.iter().any(|h| h == first) {
                    let cols = heads.iter().enumerate().filter(|(_, h)| !h.is_empty()).map(|(j, h)| (h.clone(), j)).collect();
                    return Some(Sheet { rows, head: i, cols });
                }
            }
        }
        None
    }

    fn fmt(n: f64) -> String { db::format_qty(n) }

    struct Out { rows: Vec<Row> }
    impl Out {
        fn push(&mut self, line: usize, cells: &[(Col, String)], notes: Vec<String>) {
            let mut m = HashMap::new();
            for (c, v) in cells {
                if v.is_empty() { continue; }
                let i = COLS.iter().position(|x| x == c).unwrap_or(0);
                m.insert(i, v.clone());
            }
            self.rows.push(Row { line, cells: m, notes });
        }
    }

    pub(super) fn read(conn: &Connection, wb: &mut calamine::Sheets<std::io::Cursor<Vec<u8>>>) -> Result<Option<Vec<Row>>, String> {
        let rice = find(wb, "ricebrand");
        let other = find(wb, "productbrand");
        let kg = find(wb, "purchasequantitykg");
        if rice.is_none() && other.is_none() && kg.is_none() { return Ok(None); }
        let mut out = Out { rows: Vec::new() };
        // Category: the catalogue entry with this name, else a word in the name
        // (pasta → noodles and pasta), else a catalogue entry of the same brand.
        let category_of = |name: &str| -> String {
            let q = |sql: &str, arg: &str| conn.query_row(sql, [arg], |r| r.get::<_, String>(0)).optional().ok().flatten().unwrap_or_default();
            let exact = q("SELECT category FROM catalogue_items WHERE name=?1 COLLATE NOCASE", name);
            if !exact.is_empty() { return exact; }
            let low = name.to_lowercase();
            const WORDS: &[(&[&str], &str)] = &[
                (&["rice"], "Rice and grains"), (&["pasta", "spaghetti", "indomie", "noodle", "macaroni"], "Spaghetti, noodles and pasta"),
                (&["milk", "milo", "cocoa", "coffee", "nescaf"], "Milk, chocolate drinks and beverages"), (&["oil", "sugar", "salt", "maggi", "tomato"], "Cooking oil, food products and condiments"),
                (&["toothpaste", "colgate", "close-up", "pepsodent"], "Toothpaste and oral care"), (&["soap"], "Soaps and personal care"),
                (&["detergent", "hypo", "bleach"], "Detergents and cleaning"), (&["juice", "water", "drink", "malt"], "Drinks and liquid products"),
                (&["chicken", "fish", "turkey", "meat"], "Chicken and fish"),
            ];
            if let Some((_, c)) = WORDS.iter().find(|(ws, _)| ws.iter().any(|w| low.contains(w))) { return (*c).to_string(); }
            let first = low.split_whitespace().next().unwrap_or("");
            if first.len() >= 3 { return q("SELECT category FROM catalogue_items WHERE lower(name) LIKE ?1 || ' %' ORDER BY id LIMIT 1", first); }
            String::new()
        };

        // ---- rice: 1 bag = 12 custards = 228 cups
        if let Some(sh) = &rice {
            for (i, r) in sh.rows.iter().enumerate().skip(sh.head + 1) {
                let name = sh.text(r, "ricebrand");
                if name.is_empty() { continue; }
                let key = format!("rice!{}", i + 1);
                let cost = sh.num(r, "costprice");
                let stock = sh.num(r, "stockquantitybags");
                let cat = { let c = category_of("Rice"); if c.is_empty() { "Rice and grains".to_string() } else { c } };
                let s = |v: Option<f64>| v.map(fmt).unwrap_or_default();
                out.push(i + 1, &[(Col::Key, key.clone()), (Col::Name, name.clone()), (Col::Category, cat), (Col::PurchaseUnit, "bag".into()), (Col::BaseUnit, "cup".into()), (Col::Conversion, "228".into()),
                    (Col::SellUnit, "cup".into()), (Col::SellPrice, s(sh.num(r, "sellingpercup"))), (Col::PurchasePrice, s(cost)), (Col::Opening, s(stock))], Vec::new());
                for (unit, factor, col) in [("half custard", "9.5", "sellinghalfcustard"), ("custard", "19", "sellingpercustard"), ("quarter bag", "57", "sellingquarterbag"), ("half bag", "114", "sellinghalfbag"), ("bag", "228", "sellingfullbag")] {
                    out.push(i + 1, &[(Col::Key, key.clone()), (Col::SellUnit, unit.into()), (Col::SellFactor, factor.into()), (Col::SellPrice, s(sh.num(r, col)))], Vec::new());
                }
            }
        }

        // ---- other products: piece / roll / pack / carton and halves
        if let Some(sh) = &other {
            for (i, r) in sh.rows.iter().enumerate().skip(sh.head + 1) {
                let name = sh.text(r, "productbrand");
                if name.is_empty() { continue; }
                let key = format!("other!{}", i + 1);
                let mut notes = Vec::new();
                let base = { let b = sh.text(r, "baseunit"); if b.is_empty() { "piece".to_string() } else { b.to_lowercase() } };
                let main = sh.text(r, "mainstockunit").to_lowercase();
                let per_main = sh.num(r, "baseunitspermainunit").filter(|v| *v > 0.0);
                let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
                // How many base units in a roll / pack / carton: its own column, or the main unit's quantity.
                let size_of = |unit: &str, col: &str| -> Option<f64> {
                    sh.num(r, col).filter(|v| *v > 0.0).or(if same(&main, unit) { per_main } else { None })
                };
                let roll = size_of("roll", "piecesperroll");
                let pack = size_of("pack", "piecesperpack");
                let carton = size_of("carton", "piecespercarton");
                let other_unit = sh.text(r, "otherunit").to_lowercase();
                let other_size = sh.num(r, "piecesperotherunit").filter(|v| *v > 0.0).or(if !other_unit.is_empty() && same(&main, &other_unit) { per_main } else { None });
                let piece_price = sh.num(r, "sellingperpiece");
                let units: Vec<(String, Option<f64>, Option<f64>)> = vec![
                    ("roll".into(), roll, sh.num(r, "sellingperroll")),
                    ("half roll".into(), roll.map(|v| v / 2.0), sh.num(r, "sellinghalfroll")),
                    ("pack".into(), pack, sh.num(r, "sellingperpack")),
                    ("carton".into(), carton, sh.num(r, "sellingpercarton")),
                    ("half carton".into(), carton.map(|v| v / 2.0), sh.num(r, "sellinghalfcarton")),
                    ("dozen".into(), Some(12.0), sh.num(r, "sellingperdozen")),
                    (other_unit.clone(), other_size, sh.num(r, "otherunitsellingprice")),
                ];
                // Main stock unit and its size (stock and cost are counted in it).
                let main_size = if main.is_empty() || same(&main, &base) { None } else {
                    units.iter().find(|u| same(&u.0, &main)).and_then(|u| u.1).or(per_main)
                };
                if !main.is_empty() && !same(&main, &base) && main_size.is_none() {
                    notes.push(format!("Main stock unit {main}: enter how many {base} are in one {main} (Base Units per Main Unit), so stock can be counted"));
                }
                let mut cost = sh.num(r, "costprice");
                let mut stock = sh.num(r, "stockquantitymainunit");
                let mut purchase = main_size.map(|f| (main.clone(), f));
                if purchase.is_none() && !main.is_empty() && !same(&main, &base) { stock = None; }
                // No main unit: a cost far above the piece price is a carton cost (e.g. ₦14,450 against ₦400 a piece).
                if purchase.is_none() {
                    if let (Some(c), Some(p)) = (cost, piece_price) {
                        if p > 0.0 && c > p * 2.0 {
                            match carton {
                                Some(f) => { purchase = Some(("carton".into(), f)); stock = stock.map(|s| s / f); }
                                None => { notes.push(format!("Cost ₦{} looks like the cost of a carton; enter Pieces per Carton so the cost per {base} can be worked out (cost left empty for now)", fmt(c))); cost = None; }
                            }
                        }
                    }
                }
                for (u, f, price) in &units {
                    if u.is_empty() { continue; }
                    if f.is_none() && price.is_some() {
                        let what = if u.starts_with("half ") { u.trim_start_matches("half ").to_string() } else { u.clone() };
                        notes.push(format!("{u} price ₦{} left out: enter Pieces per {} so the stock can follow it", fmt(price.unwrap_or(0.0)), titled(&what)));
                    }
                }
                let s = |v: Option<f64>| v.map(fmt).unwrap_or_default();
                let mut cat = category_of(&name);
                if cat.is_empty() { cat = sh.text(r, "category"); }
                out.push(i + 1, &[(Col::Key, key.clone()), (Col::Name, name.clone()), (Col::Category, cat), (Col::BaseUnit, base.clone()),
                    (Col::PurchaseUnit, purchase.as_ref().map(|p| p.0.clone()).unwrap_or_default()), (Col::Conversion, purchase.as_ref().map(|p| fmt(p.1)).unwrap_or_default()),
                    (Col::SellUnit, base.clone()), (Col::SellPrice, s(piece_price)), (Col::PurchasePrice, s(cost)), (Col::Opening, s(stock)), (Col::Barcode, sh.text(r, "barcode"))], notes);
                for (u, f, price) in &units {
                    let (Some(f), false) = (f, u.is_empty()) else { continue };
                    let is_main = purchase.as_ref().is_some_and(|p| same(&p.0, u));
                    if price.is_none() && !is_main { continue; }
                    if same(u, &base) || (*f - 1.0).abs() < 1e-9 { continue; }
                    out.push(i + 1, &[(Col::Key, key.clone()), (Col::SellUnit, u.clone()), (Col::SellFactor, fmt(*f)), (Col::SellPrice, s(*price))], Vec::new());
                }
            }
        }

        // ---- chicken, fish and anything sold by the kg
        if let Some(sh) = &kg {
            for (i, r) in sh.rows.iter().enumerate().skip(sh.head + 1) {
                let name = sh.text(r, "product");
                if name.is_empty() { continue; }
                // Help and example rows have words where the numbers go.
                let q_text = sh.text(r, "purchasequantitykg");
                if !q_text.is_empty() && number(&q_text).is_err() { continue; }
                let q = sh.num(r, "purchasequantitykg");
                let total = sh.num(r, "totalpurchasecost");
                let sold = sh.num(r, "quantitysoldkg").unwrap_or(0.0);
                let cost = match (q, total) { (Some(q), Some(t)) if q > 0.0 => Some(t / q), _ => None };
                let left = q.map(|q| (q - sold).max(0.0));
                let s = |v: Option<f64>| v.map(fmt).unwrap_or_default();
                let mut cat = category_of(&name);
                if cat.is_empty() { cat = "Chicken and fish".into(); }
                out.push(i + 1, &[(Col::Key, format!("kg!{}", i + 1)), (Col::Name, name), (Col::Category, cat), (Col::BaseUnit, "kg".into()), (Col::SellUnit, "kg".into()),
                    (Col::SellPrice, s(sh.num(r, "sellingpriceperkg"))), (Col::PurchasePrice, s(cost.map(|c| (c * 100.0).round() / 100.0))), (Col::Opening, s(left))], Vec::new());
            }
        }
        if out.rows.len() > MAX_ROWS { return Err(format!("The file has more than {MAX_ROWS} rows. Split it into smaller files.")); }
        Ok(Some(out.rows))
    }

    fn titled(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }
}

// ------------------------------------------------------------------ planning

#[derive(Serialize, Clone, Debug)]
pub struct PlanItem {
    key: String,
    rows: Vec<usize>,
    name: String,
    brand: String,
    category: String,
    variant: String,
    size: String,
    base_unit: String,
    purchase_unit: String,
    purchase_factor: f64,
    base_price_kobo: i64,
    base_wholesale_kobo: i64,
    base_wholesale_min: f64,
    cost_base_kobo: i64,
    opening_base: f64,
    opening_label: String,
    reorder_base: f64,
    barcode: String,
    sku: String,
    description: String,
    units: Vec<ProductUnit>,
    /// new | existing | error
    status: String,
    existing_id: Option<i64>,
    existing_name: String,
    errors: Vec<String>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
pub struct ImportPreview { file_rows: usize, items: Vec<PlanItem>, new_count: usize, existing_count: usize, error_count: usize }

fn plan(conn: &Connection, bytes: &[u8]) -> Result<ImportPreview, String> {
    let (rows, map) = read_any(conn, bytes)?;
    // Group rows by Product key (or by name when the key is empty), keeping file order.
    let mut groups: Vec<(String, Vec<&Row>)> = Vec::new();
    for r in &rows {
        let key = r.get(&map, Col::Key);
        let key = if key.is_empty() { format!("{}|{}|{}|{}", inventory::norm_key(&r.get(&map, Col::Name)), inventory::norm_key(&r.get(&map, Col::Brand)), inventory::norm_key(&r.get(&map, Col::Variant)), inventory::norm_key(&r.get(&map, Col::Size))) } else { key.to_lowercase() };
        match groups.iter_mut().find(|g| g.0 == key) { Some(g) => g.1.push(r), None => groups.push((key, vec![r])) }
    }
    let mut items: Vec<PlanItem> = Vec::new();
    let mut seen_keys: Vec<String> = Vec::new();
    for (_, rs) in groups {
        let first = rs.iter().find(|r| !r.get(&map, Col::Name).is_empty()).copied().unwrap_or(rs[0]);
        let g = |c: Col| first.get(&map, c);
        let mut errors: Vec<String> = Vec::new();
        let mut warnings: Vec<String> = rs.iter().flat_map(|r| r.notes.iter().cloned()).collect();
        let name = g(Col::Name);
        let base_unit = { let b = g(Col::BaseUnit); if b.is_empty() { "piece".to_string() } else { b } };
        let purchase_unit = g(Col::PurchaseUnit);
        let conv = numv(first, &map, Col::Conversion, "Conversion quantity", &mut errors);
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let purchase_factor = if purchase_unit.is_empty() || same(&purchase_unit, &base_unit) { 1.0 } else {
            match conv { Some(v) if v > 0.0 => v, _ => { errors.push(format!("Row {}: enter the Conversion quantity (how many {base_unit} in one {purchase_unit})", first.line)); 1.0 } }
        };
        let mut base_price = 0i64; let mut base_w = 0i64; let mut base_wmin = 0.0; let mut barcode = String::new();
        let mut list: Vec<ProductUnit> = Vec::new();
        for r in &rs {
            let unit = { let u = r.get(&map, Col::SellUnit); if u.is_empty() { base_unit.clone() } else { u } };
            let price = numv(r, &map, Col::SellPrice, "Selling price", &mut errors);
            let w = numv(r, &map, Col::Wholesale, "Wholesale price", &mut errors);
            let wmin = numv(r, &map, Col::WholesaleMin, "Wholesale from quantity", &mut errors);
            if kobo(w) > 0 && wmin.unwrap_or(0.0) <= 0.0 { errors.push(format!("Row {}: enter “Wholesale from quantity” for the wholesale price of {unit}", r.line)); }
            let code = r.get(&map, Col::Barcode);
            if same(&unit, &base_unit) {
                base_price = kobo(price); base_w = kobo(w); base_wmin = wmin.unwrap_or(0.0); barcode = code;
                continue;
            }
            // "half carton" / "quarter bag" follow the carton or bag when no quantity is given.
            let derived = units::derived_factor(&unit, |n| if same(n, &purchase_unit) && purchase_factor > 1.0 { Some(purchase_factor) } else { list.iter().find(|u| same(&u.name, n)).map(|u| u.factor) });
            let factor = match numv(r, &map, Col::SellFactor, "Selling-unit conversion quantity", &mut errors) {
                Some(v) if v > 0.0 => v,
                _ if same(&unit, &purchase_unit) => purchase_factor,
                _ if derived.is_some() => derived.unwrap_or(1.0),
                _ => { errors.push(format!("Row {}: enter how many {base_unit} are in one {unit} (Selling-unit conversion quantity)", r.line)); 1.0 }
            };
            if list.iter().any(|u| same(&u.name, &unit)) { errors.push(format!("Row {}: the unit {unit} is listed twice for {name}", r.line)); continue; }
            list.push(ProductUnit { id: None, name: unit.clone(), factor: q6(factor), price_kobo: kobo(price), wholesale_price_kobo: kobo(w), wholesale_min_qty: wmin.unwrap_or(0.0), barcode: code, is_purchase: same(&unit, &purchase_unit) });
        }
        if !purchase_unit.is_empty() && !same(&purchase_unit, &base_unit) && !list.iter().any(|u| u.is_purchase) {
            warnings.push(format!("{purchase_unit} has no selling price row; the till will charge {} × the {base_unit} price", db::format_qty(purchase_factor)));
            list.push(ProductUnit { id: None, name: purchase_unit.clone(), factor: purchase_factor, price_kobo: 0, wholesale_price_kobo: 0, wholesale_min_qty: 0.0, barcode: String::new(), is_purchase: true });
        }
        if base_price == 0 {
            // Price per base unit from the smallest priced unit, e.g. cup price from a custard price.
            if let Some(u) = list.iter().filter(|u| u.price_kobo > 0).min_by(|a, b| a.factor.partial_cmp(&b.factor).unwrap_or(std::cmp::Ordering::Equal)) {
                base_price = ((u.price_kobo as f64) / u.factor).round() as i64;
                warnings.push(format!("No {base_unit} price given; {base_unit} price set to {} from the {} price", db::format_money("₦", base_price), u.name));
            }
        }
        if name.is_empty() { errors.push(format!("Row {}: Product name is empty", first.line)); }
        if base_price <= 0 { errors.push(format!("Row {}: enter a Selling price for {}", first.line, if name.is_empty() { "this item" } else { &name })); }
        if let Err(e) = validate_units(&base_unit, &list) { errors.push(format!("{name}: {e}")); }
        let cost = numv(first, &map, Col::PurchasePrice, "Purchase price", &mut errors);
        let opening = numv(first, &map, Col::Opening, "Opening stock", &mut errors).unwrap_or(0.0);
        let reorder = numv(first, &map, Col::Reorder, "Reorder level", &mut errors).unwrap_or(0.0);
        let stock_unit = if purchase_factor > 1.0 { purchase_unit.clone() } else { base_unit.clone() };
        let mut item = PlanItem {
            key: g(Col::Key), rows: rs.iter().map(|r| r.line).collect(), name: name.clone(), brand: g(Col::Brand), category: g(Col::Category), variant: g(Col::Variant), size: g(Col::Size),
            base_unit: base_unit.clone(), purchase_unit: purchase_unit.clone(), purchase_factor, base_price_kobo: base_price, base_wholesale_kobo: base_w, base_wholesale_min: base_wmin,
            cost_base_kobo: ((kobo(cost) as f64) / purchase_factor).round() as i64, opening_base: q6(opening * purchase_factor),
            opening_label: if opening > 0.0 { units::plural(opening, &stock_unit) } else { String::new() }, reorder_base: q6(reorder * purchase_factor),
            barcode, sku: g(Col::Sku), description: g(Col::Description), units: list, status: String::new(), existing_id: None, existing_name: String::new(), errors, warnings,
        };
        for (what, v, max) in [("Product name", &item.name, 120), ("Brand", &item.brand, 60), ("Variant", &item.variant, 60), ("Size", &item.size, 40), ("Category", &item.category, 60), ("SKU", &item.sku, 40), ("Product description", &item.description, 500), ("Base stock unit", &item.base_unit, 24)] {
            if v.chars().count() > max { item.errors.push(format!("{what} is too long ({max} characters at most)")); }
        }
        // The same item twice in one file.
        let ident = format!("{}|{}|{}|{}", inventory::norm_key(&item.name), inventory::norm_key(&item.brand), inventory::norm_key(&item.variant), inventory::norm_key(&item.size));
        if seen_keys.contains(&ident) { item.errors.push(format!("{} appears twice in this file with different Product keys", item.name)); }
        seen_keys.push(ident);
        // Already in the business's items?
        let by_sku: Option<(i64, String)> = if item.sku.is_empty() { None } else {
            conn.query_row("SELECT id,name FROM products WHERE sku=?1 COLLATE NOCASE", [&item.sku], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(|e| e.to_string())?
        };
        let similar = inventory::similar_products(conn, &item.name, &item.brand, &item.variant, &item.size, None)?;
        let exact = by_sku.or_else(|| similar.iter().find(|s| s.exact_match()).map(|s| (s.id(), s.name_str())));
        match exact {
            Some((id, n)) => { item.existing_id = Some(id); item.existing_name = n; }
            None => if let Some(s) = similar.first() { item.warnings.push(format!("A similar item already exists: {}. This row will be added as a separate item.", s.name_str())); },
        }
        item.status = if !item.errors.is_empty() { "error" } else if item.existing_id.is_some() { "existing" } else { "new" }.into();
        items.push(item);
    }
    let count = |s: &str| items.iter().filter(|i| i.status == s).count();
    Ok(ImportPreview { file_rows: rows.len(), new_count: count("new"), existing_count: count("existing"), error_count: count("error"), items })
}

/// Checks that need no database; barcode clashes etc. are checked on save.
fn validate_units(base: &str, list: &[ProductUnit]) -> Result<(), String> {
    let mut names = vec![base.trim().to_lowercase()];
    for u in list {
        let n = u.name.trim().to_lowercase();
        if n.chars().count() > 24 { return Err(format!("unit name “{}” is too long", u.name)); }
        if names.contains(&n) { return Err(format!("unit “{}” is listed twice", u.name)); }
        names.push(n);
    }
    if list.len() > units::MAX_UNITS { return Err(format!("at most {} selling units", units::MAX_UNITS)); }
    Ok(())
}

fn decode(data: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD.decode(data.trim()).map_err(|_| "The file could not be read".to_string())
}

#[tauri::command]
pub fn preview_product_import(state: tauri::State<'_, AppState>, session_token: String, data_base64: String) -> Result<ImportPreview, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    plan(&*state.db()?, &decode(&data_base64)?)
}

#[derive(Deserialize)]
pub struct ImportOptions {
    /// skip | details | units | both
    pub existing: String,
    /// Record opening stock for new items.
    pub opening_stock: bool,
    #[serde(default)] pub file_name: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct ImportResult { created: usize, updated: usize, skipped: usize, with_errors: usize, opening_stock: usize }

fn category_id(conn: &Connection, name: &str) -> Result<Option<i64>, String> {
    let name = name.trim();
    if name.is_empty() { return Ok(None); }
    if let Some(id) = conn.query_row("SELECT id FROM categories WHERE name=?1 COLLATE NOCASE", [name], |r| r.get(0)).optional().map_err(|e| e.to_string())? { return Ok(Some(id)); }
    conn.execute("INSERT INTO categories(name,sort_order) VALUES(?1,(SELECT COALESCE(MAX(sort_order),0)+1 FROM categories))", [name]).map_err(|e| e.to_string())?;
    Ok(Some(conn.last_insert_rowid()))
}

fn free_sku(conn: &Connection) -> Result<String, String> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM products", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    for i in (n + 1)..(n + 100_000) {
        let sku = format!("IMP-{i:04}");
        let used: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM products WHERE sku=?1 COLLATE NOCASE)", [&sku], |r| r.get(0)).map_err(|e| e.to_string())?;
        if !used { return Ok(sku); }
    }
    Err("Could not create an item code".into())
}

/// Imports the valid items in one transaction: either everything valid is
/// saved, or (on any database problem) nothing is.
pub fn import_tx(conn: &Connection, bytes: &[u8], opts: &ImportOptions, user: &str) -> Result<ImportResult, String> {
    let preview = plan(conn, bytes)?;
    let mut res = ImportResult { created: 0, updated: 0, skipped: 0, with_errors: preview.error_count, opening_stock: 0 };
    for item in preview.items.iter().filter(|i| i.status != "error") {
        let cat = category_id(conn, &item.category)?;
        match item.existing_id {
            None => {
                let sku = if item.sku.is_empty() { free_sku(conn)? } else { item.sku.clone() };
                let stock = if opts.opening_stock { item.opening_base } else { 0.0 };
                let input = ProductInput {
                    id: None, sku, barcode: item.barcode.clone(), name: item.name.clone(), category_id: cat, kind: "product".into(), unit: item.base_unit.clone(),
                    selling_price_kobo: item.base_price_kobo, cost_price_kobo: item.cost_base_kobo, track_stock: true, stock_qty: stock, reorder_level: item.reorder_base,
                    description: item.description.clone(), active: true, wholesale_price_kobo: item.base_wholesale_kobo, wholesale_min_qty: item.base_wholesale_min,
                    brand: item.brand.clone(), variant: item.variant.clone(), size: item.size.clone(), units: Some(item.units.clone()),
                    opening_note: format!("{} (Excel import)", item.opening_label), allow_similar: true, ..Default::default()
                };
                inventory::save_product_tx(conn, &input, user).map_err(|e| format!("{}: {}", item.name, e.trim_start_matches("SIMILAR:")))?;
                if stock > 0.0 { res.opening_stock += 1; }
                res.created += 1;
            }
            Some(id) => {
                let details = matches!(opts.existing.as_str(), "details" | "both");
                let unit_cfg = matches!(opts.existing.as_str(), "units" | "both");
                if !details && !unit_cfg { res.skipped += 1; continue; }
                if details {
                    conn.execute("UPDATE products SET brand=?1,variant=?2,size=?3,description=?4,category_id=COALESCE(?5,category_id),updated_at=CURRENT_TIMESTAMP WHERE id=?6",
                        params![item.brand, item.variant, item.size, item.description, cat, id]).map_err(|e| e.to_string())?;
                }
                if unit_cfg {
                    let base: String = conn.query_row("SELECT unit FROM products WHERE id=?1", [id], |r| r.get(0)).map_err(|e| e.to_string())?;
                    if !base.eq_ignore_ascii_case(&item.base_unit) { return Err(format!("{}: the base unit in the file ({}) is not the item's base unit ({base}). Stock is counted in {base}, so it cannot be changed by import.", item.name, item.base_unit)); }
                    // Keep unit ids where the name matches, so history stays linked.
                    let existing = units::units_of(conn, id)?;
                    let list: Vec<ProductUnit> = item.units.iter().map(|u| ProductUnit { id: existing.iter().find(|e| e.name.eq_ignore_ascii_case(&u.name)).and_then(|e| e.id), ..u.clone() }).collect();
                    units::save_units(conn, id, &base, &list).map_err(|e| format!("{}: {e}", item.name))?;
                    conn.execute("UPDATE products SET selling_price_kobo=?1,wholesale_price_kobo=?2,wholesale_min_qty=?3,updated_at=CURRENT_TIMESTAMP WHERE id=?4",
                        params![item.base_price_kobo, item.base_wholesale_kobo, item.base_wholesale_min, id]).map_err(|e| e.to_string())?;
                }
                res.updated += 1;
            }
        }
    }
    conn.execute("INSERT INTO import_log(file_name,created_count,updated_count,skipped_count,opening_stock_count,user_name) VALUES(?1,?2,?3,?4,?5,?6)",
        params![opts.file_name.chars().take(120).collect::<String>(), res.created as i64, res.updated as i64, (res.skipped + res.with_errors) as i64, res.opening_stock as i64, user]).map_err(|e| e.to_string())?;
    Ok(res)
}

/// Imports `bytes` and returns how many items were created (business templates).
pub fn import_count(conn: &Connection, bytes: &[u8], opts: &ImportOptions, user: &str) -> Result<usize, String> {
    Ok(import_tx(conn, bytes, opts, user)?.created)
}

#[tauri::command]
pub fn import_products(state: tauri::State<'_, AppState>, session_token: String, data_base64: String, options: ImportOptions) -> Result<ImportResult, String> {
    let me = auth::require(&state, &session_token, Role::Manager)?;
    if !matches!(options.existing.as_str(), "skip" | "details" | "units" | "both") { return Err("Choose what to do with items that already exist".into()); }
    let bytes = decode(&data_base64)?;
    let mut conn = state.db()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let res = import_tx(&tx, &bytes, &options, &me.display_name())?;
    tx.commit().map_err(|e| format!("Nothing was imported: {e}"))?;
    Ok(res)
}

// ------------------------------------------------------------------ writing

struct Fmt { head: Format, money: Format, qty: Format, wrap: Format, note: Format }
fn formats() -> Fmt {
    Fmt {
        head: Format::new().set_bold().set_background_color(Color::RGB(0x1F4F8F)).set_font_color(Color::White).set_text_wrap(),
        money: Format::new().set_num_format("#,##0.00"),
        qty: Format::new().set_num_format("#,##0.######"),
        wrap: Format::new().set_text_wrap(),
        note: Format::new().set_italic().set_font_color(Color::RGB(0x666666)),
    }
}

fn header_row(ws: &mut Worksheet, f: &Fmt, headers: &[&str], widths: &[f64]) -> Result<(), String> {
    for (i, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, i as u16, *h, &f.head).map_err(xerr)?;
        ws.set_column_width(i as u16, *widths.get(i).unwrap_or(&16.0)).map_err(xerr)?;
    }
    ws.set_row_height(0, 32).map_err(xerr)?;
    ws.set_freeze_panes(1, 0).map_err(xerr)?;
    Ok(())
}

const WIDTHS: [f64; 20] = [14.0, 28.0, 14.0, 18.0, 12.0, 10.0, 12.0, 12.0, 12.0, 14.0, 14.0, 13.0, 13.0, 13.0, 12.0, 11.0, 11.0, 16.0, 12.0, 30.0];

/// One product row in template format. `values` uses None for empty cells.
#[allow(clippy::too_many_arguments)]
fn product_row(ws: &mut Worksheet, f: &Fmt, row: u32, text: [&str; 9], unit: &str, factor: f64, purchase: Option<f64>, price: Option<f64>, wholesale: Option<f64>, wmin: Option<f64>, opening: Option<f64>, reorder: Option<f64>, barcode: &str, sku: &str, desc: &str, conv: Option<f64>) -> Result<(), String> {
    // text: key, name, brand, category, variant, size, purchase unit, base unit, (unused)
    for (i, t) in text.iter().take(8).enumerate() { if !t.is_empty() { ws.write_string(row, i as u16, *t).map_err(xerr)?; } }
    if let Some(c) = conv { ws.write_number_with_format(row, 8, c, &f.qty).map_err(xerr)?; }
    ws.write_string(row, 9, unit).map_err(xerr)?;
    ws.write_number_with_format(row, 10, factor, &f.qty).map_err(xerr)?;
    for (col, v, fm) in [(11u16, purchase, &f.money), (12, price, &f.money), (13, wholesale, &f.money), (14, wmin, &f.qty), (15, opening, &f.qty), (16, reorder, &f.qty)] {
        if let Some(v) = v { ws.write_number_with_format(row, col, v, fm).map_err(xerr)?; }
    }
    for (col, t) in [(17u16, barcode), (18, sku), (19, desc)] { if !t.is_empty() { ws.write_string(row, col, t).map_err(xerr)?; } }
    Ok(())
}

fn naira(k: i64) -> f64 { (k as f64) / 100.0 }

pub fn template_bytes() -> Result<Vec<u8>, String> {
    let f = formats();
    let mut wb = Workbook::new();
    {
        let ws = wb.add_worksheet().set_name("Instructions").map_err(xerr)?;
        ws.set_column_width(0, 110).map_err(xerr)?;
        let lines = [
            ("Annies Cosmetics: product import template", true),
            ("", false),
            ("1. Fill in the “Products” sheet. Keep the first row (the headings) as it is. The “Examples” sheet shows how.", false),
            ("2. One row per selling unit. Rows with the same Product key are one item. Example: Indomie Onion with a packet row, a carton row and a half carton row.", false),
            ("3. Base stock unit = the smallest unit you count stock in (packet, bottle, cup). All selling units draw on the same stock.", false),
            ("4. Purchase unit + Conversion quantity = what you buy in and how many base units it holds (carton = 40 packets; rice bag = 228 cups).", false),
            ("5. Selling-unit conversion quantity = how many base units each selling unit holds (half carton = 20; custard = 19; half custard = 9.5).", false),
            ("6. Selling price is the price of one selling unit. Each unit has its own price (half a carton is not always half the carton price).", false),
            ("7. Purchase price is the cost of one purchase unit (or one base unit when there is no purchase unit).", false),
            ("8. Opening stock and Reorder level are counted in the purchase unit (e.g. 20 cartons), or in the base unit when there is no purchase unit.", false),
            ("9. Wholesale price is optional; if you give one, also give “Wholesale from quantity”.", false),
            ("10. In Annies Cosmetics: Inventory → Excel → Import. You will see a preview before anything is saved. Existing stock is never overwritten.", false),
            ("", false),
            ("Rice: 1 bag = 12 custards = 228 cups. 1 custard = 19 cups. Half custard = 9.5 cups. Half bag = 6 custards (114 cups). Quarter bag = 3 custards (57 cups).", false),
            ("Register each rice brand (Ofada, Abakaliki, Mama Gold…) as its own item so each keeps its own stock and prices.", false),
            ("Prices in the Examples sheet are only examples. Use your own.", true),
        ];
        for (i, (t, bold)) in lines.iter().enumerate() {
            if *bold { ws.write_string_with_format(i as u32, 0, *t, &Format::new().set_bold()).map_err(xerr)?; } else { ws.write_string_with_format(i as u32, 0, *t, &f.wrap).map_err(xerr)?; }
        }
    }
    {
        let ws = wb.add_worksheet().set_name("Products").map_err(xerr)?;
        header_row(ws, &f, &HEADERS, &WIDTHS)?;
    }
    {
        let ws = wb.add_worksheet().set_name("Examples").map_err(xerr)?;
        header_row(ws, &f, &HEADERS, &WIDTHS)?;
        let mut r = 1u32;
        let ind = ["IND-ONION", "Indomie Onion", "Indomie", "Noodles", "Onion", "70g", "carton", "packet", ""];
        product_row(ws, &f, r, ind, "packet", 1.0, Some(10800.0), Some(300.0), None, None, Some(20.0), Some(2.0), "", "IND-ONION", "Onion flavour", Some(40.0))?; r += 1;
        product_row(ws, &f, r, ind, "carton", 40.0, None, Some(11500.0), None, None, None, None, "", "", "", None)?; r += 1;
        product_row(ws, &f, r, ind, "half carton", 20.0, None, Some(5900.0), None, None, None, None, "", "", "", None)?; r += 1;
        let rice = ["RICE-OFADA", "Ofada Rice", "Ofada", "Rice", "", "", "bag", "cup", ""];
        for (unit, factor, price) in [("cup", 1.0, 300.0), ("bag", 228.0, 65000.0), ("half bag", 114.0, 33000.0), ("quarter bag", 57.0, 17000.0), ("custard", 19.0, 6000.0), ("half custard", 9.5, 3100.0)] {
            let first = unit == "cup";
            product_row(ws, &f, r, rice, unit, factor, if first { Some(60000.0) } else { None }, Some(price), None, None, if first { Some(10.0) } else { None }, if first { Some(2.0) } else { None }, "", if first { "RICE-OFADA" } else { "" }, "", if first { Some(228.0) } else { None })?;
            r += 1;
        }
        let oil = ["POWER-1L", "Power Oil", "Power", "Cooking oil", "", "1 litre", "carton", "bottle", ""];
        product_row(ws, &f, r, oil, "bottle", 1.0, Some(27000.0), Some(2500.0), Some(2400.0), Some(6.0), Some(5.0), Some(1.0), "", "POWER-1L", "", Some(12.0))?; r += 1;
        product_row(ws, &f, r, oil, "carton", 12.0, None, Some(29000.0), None, None, None, None, "", "", "", None)?; r += 1;
        product_row(ws, &f, r, oil, "half carton", 6.0, None, Some(14800.0), None, None, None, None, "", "", "", None)?; r += 1;
        ws.write_string_with_format(r + 1, 1, "Example prices only.", &f.note).map_err(xerr)?;
    }
    wb.save_to_buffer().map_err(xerr)
}

pub fn export_bytes(conn: &Connection) -> Result<Vec<u8>, String> {
    let f = formats();
    let mut wb = Workbook::new();
    let all_units = units::all_units(conn)?;
    #[allow(clippy::type_complexity)]
    let items: Vec<(i64, String, String, String, String, String, String, String, i64, i64, i64, f64, f64, f64, String, String, String, bool)> = {
        let mut stmt = conn.prepare("SELECT p.id,p.sku,p.name,p.brand,COALESCE(c.name,''),p.variant,p.size,p.unit,p.selling_price_kobo,p.cost_price_kobo,p.wholesale_price_kobo,p.wholesale_min_qty,p.stock_qty,p.reorder_level,p.barcode,p.description,p.kind,p.track_stock
                                     FROM products p LEFT JOIN categories c ON c.id=p.category_id WHERE p.active=1 ORDER BY COALESCE(c.sort_order,9999), c.name, p.name COLLATE NOCASE").map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?, r.get(15)?, r.get(16)?, r.get::<_, i64>(17)? == 1))).map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    {
        let ws = wb.add_worksheet().set_name("Products").map_err(xerr)?;
        header_row(ws, &f, &HEADERS, &WIDTHS)?;
        let mut r = 1u32;
        for (id, sku, name, brand, cat, variant, size, base, price, cost, w, wmin, _stock, reorder, barcode, desc, _kind, _track) in &items {
            let us = all_units.get(id).cloned().unwrap_or_default();
            let purchase = us.iter().find(|u| u.is_purchase).cloned();
            let pf = purchase.as_ref().map(|u| u.factor).unwrap_or(1.0);
            let text = [sku.as_str(), name.as_str(), brand.as_str(), cat.as_str(), variant.as_str(), size.as_str(), purchase.as_ref().map(|u| u.name.as_str()).unwrap_or(""), base.as_str(), ""];
            product_row(ws, &f, r, text, base, 1.0, Some(naira(*cost) * pf), Some(naira(*price)), if *w > 0 { Some(naira(*w)) } else { None }, if *w > 0 { Some(*wmin) } else { None },
                None, Some(q6(reorder / pf)), barcode, sku, desc, purchase.as_ref().map(|u| u.factor))?;
            r += 1;
            for u in &us {
                let up = if u.price_kobo > 0 { u.price_kobo } else { ((*price as f64) * u.factor).round() as i64 };
                product_row(ws, &f, r, [sku.as_str(), name.as_str(), "", "", "", "", "", "", ""], &u.name, u.factor, None, Some(naira(up)),
                    if u.wholesale_price_kobo > 0 { Some(naira(u.wholesale_price_kobo)) } else { None }, if u.wholesale_price_kobo > 0 { Some(u.wholesale_min_qty) } else { None }, None, None, &u.barcode, "", "", None)?;
                r += 1;
            }
        }
        ws.autofilter(0, 0, r.saturating_sub(1).max(1), 19).map_err(xerr)?;
    }
    {
        let ws = wb.add_worksheet().set_name("Stock").map_err(xerr)?;
        let heads = ["SKU", "Product name", "Brand", "Variant", "Size", "Category", "Base stock unit", "Stock in base units", "Stock", "Reorder level (base units)", "Cost per base unit", "Stock value at cost", "Status"];
        header_row(ws, &f, &heads, &[12.0, 28.0, 14.0, 12.0, 10.0, 18.0, 12.0, 14.0, 24.0, 14.0, 14.0, 16.0, 12.0])?;
        let mut r = 1u32;
        for (id, sku, name, brand, cat, variant, size, base, _price, cost, _w, _wmin, stock, reorder, _bc, _d, kind, track) in &items {
            if !*track || kind == "service" { continue; }
            let us = all_units.get(id).cloned().unwrap_or_default();
            for (c, t) in [sku, name, brand, variant, size, cat, base].iter().enumerate() { ws.write_string(r, c as u16, t.as_str()).map_err(xerr)?; }
            ws.write_number_with_format(r, 7, *stock, &f.qty).map_err(xerr)?;
            ws.write_string(r, 8, units::mixed_label(*stock, base, &us)).map_err(xerr)?;
            ws.write_number_with_format(r, 9, *reorder, &f.qty).map_err(xerr)?;
            ws.write_number_with_format(r, 10, naira(*cost), &f.money).map_err(xerr)?;
            ws.write_number_with_format(r, 11, naira(((stock.max(0.0)) * (*cost as f64)).round() as i64), &f.money).map_err(xerr)?;
            ws.write_string(r, 12, if *stock <= 0.0 { "Out of stock" } else if *stock <= *reorder { "Running low" } else { "OK" }).map_err(xerr)?;
            r += 1;
        }
    }
    {
        let ws = wb.add_worksheet().set_name("Catalogue").map_err(xerr)?;
        header_row(ws, &f, &["Category", "Name", "In your items"], &[34.0, 36.0, 14.0])?;
        for (i, c) in catalogue::list(conn, false)?.iter().enumerate() {
            let v = serde_json::to_value(c).unwrap_or_default();
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            ws.write_string(i as u32 + 1, 0, s("category")).map_err(xerr)?;
            ws.write_string(i as u32 + 1, 1, s("name")).map_err(xerr)?;
            ws.write_string(i as u32 + 1, 2, if v.get("in_use").and_then(|x| x.as_i64()).unwrap_or(0) > 0 { "Yes" } else { "" }).map_err(xerr)?;
        }
    }
    wb.save_to_buffer().map_err(xerr)
}

fn save(app: &tauri::AppHandle, name: &str, bytes: &[u8]) -> Result<String, String> {
    let path = reports::downloads_dir(app)?.join(reports::safe_file_name(name));
    std::fs::write(&path, bytes).map_err(|e| format!("Could not save file: {e}"))?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn excel_template(app: tauri::AppHandle, state: tauri::State<'_, AppState>, session_token: String) -> Result<String, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    save(&app, "annies-product-import-template.xlsx", &template_bytes()?)
}

/// The supermarket price list layout (rice, other products, chicken & fish by
/// the kg) with the demo prices, to fill in and import.
#[tauri::command]
pub fn excel_price_list(app: tauri::AppHandle, state: tauri::State<'_, AppState>, session_token: String) -> Result<String, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    save(&app, "annies-price-list-template.xlsx", crate::templates::SUPERMARKET_PRICE_LIST)
}

#[tauri::command]
pub fn export_products_xlsx(app: tauri::AppHandle, state: tauri::State<'_, AppState>, session_token: String) -> Result<String, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    let bytes = export_bytes(&*state.db()?)?;
    save(&app, &format!("annies-products-{}.xlsx", chrono::Local::now().format("%Y-%m-%d")), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds an .xlsx in memory with the template headings and these rows.
    fn sheet(rows: &[Vec<&str>]) -> Vec<u8> {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet().set_name("Products").unwrap();
        for (i, h) in HEADERS.iter().enumerate() { ws.write_string(0, i as u16, *h).unwrap(); }
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                if v.is_empty() { continue; }
                match v.parse::<f64>() { Ok(n) if !v.starts_with('0') || *v == "0" || v.contains('.') => { ws.write_number(r as u32 + 1, c as u16, n).unwrap(); } _ => { ws.write_string(r as u32 + 1, c as u16, *v).unwrap(); } }
            }
        }
        wb.save_to_buffer().unwrap()
    }
    // key, name, brand, category, variant, size, purchase unit, base unit, conv, sell unit, sell factor, purchase price, price, wholesale, wmin, opening, reorder, barcode, sku, desc
    fn r(v: [&str; 20]) -> Vec<&str> { v.to_vec() }

    fn indomie_and_rice() -> Vec<u8> {
        sheet(&[
            r(["IND", "Indomie Onion", "Indomie", "Noodles", "Onion", "70g", "carton", "packet", "40", "packet", "1", "10800", "300", "", "", "20", "2", "", "IND-1", ""]),
            r(["IND", "", "", "", "", "", "", "", "", "carton", "40", "", "11500", "", "", "", "", "6151234567890", "", ""]),
            r(["IND", "", "", "", "", "", "", "", "", "half carton", "20", "", "5900", "", "", "", "", "", "", ""]),
            r(["OF", "Ofada Rice", "Ofada", "Rice", "", "", "bag", "cup", "228", "cup", "1", "60000", "300", "", "", "500", "2", "", "", ""]),
            r(["OF", "", "", "", "", "", "", "", "", "half custard", "9.5", "", "3100", "", "", "", "", "", "", ""]),
            r(["OF", "", "", "", "", "", "", "", "", "quarter bag", "57", "", "17000", "", "", "", "", "", "", ""]),
        ])
    }

    #[test]
    fn template_and_export_open_in_a_reader() {
        let conn = db::test_conn();
        for bytes in [template_bytes().unwrap(), export_bytes(&conn).unwrap()] {
            let (_, map) = read_rows(&bytes).unwrap();
            assert_eq!(map.len(), 20);
        }
    }

    #[test]
    fn preview_groups_units_and_converts() {
        let conn = db::test_conn();
        let p = plan(&conn, &indomie_and_rice()).unwrap();
        assert_eq!((p.new_count, p.error_count), (2, 0), "{:?}", p.items.iter().map(|i| &i.errors).collect::<Vec<_>>());
        let ind = &p.items[0];
        assert_eq!(ind.units.len(), 2);
        assert_eq!(ind.opening_base, 800.0);
        assert_eq!(ind.cost_base_kobo, 27000);
        let rice = &p.items[1];
        assert_eq!(rice.opening_base, 114_000.0);
        assert!(rice.units.iter().any(|u| u.name == "half custard" && u.factor == 9.5));
        // Bag had no selling-price row: added at the automatic price, with a warning.
        assert!(rice.units.iter().any(|u| u.name == "bag" && u.is_purchase && u.factor == 228.0));
        assert!(!rice.warnings.is_empty());
    }

    #[test]
    fn invalid_rows_are_reported_and_skipped() {
        let conn = db::test_conn();
        let bytes = sheet(&[
            r(["A", "", "", "", "", "", "", "piece", "", "piece", "", "", "100", "", "", "", "", "", "", ""]),
            r(["B", "Sugar", "", "", "", "", "bag", "kg", "", "kg", "", "", "abc", "", "", "", "", "", "", ""]),
            r(["C", "Milo 400g", "Milo", "", "", "400g", "", "pack", "", "pack", "", "", "4500", "4000", "", "", "", "", "", ""]),
            r(["D", "Bread", "", "", "", "", "", "loaf", "", "loaf", "", "", "1200", "", "", "", "", "", "", ""]),
        ]);
        let p = plan(&conn, &bytes).unwrap();
        assert_eq!(p.error_count, 3);
        assert!(p.items[0].errors.iter().any(|e| e.contains("Product name")));
        assert!(p.items[1].errors.iter().any(|e| e.contains("Conversion")));
        assert!(p.items[1].errors.iter().any(|e| e.contains("not a number")));
        assert!(p.items[2].errors.iter().any(|e| e.contains("Wholesale from quantity")));
        let res = import_tx(&conn, &bytes, &ImportOptions { existing: "skip".into(), opening_stock: true, file_name: "t.xlsx".into() }, "t").unwrap();
        assert_eq!(res, ImportResult { created: 1, updated: 0, skipped: 0, with_errors: 3, opening_stock: 0 });
    }

    #[test]
    fn import_creates_items_with_opening_stock_and_never_overwrites_stock() {
        let conn = db::test_conn();
        let opts = ImportOptions { existing: "both".into(), opening_stock: true, file_name: "a.xlsx".into() };
        let res = import_tx(&conn, &indomie_and_rice(), &opts, "t").unwrap();
        assert_eq!((res.created, res.opening_stock), (2, 2));
        let (stock, label): (f64, String) = conn.query_row("SELECT stock_qty,(SELECT note FROM stock_movements m WHERE m.product_id=p.id) FROM products p WHERE name='Ofada Rice'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(stock, 114_000.0);
        assert!(label.contains("500 bags"), "{label}");
        // A unit barcode is stored on the unit.
        let code: String = conn.query_row("SELECT barcode FROM product_units WHERE name='carton'", [], |r| r.get(0)).unwrap();
        assert_eq!(code, "6151234567890");
        // Importing again updates details and units but leaves stock alone.
        conn.execute("UPDATE products SET stock_qty=5 WHERE name='Ofada Rice'", []).unwrap();
        let again = import_tx(&conn, &indomie_and_rice(), &opts, "t").unwrap();
        assert_eq!((again.created, again.updated), (0, 2));
        let stock: f64 = conn.query_row("SELECT stock_qty FROM products WHERE name='Ofada Rice'", [], |r| r.get(0)).unwrap();
        assert_eq!(stock, 5.0);
        let units: i64 = conn.query_row("SELECT COUNT(*) FROM product_units pu JOIN products p ON p.id=pu.product_id WHERE p.name='Ofada Rice' AND pu.active=1", [], |r| r.get(0)).unwrap();
        assert_eq!(units, 3);
        let logs: i64 = conn.query_row("SELECT COUNT(*) FROM import_log", [], |r| r.get(0)).unwrap();
        assert_eq!(logs, 2);
    }

    #[test]
    fn duplicates_in_the_file_are_caught() {
        let conn = db::test_conn();
        let bytes = sheet(&[
            r(["X1", "Peak Refill 360g", "Peak", "", "", "360g", "", "pack", "", "pack", "", "", "3000", "", "", "", "", "", "", ""]),
            r(["X2", "Peak Refill 360g", "Peak", "", "", "360g", "", "pack", "", "pack", "", "", "3000", "", "", "", "", "", "", ""]),
        ]);
        let p = plan(&conn, &bytes).unwrap();
        assert_eq!((p.new_count, p.error_count), (1, 1));
    }

    #[test]
    fn export_round_trips() {
        let conn = db::test_conn();
        import_tx(&conn, &indomie_and_rice(), &ImportOptions { existing: "skip".into(), opening_stock: false, file_name: String::new() }, "t").unwrap();
        let p = plan(&conn, &export_bytes(&conn).unwrap()).unwrap();
        assert_eq!(p.existing_count, 2, "{:?}", p.items.iter().map(|i| (&i.name, &i.errors)).collect::<Vec<_>>());
        let rice = p.items.iter().find(|i| i.name == "Ofada Rice").unwrap();
        assert_eq!(rice.units.len(), 3);
        assert_eq!(rice.base_price_kobo, 30000);
    }

    #[test]
    fn supermarket_price_list_is_read_with_its_units() {
        let conn = db::test_conn();
        let pv = plan(&conn, crate::templates::SUPERMARKET_PRICE_LIST).unwrap();
        assert_eq!(pv.new_count, crate::templates::SUPERMARKET_DEMO_ITEMS);
        let item = |n: &str| pv.items.iter().find(|i| i.name == n).unwrap_or_else(|| panic!("{n} missing"));
        let gina = item("Gina Rice");
        assert_eq!((gina.base_unit.as_str(), gina.purchase_unit.as_str(), gina.purchase_factor, gina.opening_base), ("cup", "bag", 228.0, 456.0));
        assert_eq!(gina.units.len(), 5);
        // Names without a selling price are listed, not loaded.
        let garri = item("Garri Mix");
        assert_eq!(garri.status, "error");
        assert!(garri.errors.iter().any(|e| e.contains("Selling price")), "{:?}", garri.errors);
        // Carton prices wait for the carton size.
        let ind = item("Indomie Super pack");
        assert_eq!(ind.status, "new");
        assert!(ind.warnings.iter().any(|w| w.contains("Pieces per Carton")), "{:?}", ind.warnings);
        assert_eq!(item("Fish").status, "error");
        assert!(!pv.items.iter().any(|i| i.name == "HOW TO USE" || i.name == "Example"));
    }

    #[test]
    fn half_and_quarter_units_follow_the_bigger_unit() {
        let conn = db::test_conn();
        let pv = plan(&conn, &sheet(&[
            r(["PK", "Peak sachet", "Peak", "Milk", "", "", "carton", "sachet", "40", "sachet", "1", "", "150", "", "", "2", "", "", "", ""]),
            r(["PK", "", "", "", "", "", "", "", "", "roll", "10", "", "1400", "", "", "", "", "", "", ""]),
            r(["PK", "", "", "", "", "", "", "", "", "half roll", "", "", "720", "", "", "", "", "", "", ""]),
            r(["PK", "", "", "", "", "", "", "", "", "half carton", "", "", "2900", "", "", "", "", "", "", ""]),
        ])).unwrap();
        let it = &pv.items[0];
        assert_eq!(it.status, "new", "{:?}", it.errors);
        let f = |n: &str| it.units.iter().find(|u| u.name == n).unwrap().factor;
        assert_eq!((f("roll"), f("half roll"), f("half carton"), f("carton")), (10.0, 5.0, 20.0, 40.0));
        assert_eq!(it.opening_base, 80.0, "2 cartons = 80 sachets");
    }
}
