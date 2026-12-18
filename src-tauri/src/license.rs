//! Offline licensing.
//!
//! Each computer has an Install ID derived from its operating-system machine
//! ID. A licence key is that Install ID plus issue/expiry dates, signed with
//! the vendor's Ed25519 private key (kept only by the admin, see
//! tools/license-admin.mjs). The app holds just the public key, so it can
//! check keys but never create them. A key for one computer does not work on
//! another. New installs get a 14-day trial.

use crate::{db, AppState};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};
use tauri::Manager;

pub const TRIAL_DAYS: i64 = 14;
const PUBLIC_KEY_B64: &str = include_str!("../license_public_key.txt");
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Day numbers in keys count from 1 January 2024.
const EPOCH_2024: i64 = 1_704_067_200;
const DAY: i64 = 86_400;

// ------------------------------------------------------------------ base32 (Crockford)

pub fn b32_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    for &b in bytes {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 { out.push(ALPHABET[((buf << (5 - bits)) & 31) as usize] as char); }
    out
}

pub fn b32_decode(s: &str) -> Option<Vec<u8>> {
    let (mut buf, mut bits) = (0u32, 0u32);
    let mut out = Vec::new();
    for c in s.chars() {
        let c = match c.to_ascii_uppercase() { 'O' => '0', 'I' | 'L' => '1', 'U' => return None, c => c };
        let v = ALPHABET.iter().position(|&a| a as char == c)? as u32;
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub(crate) fn group(s: &str, n: usize) -> String {
    s.as_bytes().chunks(n).map(|c| std::str::from_utf8(c).unwrap_or("")).collect::<Vec<_>>().join("-")
}

// ------------------------------------------------------------------ install id

/// Annies Cosmetics has its own Install ID, different from eStock Manager's even when
/// both apps are installed on the same computer, so the online store can tell the two
/// shops apart (eStock uses the "estock-install-v1" prefix for the same machine).
pub fn install_hash(machine: &str) -> [u8; 10] {
    let digest = Sha256::digest(format!("annies-cosmetics-install-v1:{machine}").as_bytes());
    let mut out = [0u8; 10];
    out.copy_from_slice(&digest[..10]);
    out
}

pub fn format_install_id(hash: &[u8; 10]) -> String {
    group(&b32_encode(hash), 4)
}

/// The machine identity. Falls back to an ID stored in the app config folder
/// when the operating system does not provide one.
/// On Android there is no machine ID available to apps, so a random ID is
/// created on first run and kept in the app's private config folder
/// (it changes only if the app is uninstalled).
fn machine_identity(app: &tauri::AppHandle) -> String {
    #[cfg(desktop)]
    if let Ok(id) = machine_uid::get() {
        if !id.trim().is_empty() { return id.trim().to_string(); }
    }
    let path = config_dir(app).join(".estock-machine");
    if let Ok(id) = fs::read_to_string(&path) { if !id.trim().is_empty() { return id.trim().to_string(); } }
    let id = uuid::Uuid::new_v4().to_string();
    let _ = fs::write(&path, &id);
    id
}

fn config_dir(app: &tauri::AppHandle) -> PathBuf {
    let dir = app.path().app_config_dir().unwrap_or_else(|_| std::env::temp_dir());
    let _ = fs::create_dir_all(&dir);
    dir
}

// ------------------------------------------------------------------ keys

#[derive(Debug, Clone, PartialEq)]
pub struct KeyInfo { pub install: [u8; 10], pub issued_day: u16, pub expiry_day: u16, pub edition: u8 }

fn public_key() -> Option<VerifyingKey> {
    use base64::Engine;
    let raw = PUBLIC_KEY_B64.trim();
    if raw.is_empty() || raw == "UNSET" { return None; }
    let bytes = base64::engine::general_purpose::STANDARD.decode(raw).ok()
        .or_else(|| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).ok())?;
    VerifyingKey::from_bytes(&bytes.try_into().ok()?).ok()
}

pub fn parse_key(key: &str, pk: &VerifyingKey) -> Result<KeyInfo, String> {
    let cleaned: String = key.trim().trim_start_matches("ESTK").trim_start_matches("estk").chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let bytes = b32_decode(&cleaned).ok_or("That licence key contains characters that are not allowed")?;
    if bytes.len() < 80 { return Err("That licence key is incomplete. Copy the whole key and try again.".into()); }
    let (payload, sig) = (&bytes[..16], &bytes[16..80]);
    let sig = Signature::from_bytes(sig.try_into().map_err(|_| "Invalid key")?);
    pk.verify(payload, &sig).map_err(|_| "That licence key is not valid. Check that it was copied exactly.".to_string())?;
    if payload[0] != 1 { return Err("This licence key is for a different version of Annies Cosmetics".into()); }
    let mut install = [0u8; 10];
    install.copy_from_slice(&payload[1..11]);
    Ok(KeyInfo { install, issued_day: u16::from_be_bytes([payload[11], payload[12]]), expiry_day: u16::from_be_bytes([payload[13], payload[14]]), edition: payload[15] })
}

/// Checks a message signed with TechAlpha Hub's private key (the same key
/// that signs licences; only its public half is in the app). Used by the
/// Edit Held Password reset codes, which have their own format byte.
pub fn verify_creator_signature(payload: &[u8], signature: &[u8]) -> Result<(), String> {
    let pk = public_key().ok_or("This build has no TechAlpha Hub verification key")?;
    let sig = Signature::from_bytes(signature.try_into().map_err(|_| "The code is incomplete. Copy the whole code and try again.")?);
    pk.verify(payload, &sig).map_err(|_| "That code is not valid. Check that it was copied exactly.".to_string())
}

/// Days since 1 January 2024 (the day numbers used inside keys and codes).
pub fn today_day() -> u16 { ((now_unix() - EPOCH_2024).max(0) / DAY) as u16 }

fn now_unix() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }
fn day_to_date(day: u16) -> String {
    chrono::DateTime::from_timestamp(EPOCH_2024 + day as i64 * DAY, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

// ------------------------------------------------------------------ state

#[derive(Debug, Clone, Serialize)]
pub struct LicenseStatus {
    /// "licensed" | "trial" | "expired"
    pub state: String,
    pub install_id: String,
    pub trial_days_left: i64,
    pub trial_days: i64,
    pub expires_on: String,
    pub licensed_since: String,
    pub can_activate: bool,
    pub message: String,
}

pub struct LicenseState {
    pub install: [u8; 10],
    pub install_id: String,
    /// Unix seconds when use stops being allowed. i64::MAX = no limit.
    pub valid_until: i64,
    pub licensed: bool,
    pub expires_on: String,
    pub licensed_since: String,
    pub trial_end: i64,
}

impl LicenseState {
    pub fn status(&self) -> LicenseStatus {
        let now = now_unix();
        let active = now < self.valid_until;
        let (state, message) = if self.licensed && active {
            ("licensed", if self.expires_on.is_empty() { "Licensed for this computer".to_string() } else { format!("Licensed until {}", self.expires_on) })
        } else if self.licensed {
            ("expired", format!("The licence for this computer ended on {}. Enter a new key to continue.", self.expires_on))
        } else if active {
            ("trial", "Every feature is open during the free trial. Activate before it ends to keep selling without a break.".to_string())
        } else {
            ("expired", "The free trial has ended. Enter a licence key to continue using Annies Cosmetics.".to_string())
        };
        LicenseStatus {
            state: state.into(), install_id: self.install_id.clone(),
            trial_days_left: if self.licensed { 0 } else { ((self.trial_end - now) as f64 / DAY as f64).ceil().max(0.0) as i64 },
            trial_days: TRIAL_DAYS, expires_on: self.expires_on.clone(), licensed_since: self.licensed_since.clone(),
            can_activate: public_key().is_some(), message,
        }
    }
    pub fn active(&self) -> bool { now_unix() < self.valid_until }
}

/// Earliest recorded first-run time, kept both in the database and in a
/// marker file, so deleting one of them does not restart the trial.
fn trial_start(app: &tauri::AppHandle, conn: &rusqlite::Connection) -> i64 {
    let marker = config_dir(app).join(".estock-install");
    let from_file = fs::read_to_string(&marker).ok().and_then(|s| s.trim().parse::<i64>().ok());
    let from_db = db::setting(conn, "trial_started").ok().and_then(|s| s.parse::<i64>().ok());
    let start = [from_file, from_db].into_iter().flatten().min().unwrap_or_else(now_unix);
    let _ = fs::write(&marker, start.to_string());
    let _ = db::set_setting(conn, "trial_started", &start.to_string());
    start
}

/// Guards against setting the computer clock back to stretch a trial.
fn effective_now(conn: &rusqlite::Connection) -> i64 {
    let now = now_unix();
    let last = db::setting(conn, "clock_last_seen").ok().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let eff = now.max(last);
    let _ = db::set_setting(conn, "clock_last_seen", &eff.to_string());
    eff
}

/// This build is made for Annies Cosmetics only and never asks for a licence.
pub const BUILT_FOR_ONE_BUSINESS: bool = true;

pub fn compute(app: &tauri::AppHandle, conn: &rusqlite::Connection) -> LicenseState {
    let install = install_hash(&machine_identity(app));
    let install_id = format_install_id(&install);
    let start = trial_start(app, conn);
    let now = effective_now(conn);
    let skew = (now - now_unix()).max(0);
    let trial_end = start + TRIAL_DAYS * DAY;
    let mut st = LicenseState { install, install_id, valid_until: trial_end - skew, licensed: false, expires_on: String::new(), licensed_since: String::new(), trial_end: trial_end - skew };
    // Annies Cosmetics is a custom build for one business: no trial, no licence key, no end date.
    if BUILT_FOR_ONE_BUSINESS {
        st.licensed = true;
        st.valid_until = i64::MAX;
        st.trial_end = i64::MAX;
        return st;
    }
    if let (Ok(key), Some(pk)) = (db::setting(conn, "license_key"), public_key()) {
        if let Ok(info) = parse_key(&key, &pk) {
            if info.install == install {
                st.licensed = true;
                st.licensed_since = day_to_date(info.issued_day);
                if info.expiry_day == 0 { st.valid_until = i64::MAX; } else {
                    st.expires_on = day_to_date(info.expiry_day);
                    st.valid_until = EPOCH_2024 + (info.expiry_day as i64 + 1) * DAY - skew;
                }
            }
        }
    }
    st
}

pub fn require_active(state: &tauri::State<'_, AppState>) -> Result<(), String> {
    let lic = state.license.lock().map_err(|_| "Licence lock poisoned".to_string())?;
    match lic.as_ref() {
        Some(l) if l.active() => Ok(()),
        Some(_) => Err("LICENCE_REQUIRED: Activate Annies Cosmetics to continue.".into()),
        None => Ok(()),
    }
}

// ------------------------------------------------------------------ commands (public)

#[tauri::command]
pub fn license_status(state: tauri::State<'_, AppState>) -> Result<LicenseStatus, String> {
    let lic = state.license.lock().map_err(|_| "Licence lock poisoned".to_string())?;
    lic.as_ref().map(|l| l.status()).ok_or_else(|| "Licence not loaded".into())
}

#[tauri::command]
pub fn activate_license(app: tauri::AppHandle, state: tauri::State<'_, AppState>, key: String) -> Result<LicenseStatus, String> {
    apply_key(&app, &state, &key)
}

fn apply_key(app: &tauri::AppHandle, state: &AppState, key: &str) -> Result<LicenseStatus, String> {
    let pk = public_key().ok_or("This copy of Annies Cosmetics was built without the vendor's public key, so it cannot be activated. Ask your provider for an official build.")?;
    if key.len() > 400 { return Err("That licence key is too long".into()); }
    let info = parse_key(key, &pk)?;
    let install = state.license.lock().map_err(|_| "Licence lock poisoned".to_string())?.as_ref().map(|l| l.install).ok_or("Licence not loaded")?;
    if info.install != install {
        return Err("This licence key was made for a different computer. Every computer needs its own key: send this computer's Install ID to your provider.".into());
    }
    if info.expiry_day != 0 && EPOCH_2024 + (info.expiry_day as i64 + 1) * DAY < now_unix() {
        return Err(format!("This licence key expired on {}. Ask your provider for a new one.", day_to_date(info.expiry_day)));
    }
    let conn = state.db()?;
    db::set_setting(&conn, "license_key", key.trim())?;
    let fresh = compute(app, &conn);
    crate::activity::log(&conn, None, "licence", "activated", None, &fresh.install_id,
        &if fresh.expires_on.is_empty() { "Licence activated (no end date)".to_string() } else { format!("Licence activated until {}", fresh.expires_on) }, &[]);
    let status = fresh.status();
    *state.license.lock().map_err(|_| "Licence lock poisoned".to_string())? = Some(fresh);
    Ok(status)
}

// ------------------------------------------------------------------ online licence (TechAlpha Hub website)

/// Where keys bought online (or issued by TechAlpha Hub after a WhatsApp payment) are collected.
const ONLINE_LICENCE: &str = "https://api.techalphahub.online/api/estock/licence/";

#[derive(Debug, Clone, Serialize)]
pub struct OnlineLicence {
    /// "activated" | "current" | "none" | "offline"
    pub outcome: String,
    pub message: String,
    pub status: LicenseStatus,
}

#[derive(serde::Deserialize, Default)]
struct OnlineReply { #[serde(default)] key: String, #[serde(default)] message: String }

/// Asks the TechAlpha Hub website whether a licence has been paid for this computer and, if so,
/// activates it. The key still has to pass the same offline signature check as a typed key, so
/// the website can only hand out keys TechAlpha Hub signed.
#[tauri::command]
pub async fn fetch_online_license(app: tauri::AppHandle) -> Result<OnlineLicence, String> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let (install_id, current_until, licensed_now) = {
        let lic = state.license.lock().map_err(|_| "Licence lock poisoned".to_string())?;
        let l = lic.as_ref().ok_or("Licence not loaded")?;
        (l.install_id.clone(), l.valid_until, l.licensed && l.active())
    };
    let url = format!("{ONLINE_LICENCE}{}", install_id.replace('-', ""));
    let reply = tauri::async_runtime::spawn_blocking(move || -> Result<OnlineReply, String> {
        let agent = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(10)).timeout(std::time::Duration::from_secs(20)).build();
        match agent.get(&url).set("User-Agent", "eStock-Manager").set("Accept", "application/json").call() {
            Ok(r) => serde_json::from_str::<OnlineReply>(&r.into_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string()),
            Err(ureq::Error::Status(404, r)) => Ok(r.into_string().ok().and_then(|b| serde_json::from_str::<OnlineReply>(&b).ok()).unwrap_or_default()),
            Err(e) => Err(e.to_string()),
        }
    }).await.map_err(|e| e.to_string())?;
    let status_now = || state.license.lock().ok().and_then(|l| l.as_ref().map(|x| x.status()));
    let reply = match reply {
        Ok(r) => r,
        Err(_) => return Ok(OnlineLicence { outcome: "offline".into(), message: "Could not reach TechAlpha Hub. Check the internet connection and try again.".into(), status: status_now().ok_or("Licence not loaded")? }),
    };
    if reply.key.trim().is_empty() {
        let message = if reply.message.is_empty() { "No licence has been paid for this computer yet.".to_string() } else { reply.message };
        return Ok(OnlineLicence { outcome: "none".into(), message, status: status_now().ok_or("Licence not loaded")? });
    }
    // Only switch to the online key when it gives more time than the key already in use.
    let pk = public_key().ok_or("This build has no TechAlpha Hub verification key")?;
    let info = parse_key(&reply.key, &pk)?;
    let new_until = if info.expiry_day == 0 { i64::MAX } else { EPOCH_2024 + (info.expiry_day as i64 + 1) * DAY };
    if licensed_now && new_until <= current_until {
        return Ok(OnlineLicence { outcome: "current".into(), message: "This computer already has its latest licence.".into(), status: status_now().ok_or("Licence not loaded")? });
    }
    let status = apply_key(&app, &state, &reply.key)?;
    let message = if status.expires_on.is_empty() { "Licence activated.".to_string() } else { format!("Licence activated until {}.", status.expires_on) };
    Ok(OnlineLicence { outcome: "activated".into(), message, status })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annies_install_id_differs_from_estock_on_the_same_computer() {
        let estock = {
            let d = Sha256::digest("estock-install-v1:machine-a".as_bytes());
            let mut o = [0u8; 10]; o.copy_from_slice(&d[..10]); o
        };
        assert_ne!(install_hash("machine-a"), estock);
        assert_eq!(install_hash("machine-a"), install_hash("machine-a"));
    }
    use ed25519_dalek::{Signer, SigningKey};

    fn make_key(sk: &SigningKey, install: [u8; 10], issued: u16, expiry: u16) -> String {
        let mut payload = vec![1u8];
        payload.extend_from_slice(&install);
        payload.extend_from_slice(&issued.to_be_bytes());
        payload.extend_from_slice(&expiry.to_be_bytes());
        payload.push(0);
        let sig = sk.sign(&payload);
        payload.extend_from_slice(&sig.to_bytes());
        format!("ESTK-{}", group(&b32_encode(&payload), 8))
    }

    #[test]
    fn base32_roundtrip() {
        let data: Vec<u8> = (0..80u8).collect();
        assert_eq!(b32_decode(&b32_encode(&data)).unwrap()[..80], data[..]);
        let id = format_install_id(&install_hash("abc"));
        assert_eq!(id.len(), 19);
        assert_eq!(b32_decode(&id.replace('-', "")).unwrap()[..10], install_hash("abc"));
    }

    #[test]
    fn keys_verify_only_for_their_computer_and_signer() {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pk = sk.verifying_key();
        let mine = install_hash("machine-a");
        let key = make_key(&sk, mine, 1000, 0);
        let info = parse_key(&key.to_lowercase(), &pk).unwrap();
        assert_eq!(info.install, mine);
        assert_ne!(info.install, install_hash("machine-b"));
        // Tampered key fails.
        let mut chars: Vec<char> = key.chars().collect();
        let n = chars.len() - 3;
        chars[n] = if chars[n] == 'A' { 'B' } else { 'A' };
        assert!(parse_key(&chars.into_iter().collect::<String>(), &pk).is_err());
        // Key from another signer fails.
        let other = SigningKey::from_bytes(&[9u8; 32]);
        assert!(parse_key(&make_key(&other, mine, 1000, 0), &pk).is_err());
    }
}

