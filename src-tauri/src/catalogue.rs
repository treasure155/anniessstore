//! Product catalogue: a list of names to pick from when adding an item, so
//! nobody types the same perfume name again and again. Picking a name does NOT
//! put it in stock; the business still sets its own units, prices and stock.
//! The list is stored in the database so names can be corrected and new ones
//! added. Names are as supplied by the business (handwritten list); unclear
//! spellings are kept as written and can be edited in the app.

use crate::{auth::{self, Role}, db, AppState};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// Bumped when new built-in names are added, so existing installs receive them.
const SEED_VERSION: &str = "annies-2";

pub const RICE_PRESET: &str = "rice";

/// (category, name). Annies Cosmetics starts with no built-in names: the
/// catalogue fills up with the product names the shop adds itself.
pub const BUILTIN: &[(&str, &[&str])] = &[];
#[cfg(test)]
pub fn builtin_count() -> usize { BUILTIN.iter().map(|(_, n)| n.len()).sum() }

/// Adds built-in names that are missing. Names the business renamed or
/// switched off stay as the business left them.
pub fn seed(conn: &Connection) -> Result<(), String> {
    if db::setting(conn, "catalogue_seed_version")? == SEED_VERSION { return Ok(()); }
    // Version 1.0.0 shipped with the eStock grocery names built in; remove them.
    conn.execute("DELETE FROM catalogue_items WHERE builtin=1", []).map_err(|e| e.to_string())?;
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
    fn catalogue_starts_empty_and_is_editable() {
        let conn = db::test_conn();
        assert_eq!(builtin_count(), 0);
        assert!(list(&conn, true).unwrap().is_empty());
        let id = save(&conn, None, "Test Oud 100ml", "Oud Perfumes", true).unwrap();
        assert!(save(&conn, None, "test oud 100ml", "Oud Perfumes", true).is_ok()); // same name re-activates
        assert!(save(&conn, Some(id), "Test Musk 12ml", "Musk Oil", true).is_ok());
        assert_eq!(list(&conn, true).unwrap().len(), 1);
        // Grocery names left by 1.0.0 are cleared; the shop's own names stay.
        conn.execute("INSERT INTO catalogue_items(name,category,builtin,builtin_key) VALUES('Old Grocery Name','Rice and grains',1,'Old Grocery Name')", []).unwrap();
        db::set_setting(&conn, "catalogue_seed_version", "1").unwrap();
        seed(&conn).unwrap();
        let names: Vec<String> = list(&conn, true).unwrap().into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["Test Musk 12ml".to_string()]);
    }
}
