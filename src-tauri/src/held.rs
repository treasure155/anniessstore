//! Held receipt protection and the Edit Held Password.
//!
//! When a sale is held, the quantity of every item on it is stored in the
//! database as that item's protected minimum (in base units, so switching a
//! carton to 40 packets, or removing an item and adding it back, cannot get
//! round it). Anyone can add items or increase quantities. Going below the
//! minimum needs the Edit Held Password, which only the Owner sets and which
//! has no "change" button: a forgotten password is reset with a one-use code
//! signed by TechAlpha Hub. Every authorised reduction is recorded.

use crate::{auth::{self, Role, Session}, db, license, recovery, units::{self, q6}, AppState};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

/// Same setting key as 3.5.0, so a password set there keeps working.
const HASH_KEY: &str = "held_sale_edit_password_hash";
const SET_AT_KEY: &str = "held_sale_edit_password_set_at";
const FAILS_KEY: &str = "held_password_failures";
const LOCK_KEY: &str = "held_password_locked_until";
const RESET_KEY: &str = "held_password_reset_request";
/// Format byte of a reset code (licence keys use 1).
const RESET_FORMAT: u8 = 0x53;
const REQUEST_DAYS: i64 = 7;
const FREE_ATTEMPTS: i64 = 5;

fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

// ------------------------------------------------------------------ baselines

/// Protected minimum per item, in base units.
pub type Baseline = Vec<(i64, f64)>;

fn add(totals: &mut Baseline, pid: i64, qty: f64) {
    match totals.iter_mut().find(|t| t.0 == pid) { Some(t) => t.1 = q6(t.1 + qty), None => totals.push((pid, q6(qty))) }
}

/// Base-unit totals of a held cart ({lines:[{product_id, qty, unitId?, sellAs?}]}).
/// `strict` rejects lines whose item or unit no longer exists.
pub fn cart_totals(conn: &Connection, cart: &Value, strict: bool) -> Result<Baseline, String> {
    let mut totals = Vec::new();
    let Some(lines) = cart.get("lines").and_then(Value::as_array) else { return Ok(totals) };
    if lines.len() > 500 { return Err("A held receipt can have at most 500 lines".into()); }
    for l in lines {
        let pid = l.get("product_id").and_then(Value::as_i64).unwrap_or(0);
        let qty = l.get("qty").and_then(Value::as_f64).unwrap_or(0.0);
        if pid <= 0 || !qty.is_finite() || qty < 0.0 { if strict { return Err("Held receipt data is not valid".into()); } continue; }
        let unit_id = l.get("unitId").and_then(Value::as_i64);
        let legacy_pack = l.get("sellAs").and_then(Value::as_str) == Some("pack");
        match units::resolve(conn, pid, unit_id, unit_id.is_none() && legacy_pack) {
            Ok(u) => add(&mut totals, pid, qty * u.factor),
            Err(e) if strict => return Err(e),
            Err(_) => add(&mut totals, pid, qty),
        }
    }
    Ok(totals)
}

fn parse_baseline(v: &Value) -> Option<Baseline> {
    if v.get("v").and_then(Value::as_i64) != Some(2) { return None; }
    let list = v.get("min")?.as_array()?;
    Some(list.iter().filter_map(|x| { let a = x.as_array()?; Some((a.first()?.as_i64()?, a.get(1)?.as_f64()?)) }).collect())
}

fn baseline_json(b: &Baseline) -> String { json!({ "v": 2, "min": b.iter().map(|(p, q)| json!([p, q])).collect::<Vec<_>>() }).to_string() }

