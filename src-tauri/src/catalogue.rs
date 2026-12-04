//! Product catalogue: a list of names to pick from when adding an item, so
//! nobody types "Peak Refill 360g" again and again. Picking a name does NOT
//! put it in stock; the business still sets its own units, prices and stock.
//! The list is stored in the database so names can be corrected and new ones
//! added. Names are as supplied by the business (handwritten list); unclear
//! spellings are kept as written and can be edited in the app.

use crate::{auth::{self, Role}, db, AppState};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// Bumped when new built-in names are added, so existing installs receive them.
const SEED_VERSION: &str = "1";

pub const RICE_PRESET: &str = "rice";

/// (category, name). Exact repeats in the supplied list are kept once.
pub const BUILTIN: &[(&str, &[&str])] = &[
    ("Toothpaste and oral care", &[
        "Colgate Charcoal Pack", "Colgate Charcoal Carton", "Close-Up Hanging", "Pepsodent Hanging", "Colgate Hanging", "Oracare Pack", "Oracare Carton",
        "Xtreme Pack", "Xtreme Carton", "Ora B Pack", "Ora B Carton", "Close-Up Big Pack", "Close-Up Big Carton", "Close-Up Small Carton", "Ora B Small Carton",
        "Colgate Pack", "Colgate Carton", "Pepsodent 123 Pack", "Pepsodent Cavity Pack", "Pepsodent 123 Carton", "Pepsodent Cavity Carton",
    ]),
    ("Spaghetti, noodles and pasta", &[
        "IRS Spaghetti", "Unity B. Spaghetti", "Mama's Pride Spaghetti", "Golden Penny Spaghetti", "Macaroni", "Super Pack", "Indomie Table", "Standard Pack",
        "Hungry Man", "Belleful", "Onion Indomie",
    ]),
    ("Milk, chocolate drinks and beverages", &[
        "Peak Hanging", "Loya Hanging", "Dano Hanging", "Three Crowns Hanging", "Miksi Hanging", "Cowbell Milk Hanging", "Kremela Hanging", "Goodtime Hanging",
        "Milo Hanging", "Milo 3-in-1 Hanging", "Cowbell Chocolate Hanging", "Miksi Chocolate Hanging", "3-in-1 Nescafe", "Top Cafe", "Hot Chocolate",
        "Peak Filled Tin", "Peak Full Cream", "Three Crowns Tin", "Qualtin 3-in-1", "Qualtin Hanging", "Qualtin Refill 320g", "Milo Refill 400g", "Milo Refill 800g",
        "Peak Refill 360g", "Peak Refill 800g", "Loya Refill 320g", "Loya Refill 750g", "Cowbell Refill 320g", "Cowbell Refill 750g", "Three Crowns Refill 320g",
        "Miksi Refill 320g", "Miksi Refill 750g", "Cowbell Chocolate Refill", "Hot Chocolate Refill 360g", "Goodtime Refill 250g", "Kremela Refill 250g",
        "Nescafe Finger Sticks", "TomTom",
    ]),
    ("Cooking oil, food products and condiments", &[
        "Goya Olive Oil Carton", "Goya Olive Oil Bottle", "Power Oil Small", "Power Oil Big", "Bama Hanging", "Golden Penny Sugar Carton", "Dogen Sugar Carton",
        "Garri Mix", "Gino Pepper & Onion", "De Rica", "Tasty Tom", "Festin", "Party Jollof", "Topisto", "Star Maggi", "Knorr Maggi", "Super Gold Sardine",
        "Titus Sardine", "Beta Malt & Grand Malt", "Mini-Mi Clim Clim",
    ]),
    ("Rice and grains", &["Rice", "Oat Hanging", "Oat Refill", "Nesco Cornflakes Hanging", "Cornflakes Refill 550g"]),
    ("Cereals and breakfast", &[
        "Checkers Hanging", "Checkers 3-in-1 Hanging", "Checkers 1kg Refill", "Checkers 3-in-1 Refill", "Checkers 3-in-1 2kg Rubber", "Checkers Vanilla 2kg Rubber",
        "Golden Morn 45g", "Golden Morn 30g", "Golden Morn 300g", "Golden Morn 600g", "Golden Morn 900g",
    ]),
    ("Tissue and sanitary products", &[
        "Tissue Big", "Tissue Small", "Kiss Kids Cap Bag", "Kiss Kids Jumbo Bag", "Kiss Kids Carry Packs", "Softcare Jumbo Bag", "Softcare Carry Packs",
        "Softcare Pad Hanging", "Softcare Box Pad",
    ]),
    ("Detergents and cleaning", &[
        "Morning Fresh Big", "Morning Fresh Medium", "Morning Fresh Small", "Hypo Sachet", "Hypo 1 Litre", "Hypo 500ml", "Magic 80g", "Magic 175g",
        "Super Kill Coil", "BNC Coil", "Matches",
    ]),
    ("Drinks and liquid products", &[
        "Apri-Sun", "Geofe 1 Litre", "Exotic 500ml", "Exotic 315ml", "Exotic 125ml", "Happy Hour", "Hollandia Sachet", "Hollandia 1 Litre", "Hollandia 500ml",
        "Hollandia 315ml", "Hollandia 180ml", "Hollandia Cup 120ml", "Hollandia Cup Hanging", "Center Fruit & Fresh", "Nivea Lemon & Blue",
    ]),
    ("Insecticides and household", &["Candle Big", "Candle Small"]),
    ("Soaps and personal care", &[
        "Kame Soap", "Baby & Me Soap", "Tura Soap", "Fresh Glow Soap", "Ivory Soap", "Eva Soap", "Bird Soap", "Sanitol Soap", "Premier Cool Soap", "Dudu Osun Soap",
        "Fizz Soap", "Supreme Soap", "Niva 80g", "Niva 170g", "Niva 800g", "Goodmama 80g", "Goodmama 170g", "Goodmama 45g", "Goodmama 800g", "Klin 20g", "Klin 80g",
        "Klin 170g", "Klin 800g", "Niva Lemon Soap", "Niva White Soap", "Mama Love Soap", "Mama Joy Soap Small", "Mama Joy Soap Big", "Family Care Soap",
        "April Premium Soap", "Nice One Soap",
    ]),
    ("Other household items", &["Eagle 400g Rubber"]),
];