/// The protected minimum of a held receipt. Older formats (3.4: none, 3.5:
/// the cart as first held) are converted.
fn load_baseline(conn: &Connection, held_id: i64) -> Result<(String, Baseline), String> {
    let (label, cart, base): (String, String, String) = conn
        .query_row("SELECT label,cart_json,baseline_json FROM held_sales WHERE id=?1", [held_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional().map_err(|e| e.to_string())?
        .ok_or("This held receipt no longer exists. It may have been completed on another computer.")?;
    let parsed: Option<Value> = serde_json::from_str(&base).ok();
    if let Some(b) = parsed.as_ref().and_then(parse_baseline) { return Ok((label, b)); }
    let source = parsed.filter(|v| v.get("lines").is_some()).unwrap_or_else(|| serde_json::from_str(&cart).unwrap_or(Value::Null));
    Ok((label, cart_totals(conn, &source, false)?))
}

/// After an upgrade: every held receipt gets a per-item minimum.
pub fn upgrade_baselines(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn.prepare("SELECT id,baseline_json FROM held_sales").map_err(|e| e.to_string())?;
    let rows: Vec<(i64, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    drop(stmt);
    for (id, base) in rows {
        if serde_json::from_str::<Value>(&base).ok().as_ref().and_then(parse_baseline).is_some() { continue; }
        let (_, b) = load_baseline(conn, id)?;
        conn.execute("UPDATE held_sales SET baseline_json=?1 WHERE id=?2", params![baseline_json(&b), id]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn product_name(conn: &Connection, pid: i64) -> (String, String) {
    conn.query_row("SELECT name,unit FROM products WHERE id=?1", [pid], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or_else(|_| (format!("Item #{pid}"), String::new()))
}

/// Refuses totals that go below a held receipt's protected minimum.
pub fn check_against_baseline(conn: &Connection, held_id: i64, totals: &[(i64, f64)]) -> Result<(), String> {
    let (_, min) = load_baseline(conn, held_id)?;
    for (pid, floor) in min.iter().filter(|m| m.1 > 1e-9) {
        let have = totals.iter().find(|t| t.0 == *pid).map(|t| t.1).unwrap_or(0.0);
        if have + 1e-9 < *floor {
            let (name, unit) = product_name(conn, *pid);
            let label = units::mixed_label(*floor, &unit, &units::units_of(conn, *pid).unwrap_or_default());
            return Err(format!("HELD_PROTECTED:{pid}:{name} was held at {label}. Reducing it needs the Edit Held Password."));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)] // one row of the audit table
fn audit(conn: &Connection, held_id: i64, label: &str, pid: i64, name: &str, action: &str, original: f64, before: f64, after: f64, unit: &str, who: &str, authorized_by: &str, note: &str, detail: &str, receipt_no: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO held_sale_audit(held_sale_id,receipt_label,product_id,product_name,previous_qty,new_qty,action,username,authorized_by,note,change_detail,original_qty,unit_label,receipt_no)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![held_id, label, pid, name, q6(before), q6(after), action, who, authorized_by, note, detail, q6(original), unit, receipt_no],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

/// Called inside the sale transaction once the receipt exists.
pub fn close_completed(conn: &Connection, held_id: i64, receipt_no: &str, who: &Session) -> Result<(), String> {
    let (label, _) = load_baseline(conn, held_id)?;
    audit(conn, held_id, &label, 0, "Held receipt", "completed", 0.0, 0.0, 0.0, "", &who.username, "", "", &format!("Completed as receipt {receipt_no}"), receipt_no)?;
    conn.execute("DELETE FROM held_sales WHERE id=?1", [held_id]).map_err(|e| e.to_string())?;
    Ok(())
}

// ------------------------------------------------------------------ the password

fn configured(conn: &Connection) -> Result<bool, String> { Ok(!db::setting(conn, HASH_KEY)?.is_empty()) }

fn int_setting(conn: &Connection, key: &str) -> i64 { db::setting(conn, key).ok().and_then(|v| v.parse().ok()).unwrap_or(0) }

/// Checks the Edit Held Password. After 5 wrong tries it is locked for 5
/// minutes, then longer with each further mistake (up to an hour).
pub fn verify_password(conn: &Connection, password: &str, who: &str) -> Result<(), String> {
    let hash = db::setting(conn, HASH_KEY)?;
    if hash.is_empty() { return Err("The Owner has not set the Edit Held Password yet.".into()); }
    let locked_until = int_setting(conn, LOCK_KEY);
    if locked_until > now() {
        let mins = ((locked_until - now()) + 59) / 60;
        return Err(format!("Too many wrong attempts. Try again in {mins} minute{}.", if mins == 1 { "" } else { "s" }));
    }
    if auth::verify_password(password, &hash) {
        db::set_setting(conn, FAILS_KEY, "0")?;
        return Ok(());
    }
    let fails = int_setting(conn, FAILS_KEY) + 1;
    db::set_setting(conn, FAILS_KEY, &fails.to_string())?;
    recovery::log_event(conn, "held_password_failed", who, &format!("Wrong Edit Held Password (attempt {fails})"));
    if fails >= FREE_ATTEMPTS {
        let mins = (5 * (fails - FREE_ATTEMPTS + 1)).min(60);
        db::set_setting(conn, LOCK_KEY, &(now() + mins * 60).to_string())?;
        recovery::log_event(conn, "held_password_locked", who, &format!("Edit Held Password locked for {mins} minutes"));
        return Err(format!("Edit Held Password is incorrect. Locked for {mins} minutes after too many wrong attempts."));
    }
    Err(format!("Edit Held Password is incorrect. {} attempt{} left before it locks.", FREE_ATTEMPTS - fails, if FREE_ATTEMPTS - fails == 1 { "" } else { "s" }))
}

fn check_new_password(conn: &Connection, me: &Session, password: &str, confirm: &str) -> Result<String, String> {
    if password != confirm { return Err("The two passwords do not match".into()); }
    auth::validate_password(password)?;
    let login: String = conn.query_row("SELECT password_hash FROM users WHERE id=?1", [me.user_id], |r| r.get(0)).map_err(|e| e.to_string())?;
    if auth::verify_password(password, &login) { return Err("Use a different password from your sign-in password, so a cashier who sees you sign in cannot use it.".into()); }
    auth::hash_password(password)
}

#[derive(Serialize)]
pub struct PasswordStatus { configured: bool, set_at: String, locked_minutes: i64, pending_request: bool }

#[tauri::command]
pub fn held_password_status(state: tauri::State<'_, AppState>, session_token: String) -> Result<PasswordStatus, String> {
    auth::require(&state, &session_token, Role::Cashier)?;
    let conn = state.db()?;
    let lock = int_setting(&conn, LOCK_KEY) - now();
    Ok(PasswordStatus { configured: configured(&conn)?, set_at: db::setting(&conn, SET_AT_KEY)?, locked_minutes: if lock > 0 { (lock + 59) / 60 } else { 0 }, pending_request: pending_request(&conn).is_some() })
}

/// First-time setup only. There is no "change password": a new one can only
/// be set with a TechAlpha Hub reset code.
#[tauri::command]
pub fn set_held_password(state: tauri::State<'_, AppState>, session_token: String, password: String, confirm: String) -> Result<(), String> {
    let me = auth::require(&state, &session_token, Role::Owner)?;
    let conn = state.db()?;
    if configured(&conn)? { return Err("The Edit Held Password is already set. If it is lost, it can only be reset with a code from TechAlpha Hub.".into()); }
    let hash = check_new_password(&conn, &me, &password, &confirm)?;
    db::set_setting(&conn, HASH_KEY, &hash)?;
    db::set_setting(&conn, SET_AT_KEY, &chrono::Local::now().format("%Y-%m-%d %H:%M").to_string())?;
    crate::activity::log(&conn, Some(&me), "security", "held password set", None, "Edit Held Password", "Created by the owner", &[]);
    db::set_setting(&conn, FAILS_KEY, "0")?;
    recovery::log_event(&conn, "held_password_set", &me.username, "Owner set the Edit Held Password");
    Ok(())
}

// ------------------------------------------------------------------ creator reset

fn b32_group(bytes: &[u8], n: usize) -> String { license::group(&license::b32_encode(bytes), n) }

fn install_bytes(state: &tauri::State<'_, AppState>) -> Result<[u8; 10], String> {
    state.license.lock().map_err(|_| "Licence state unavailable".to_string())?.as_ref().map(|l| l.install).ok_or_else(|| "This device's Install ID is not available".to_string())
}

/// (nonce, created) of the open reset request, if it is still valid.
fn pending_request(conn: &Connection) -> Option<([u8; 5], i64)> {
    let raw = db::setting(conn, RESET_KEY).ok()?;
    let (hex, created) = raw.split_once('|')?;
    let created: i64 = created.parse().ok()?;
    if now() - created > REQUEST_DAYS * 86_400 { return None; }
    let bytes: Vec<u8> = (0..hex.len()).step_by(2).filter_map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
    Some((bytes.try_into().ok()?, created))
}

fn check_byte(install: &[u8; 10], nonce: &[u8; 5]) -> u8 {
    use sha2::{Digest, Sha256};
    Sha256::digest([&install[..], &nonce[..]].concat())[0]
}

/// The request code a customer sends to TechAlpha Hub: this device's Install
/// ID plus a random number that only this request knows.
pub fn request_code(install: &[u8; 10], nonce: &[u8; 5]) -> String {
    let mut raw = Vec::with_capacity(16);
    raw.extend_from_slice(install);
    raw.extend_from_slice(nonce);
    raw.push(check_byte(install, nonce));
    format!("HR-{}", b32_group(&raw, 4))
}

#[derive(Serialize)]
pub struct ResetRequest { code: String, install_id: String, expires: String }

#[tauri::command]
pub fn held_reset_request(state: tauri::State<'_, AppState>, session_token: String, renew: Option<bool>) -> Result<ResetRequest, String> {
    let me = auth::require(&state, &session_token, Role::Owner)?;
    let install = install_bytes(&state)?;
    let conn = state.db()?;
    let (nonce, created) = match pending_request(&conn).filter(|_| !renew.unwrap_or(false)) {
        Some(p) => p,
        None => {
            let bytes = uuid::Uuid::new_v4();
            let nonce: [u8; 5] = bytes.as_bytes()[..5].try_into().map_err(|_| "Could not create a request")?;
            let hex: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
            db::set_setting(&conn, RESET_KEY, &format!("{hex}|{}", now()))?;
            recovery::log_event(&conn, "held_reset_requested", &me.username, "Edit Held Password reset requested");
            (nonce, now())
        }
    };
    let expires = chrono::DateTime::from_timestamp(created + REQUEST_DAYS * 86_400, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).unwrap_or_default();
    Ok(ResetRequest { code: request_code(&install, &nonce), install_id: license::format_install_id(&install), expires })
}

/// Checks a HOLD- code against this device and its open request. Returns the
/// value that marks the code as used.
pub fn verify_reset_code(code: &str, install: &[u8; 10], nonce: &[u8; 5], today: u16) -> Result<String, String> {
    verify_reset_code_with(code, install, nonce, today, license::verify_creator_signature)
}

fn verify_reset_code_with(code: &str, install: &[u8; 10], nonce: &[u8; 5], today: u16, verify: impl Fn(&[u8], &[u8]) -> Result<(), String>) -> Result<String, String> {
    let cleaned: String = code.trim().trim_start_matches("HOLD").trim_start_matches("hold").chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let bytes = license::b32_decode(&cleaned).ok_or("That reset code contains characters that are not allowed")?;
    if bytes.len() < 84 { return Err("That reset code is incomplete. Copy the whole code and try again.".into()); }
    let (payload, sig) = (&bytes[..20], &bytes[20..84]);
    verify(payload, sig).map_err(|_| "That reset code is not valid. Check that it was copied exactly.".to_string())?;
    if payload[0] != RESET_FORMAT { return Err("That is not an Edit Held Password reset code".into()); }
    if payload[1..11] != install[..] { return Err("That reset code was made for a different computer or phone.".into()); }
    if payload[11..16] != nonce[..] { return Err("That reset code is for an older request. Send the current request code to TechAlpha Hub.".into()); }
    let issued = u16::from_be_bytes([payload[16], payload[17]]);
    let expiry = u16::from_be_bytes([payload[18], payload[19]]);
    if issued > today.saturating_add(1) { return Err("This device's date is wrong. Correct the date and try again.".into()); }
    if today > expiry { return Err("That reset code has expired. Ask TechAlpha Hub for a new one.".into()); }
    use sha2::{Digest, Sha256};
    Ok(Sha256::digest(payload).iter().map(|b| format!("{b:02x}")).collect())
}

#[tauri::command]
pub fn held_reset_apply(state: tauri::State<'_, AppState>, session_token: String, code: String, password: String, confirm: String) -> Result<(), String> {
    let me = auth::require(&state, &session_token, Role::Owner)?;
    let install = install_bytes(&state)?;
    let conn = state.db()?;
    let (nonce, _) = pending_request(&conn).ok_or("There is no open reset request. Create a request code first.")?;
    let token = match verify_reset_code(&code, &install, &nonce, license::today_day()) {
        Ok(t) => t,
        Err(e) => { recovery::log_event(&conn, "held_reset_failed", &me.username, &e); return Err(e); }
    };
    let used: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM held_sale_reset_tokens WHERE token_hash=?1)", [&token], |r| r.get(0)).map_err(|e| e.to_string())?;
    if used { return Err("That reset code has already been used.".into()); }
    let hash = check_new_password(&conn, &me, &password, &confirm)?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    db::set_setting(&tx, HASH_KEY, &hash)?;
    db::set_setting(&tx, SET_AT_KEY, &chrono::Local::now().format("%Y-%m-%d %H:%M").to_string())?;
    db::set_setting(&tx, FAILS_KEY, "0")?;
    db::set_setting(&tx, LOCK_KEY, "0")?;
    db::set_setting(&tx, RESET_KEY, "")?;
    tx.execute("INSERT INTO held_sale_reset_tokens(token_hash) VALUES(?1)", [&token]).map_err(|e| e.to_string())?;
    recovery::log_event(&tx, "held_password_reset", &me.username, "Edit Held Password reset with a TechAlpha Hub code; the old password no longer works");
    tx.commit().map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ held receipts

#[derive(Serialize)]
pub struct HeldSale { id: i64, label: String, item_count: f64, total_kobo: i64, cart_json: String, baseline: Baseline, user_name: String, created_at: String }

fn check_cart(cart_json: &str) -> Result<Value, String> {
    if cart_json.len() > 200_000 { return Err("This sale is too large to hold".into()); }
    serde_json::from_str::<Value>(cart_json).map_err(|_| "Held sale data is not valid".to_string())
}

#[tauri::command]
pub fn hold_sale(state: tauri::State<'_, AppState>, session_token: String, label: String, cart_json: String, item_count: f64, total_kobo: i64, note: Option<String>) -> Result<i64, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 60 { return Err("Give the held sale a short name, such as a table number or the customer's name".into()); }
    let cart = check_cart(&cart_json)?;
    let conn = state.db()?;
    if !configured(&conn)? { return Err("HELD_LOCKED:Holding sales is locked until the Owner sets the Edit Held Password (Owner signs in, then follows the message on screen).".into()); }
    let totals = cart_totals(&conn, &cart, true)?;
    if totals.iter().all(|t| t.1 <= 0.0) { return Err("Add at least one item before holding the sale".into()); }
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("INSERT INTO held_sales(label,item_count,total_kobo,cart_json,baseline_json,user_name) VALUES(?1,?2,?3,?4,?5,?6)",
        params![label, item_count, total_kobo, cart_json, baseline_json(&totals), me.display_name()]).map_err(|e| e.to_string())?;
    let id = tx.last_insert_rowid();
    let summary = totals.iter().map(|(p, q)| { let (n, u) = product_name(&tx, *p); format!("{n}: {}", units::plural(*q, &u)) }).collect::<Vec<_>>().join("; ");
    audit(&tx, id, label, 0, "Held receipt", "created", 0.0, 0.0, 0.0, "", &me.username, "", note.as_deref().unwrap_or("").trim(), &format!("Held with {summary}"), "")?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(id)
}

/// Saves the latest state of a recalled held receipt. Quantities may go up,
/// or back down to the protected minimum, never below it.
#[tauri::command]
pub fn update_held_sale(state: tauri::State<'_, AppState>, session_token: String, id: i64, label: String, cart_json: String, item_count: f64, total_kobo: i64) -> Result<(), String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 60 { return Err("Give the held sale a short name".into()); }
    let cart = check_cart(&cart_json)?;
    let conn = state.db()?;
    let totals = cart_totals(&conn, &cart, true)?;
    check_against_baseline(&conn, id, &totals)?;
    conn.execute("UPDATE held_sales SET label=?1,cart_json=?2,item_count=?3,total_kobo=?4,user_name=?5 WHERE id=?6", params![label, cart_json, item_count, total_kobo, me.display_name(), id]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Lowers one item's protected minimum to exactly `new_base_qty` after the
/// Edit Held Password and a reason are given. Covers this change only.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn authorize_held_reduction(state: tauri::State<'_, AppState>, session_token: String, id: i64, product_id: i64, current_base_qty: f64, new_base_qty: f64, password: String, reason: String) -> Result<Baseline, String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let reason = reason.trim();
    if reason.chars().count() < 3 { return Err("Write the reason for reducing this held quantity".into()); }
    if reason.chars().count() > 200 { return Err("Keep the reason under 200 characters".into()); }
    if !new_base_qty.is_finite() || new_base_qty < 0.0 || !current_base_qty.is_finite() { return Err("Quantity is not valid".into()); }
    let conn = state.db()?;
    let (label, mut min) = load_baseline(&conn, id)?;
    let floor = min.iter().find(|m| m.0 == product_id).map(|m| m.1).unwrap_or(0.0);
    let new_q = q6(new_base_qty);
    if new_q + 1e-9 >= floor { return Ok(min); }
    verify_password(&conn, &password, &me.username)?;
    let (name, unit) = product_name(&conn, product_id);
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for m in min.iter_mut().filter(|m| m.0 == product_id) { m.1 = new_q; }
    tx.execute("UPDATE held_sales SET baseline_json=?1 WHERE id=?2", params![baseline_json(&min), id]).map_err(|e| e.to_string())?;
    audit(&tx, id, &label, product_id, &name, "authorized_decrease", floor, current_base_qty, new_q, &unit, &me.username, "Edit Held Password", reason,
        &format!("{name}: held {} → {}", units::plural(floor, &unit), units::plural(new_q, &unit)), "")?;
    recovery::log_event(&tx, "held_reduction_authorized", &me.username, &format!("{label}: {name} {} → {}", units::plural(floor, &unit), units::plural(new_q, &unit)));
    tx.commit().map_err(|e| e.to_string())?;
    Ok(min)
}

#[tauri::command]
pub fn list_held_sales(state: tauri::State<'_, AppState>, session_token: String) -> Result<Vec<HeldSale>, String> {
    auth::require(&state, &session_token, Role::Cashier)?;
    let conn = state.db()?;
    let mut stmt = conn.prepare("SELECT id,label,item_count,total_kobo,cart_json,user_name,datetime(created_at,'localtime') FROM held_sales ORDER BY id").map_err(|e| e.to_string())?;
    let rows: Vec<(i64, String, f64, i64, String, String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    drop(stmt);
    rows.into_iter().map(|(id, label, item_count, total_kobo, cart_json, user_name, created_at)| {
        let (_, baseline) = load_baseline(&conn, id)?;
        Ok(HeldSale { id, label, item_count, total_kobo, cart_json, baseline, user_name, created_at })
    }).collect()
}

/// Deleting a held receipt removes its original items, so it needs the
/// password and a reason (unless nothing on it was protected).
#[tauri::command]
pub fn delete_held_sale(state: tauri::State<'_, AppState>, session_token: String, id: i64, password: Option<String>, reason: Option<String>) -> Result<(), String> {
    let me = auth::require(&state, &session_token, Role::Cashier)?;
    let conn = state.db()?;
    let (label, min) = load_baseline(&conn, id)?;
    let reason = reason.unwrap_or_default();
    let protected = min.iter().any(|m| m.1 > 1e-9);
    if protected {
        if reason.trim().chars().count() < 3 { return Err("Write the reason for deleting this held receipt".into()); }
        verify_password(&conn, password.as_deref().unwrap_or(""), &me.username)?;
    }
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let summary = min.iter().map(|(p, q)| { let (n, u) = product_name(&tx, *p); format!("{n}: {}", units::plural(*q, &u)) }).collect::<Vec<_>>().join("; ");
    audit(&tx, id, &label, 0, "Held receipt", "deleted", 0.0, 0.0, 0.0, "", &me.username, if protected { "Edit Held Password" } else { "" }, reason.trim(), &format!("Deleted. It held {summary}"), "")?;
    tx.execute("DELETE FROM held_sales WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    if protected { recovery::log_event(&tx, "held_receipt_deleted", &me.username, &format!("{label} deleted with the Edit Held Password")); }
    tx.commit().map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct AuditRow { held_sale_id: i64, receipt_label: String, receipt_no: String, product_id: i64, product_name: String, unit_label: String, original_qty: f64, previous_qty: f64, new_qty: f64, action: String, username: String, authorized_by: String, note: String, change_detail: String, created_at: String }

#[tauri::command]
pub fn list_held_sale_audit(state: tauri::State<'_, AppState>, session_token: String, limit: Option<i64>) -> Result<Vec<AuditRow>, String> {
    auth::require(&state, &session_token, Role::Manager)?;
    let conn = state.db()?;
    let mut stmt = conn.prepare("SELECT held_sale_id,receipt_label,receipt_no,product_id,product_name,unit_label,original_qty,previous_qty,new_qty,action,username,authorized_by,note,change_detail,datetime(created_at,'localtime') FROM held_sale_audit ORDER BY id DESC LIMIT ?1").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([limit.unwrap_or(300).clamp(1, 2000)], |r| Ok(AuditRow {
        held_sale_id: r.get(0)?, receipt_label: r.get(1)?, receipt_no: r.get(2)?, product_id: r.get(3)?, product_name: r.get(4)?, unit_label: r.get(5)?, original_qty: r.get(6)?, previous_qty: r.get(7)?, new_qty: r.get(8)?,
        action: r.get(9)?, username: r.get(10)?, authorized_by: r.get(11)?, note: r.get(12)?, change_detail: r.get(13)?, created_at: r.get(14)?,
    })).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Connection, i64, i64, i64) {
        let conn = db::test_conn();
        conn.execute("INSERT INTO users(username,full_name,password_hash,role) VALUES('boss','Boss',?1,'owner')", [auth::hash_password("LoginPass1").unwrap()]).unwrap();
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty) VALUES('R','Rice','product','cup',30000,20000,1,114000)", []).unwrap();
        let rice = conn.last_insert_rowid();
        units::save_units(&conn, rice, "cup", &units::rice_units()).unwrap();
        conn.execute("INSERT INTO products(sku,name,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty) VALUES('I','Indomie','product','packet',30000,24000,1,4000)", []).unwrap();
        let indomie = conn.last_insert_rowid();
        units::save_units(&conn, indomie, "packet", &[units::ProductUnit { id: None, name: "carton".into(), factor: 40.0, price_kobo: 1_150_000, wholesale_price_kobo: 0, wholesale_min_qty: 0.0, barcode: String::new(), is_purchase: true }]).unwrap();
        db::set_setting(&conn, HASH_KEY, &auth::hash_password("HeldPass99").unwrap()).unwrap();
        let bag = units::units_of(&conn, rice).unwrap().into_iter().find(|u| u.name == "bag").unwrap().id.unwrap();
        let carton = units::units_of(&conn, indomie).unwrap()[0].id.unwrap();
        let cart = json!({"lines":[{"product_id":rice,"qty":5,"unitId":bag},{"product_id":indomie,"qty":3,"unitId":carton}],"discount":0});
        let totals = cart_totals(&conn, &cart, true).unwrap();
        conn.execute("INSERT INTO held_sales(label,item_count,total_kobo,cart_json,baseline_json,user_name) VALUES('Table 1',8,0,?1,?2,'c')", params![cart.to_string(), baseline_json(&totals)]).unwrap();
        let held = conn.last_insert_rowid();
        (conn, held, rice, indomie)
    }

    #[test]
    fn baseline_is_in_base_units_and_blocks_reductions() {
        let (conn, held, rice, indomie) = setup();
        let (_, min) = load_baseline(&conn, held).unwrap();
        assert_eq!(min, vec![(rice, 1140.0), (indomie, 120.0)]);
        // Increase: fine. Back down to the original: fine.
        assert!(check_against_baseline(&conn, held, &[(rice, 1368.0), (indomie, 200.0)]).is_ok());
        assert!(check_against_baseline(&conn, held, &[(rice, 1140.0), (indomie, 120.0)]).is_ok());
        // Below the original, or removed: blocked.
        let e = check_against_baseline(&conn, held, &[(rice, 912.0), (indomie, 120.0)]).unwrap_err();
        assert!(e.starts_with("HELD_PROTECTED:"), "{e}");
        assert!(check_against_baseline(&conn, held, &[(rice, 1140.0)]).is_err());
        // Swapping cartons for the same number of packets is the same stock.
        assert!(check_against_baseline(&conn, held, &[(rice, 1140.0), (indomie, 120.0), (99, 1.0)]).is_ok());
        // Items added after holding have no minimum.
        assert!(check_against_baseline(&conn, held, &[(rice, 1140.0), (indomie, 120.0)]).is_ok());
    }

    #[test]
    fn password_rate_limit_and_lock() {
        let (conn, ..) = setup();
        assert!(verify_password(&conn, "HeldPass99", "c").is_ok());
        for i in 1..FREE_ATTEMPTS { let e = verify_password(&conn, "wrong", "c").unwrap_err(); assert!(e.contains("left"), "{i}: {e}"); }
        let e = verify_password(&conn, "wrong", "c").unwrap_err();
        assert!(e.contains("Locked"), "{e}");
        // Even the right password is refused while locked.
        assert!(verify_password(&conn, "HeldPass99", "c").unwrap_err().contains("Try again"));
        let fails: i64 = conn.query_row("SELECT COUNT(*) FROM security_events WHERE event='held_password_failed'", [], |r| r.get(0)).unwrap();
        assert_eq!(fails, FREE_ATTEMPTS);
    }

    #[test]
    fn stored_password_is_a_hash() {
        let (conn, ..) = setup();
        let stored = db::setting(&conn, HASH_KEY).unwrap();
        assert!(stored.starts_with("$argon2"));
        assert!(!stored.contains("HeldPass99"));
    }

    #[test]
    fn upgrades_3_4_and_3_5_baselines() {
        let (conn, _, rice, indomie) = setup();
        let bag = units::units_of(&conn, rice).unwrap().into_iter().find(|u| u.name == "bag").unwrap().id.unwrap();
        // 3.4: no baseline. 3.5: the cart as held, with the old "pack" switch.
        conn.execute("INSERT INTO held_sales(label,item_count,total_kobo,cart_json,baseline_json,user_name) VALUES('Old',1,0,?1,'','c')", [json!({"lines":[{"product_id":rice,"qty":2,"unitId":bag}]}).to_string()]).unwrap();
        let v34 = conn.last_insert_rowid();
        let v35_cart = json!({"lines":[{"product_id":indomie,"qty":1,"sellAs":"pack"},{"product_id":indomie,"qty":5,"sellAs":"unit"}]}).to_string();
        conn.execute("INSERT INTO held_sales(label,item_count,total_kobo,cart_json,baseline_json,user_name) VALUES('3.5',6,0,?1,?1,'c')", [&v35_cart]).unwrap();
        let v35 = conn.last_insert_rowid();
        upgrade_baselines(&conn).unwrap();
        assert_eq!(load_baseline(&conn, v34).unwrap().1, vec![(rice, 456.0)]);
        assert_eq!(load_baseline(&conn, v35).unwrap().1, vec![(indomie, 45.0)]);
        upgrade_baselines(&conn).unwrap(); // safe to repeat
        assert_eq!(load_baseline(&conn, v35).unwrap().1, vec![(indomie, 45.0)]);
    }

    #[test]
    fn reset_codes_are_bound_to_device_request_and_date() {
        use ed25519_dalek::{Signer, SigningKey};
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let install = [1u8; 10];
        let nonce = [9u8, 8, 7, 6, 5];
        let make = |fmt: u8, inst: [u8; 10], n: [u8; 5], issued: u16, expiry: u16| {
            let mut p = vec![fmt]; p.extend_from_slice(&inst); p.extend_from_slice(&n); p.extend_from_slice(&issued.to_be_bytes()); p.extend_from_slice(&expiry.to_be_bytes());
            let sig = sk.sign(&p).to_bytes();
            format!("HOLD-{}", b32_group(&[p, sig.to_vec()].concat(), 8))
        };
        let pk = sk.verifying_key();
        let check = |payload: &[u8], sig: &[u8]| -> Result<(), String> {
            use ed25519_dalek::Verifier;
            pk.verify(payload, &ed25519_dalek::Signature::from_bytes(sig.try_into().unwrap())).map_err(|_| "bad".to_string())
        };
        let v = |code: &str, inst: &[u8; 10], n: &[u8; 5], today: u16| verify_reset_code_with(code, inst, n, today, check);
        let good = make(RESET_FORMAT, install, nonce, 1000, 1002);
        let token = v(&good, &install, &nonce, 1001).unwrap();
        assert_eq!(token.len(), 64);
        assert!(v(&good, &[2u8; 10], &nonce, 1001).unwrap_err().contains("different computer"));
        assert!(v(&good, &install, &[0u8; 5], 1001).unwrap_err().contains("older request"));
        assert!(v(&good, &install, &nonce, 1003).unwrap_err().contains("expired"));
        assert!(v(&good, &install, &nonce, 990).unwrap_err().contains("date is wrong"));
        assert!(v(&make(1, install, nonce, 1000, 1002), &install, &nonce, 1001).unwrap_err().contains("not an Edit Held Password"));
        // Changing one character breaks the signature.
        let mut tampered: Vec<char> = good.chars().collect();
        let i = tampered.len() - 3; tampered[i] = if tampered[i] == 'A' { 'B' } else { 'A' };
        assert!(v(&tampered.into_iter().collect::<String>(), &install, &nonce, 1001).unwrap_err().contains("not valid"));
        assert!(v("HOLD-ABC", &install, &nonce, 1001).unwrap_err().contains("incomplete"));
        // A code made with any other key (here: the real app key check) is refused.
        assert!(verify_reset_code(&good, &install, &nonce, 1001).is_err());
        // Request codes carry a check letter so typing mistakes are caught.
        let rc = request_code(&install, &nonce);
        assert!(rc.starts_with("HR-"));
        let raw = license::b32_decode(&rc[3..].replace('-', "")).unwrap();
        assert_eq!(raw[15], check_byte(&install, &nonce));
    }

    /// A code made by tools/held-password-admin.mjs (with a throw-away test
    /// key) is accepted by the app: the two sides agree byte for byte.
    #[test]
    fn creator_tool_codes_verify_in_the_app() {
        use ed25519_dalek::{Verifier, VerifyingKey};
        let install = [1u8; 10];
        let nonce = [9u8, 8, 7, 6, 5];
        assert_eq!(request_code(&install, &nonce), "HR-040G-2081-040G-2081-1440-E1G5-QC");
        let pk_hex = "fa04d0f7c88de98626e812f2fa2584f2f98c1dc3b2b8cac1cdb5d60309c6111b";
        let pk_bytes: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&pk_hex[i * 2..i * 2 + 2], 16).unwrap()).collect();
        let pk = VerifyingKey::from_bytes(&pk_bytes.try_into().unwrap()).unwrap();
        let check = |p: &[u8], s: &[u8]| pk.verify(p, &ed25519_dalek::Signature::from_bytes(s.try_into().unwrap())).map_err(|_| "bad".to_string());
        let code = "HOLD-AC0G2081-040G2081-044GG1R6-0M22C118-7NT0CTM6-STNG1SHZ-TB0288G8-1W0CRWNS-89NDTRC4-EVZN19VS-N56GVPW5-Y1MRKT6B-DHD9J3YP-NC7SWGT1-98WY2DQ9-73VNJS9A-GNW6C30";
        // Issued on day 1062 (28 Nov 2026), valid for 2 days.
        assert!(verify_reset_code_with(code, &install, &nonce, 1062, check).is_ok());
        assert!(verify_reset_code_with(code, &install, &nonce, 1064, check).is_ok());
        assert!(verify_reset_code_with(code, &install, &nonce, 1065, check).unwrap_err().contains("expired"));
        assert!(verify_reset_code_with(&code.to_lowercase(), &install, &nonce, 1062, check).is_ok());
    }
}