#[cfg(test)]
pub fn builtin_count() -> usize { BUILTIN.iter().map(|(_, n)| n.len()).sum() }

/// Adds built-in names that are missing. Names the business renamed or
/// switched off stay as the business left them.
pub fn seed(conn: &Connection) -> Result<(), String> {
    if db::setting(conn, "catalogue_seed_version")? == SEED_VERSION { return Ok(()); }
    for (cat, names) in BUILTIN {
        for name in names.iter() {
            let preset = if *name == "Rice" { RICE_PRESET } else { "" };
            conn.execute("INSERT INTO catalogue_items(name,category,preset,builtin,builtin_key) SELECT ?1,?2,?3,1,?1
                          WHERE NOT EXISTS (SELECT 1 FROM catalogue_items WHERE builtin_key=?1 OR name=?1 COLLATE NOCASE)", params![name, cat, preset]).map_err(|e| e.to_string())?;
        }
    }
    db::set_setting(conn, "catalogue_seed_version", SEED_VERSION)
}

#[derive(Serialize)]
pub struct CatalogueItem { id: i64, name: String, category: String, preset: String, builtin: bool, active: bool, in_use: i64 }

pub fn list(conn: &Connection, include_hidden: bool) -> Result<Vec<CatalogueItem>, String> {
    let mut stmt = conn.prepare(
        "SELECT c.id,c.name,c.category,c.preset,c.builtin,c.active,(SELECT COUNT(*) FROM products p WHERE p.active=1 AND lower(p.name)=lower(c.name))
         FROM catalogue_items c WHERE (?1=1 OR c.active=1) ORDER BY c.category COLLATE NOCASE, c.name COLLATE NOCASE").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([include_hidden as i64], |r| Ok(CatalogueItem { id: r.get(0)?, name: r.get(1)?, category: r.get(2)?, preset: r.get(3)?, builtin: r.get::<_, i64>(4)? == 1, active: r.get::<_, i64>(5)? == 1, in_use: r.get(6)? })).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_catalogue(state: tauri::State<'_, AppState>, session_token: String, include_hidden: Option<bool>) -> Result<Vec<CatalogueItem>, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    list(&*state.db()?, include_hidden.unwrap_or(false))
}

pub fn save(conn: &Connection, id: Option<i64>, name: &str, category: &str, active: bool) -> Result<i64, String> {
    let name = name.trim();
    let category = category.trim();
    if name.is_empty() || name.chars().count() > 120 { return Err("Enter a catalogue name (120 characters at most)".into()); }
    if category.chars().count() > 60 { return Err("Category name is too long".into()); }
    let clash: Option<i64> = conn.query_row("SELECT id FROM catalogue_items WHERE name=?1 COLLATE NOCASE AND id<>?2", params![name, id.unwrap_or(-1)], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    match (id, clash) {
        (_, Some(existing)) if id.is_none() => { conn.execute("UPDATE catalogue_items SET active=1 WHERE id=?1", [existing]).map_err(|e| e.to_string())?; Ok(existing) }
        (_, Some(_)) => Err(format!("“{name}” is already in the catalogue")),
        (Some(id), None) => { conn.execute("UPDATE catalogue_items SET name=?1,category=?2,active=?3 WHERE id=?4", params![name, category, active as i64, id]).map_err(|e| e.to_string())?; Ok(id) }
        (None, None) => { conn.execute("INSERT INTO catalogue_items(name,category) VALUES(?1,?2)", params![name, category]).map_err(|e| e.to_string())?; Ok(conn.last_insert_rowid()) }
    }
}

#[tauri::command]
pub fn save_catalogue_item(state: tauri::State<'_, AppState>, session_token: String, id: Option<i64>, name: String, category: String, active: Option<bool>) -> Result<i64, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    save(&*state.db()?, id, &name, &category, active.unwrap_or(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_seeded_once_and_editable() {
        let conn = db::test_conn();
        let all = list(&conn, true).unwrap();
        assert_eq!(all.len(), builtin_count());
        assert!(builtin_count() >= 170, "{}", builtin_count());
        // Different sizes stay separate entries; exact repeats are not doubled.
        assert_eq!(all.iter().filter(|c| c.name.starts_with("Golden Morn")).count(), 5);
        assert_eq!(all.iter().filter(|c| c.name == "Super Kill Coil").count(), 1);
        assert_eq!(all.iter().find(|c| c.name == "Rice").unwrap().preset, RICE_PRESET);
        // Rename an unclear spelling; seeding again does not undo it.
        let dogen = all.iter().find(|c| c.name == "Dogen Sugar Carton").unwrap().id;
        save(&conn, Some(dogen), "Dangote Sugar Carton", "Cooking oil, food products and condiments", true).unwrap();
        db::set_setting(&conn, "catalogue_seed_version", "0").unwrap();
        seed(&conn).unwrap();
        let after = list(&conn, true).unwrap();
        assert!(after.iter().any(|c| c.name == "Dangote Sugar Carton"));
        assert!(!after.iter().any(|c| c.name == "Dogen Sugar Carton"));
        assert_eq!(after.len(), builtin_count());
        // New names can be added.
        assert!(save(&conn, None, "Ofada Rice", "Rice and grains", true).is_ok());
        assert!(save(&conn, Some(dogen), "Rice", "x", true).is_err());
    }
}
