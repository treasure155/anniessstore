//! Annies Cosmetics backend: offline-first inventory, sales and receipts for any
//! business, with role-based staff accounts. All data lives in one local
//! SQLite database; the UI talks to it only through the commands below.

mod activity;
mod apk_update;
mod auth;
mod backup;
mod catalogue;
mod db;
mod email;
mod expenses;
mod excel;
mod flocks;
mod held;
mod inventory;
mod item_sales;
mod license;
mod online_store;
mod purchases;
mod recovery;
mod reports;
mod reset;
mod sales;
mod settings;
mod shifts;
mod telemetry;
mod templates;
mod units;

use rusqlite::Connection;
use std::{collections::HashMap, sync::{Mutex, MutexGuard}, time::Instant};
use tauri::Manager;

pub struct AppState {
    conn: Mutex<Connection>,
    pub sessions: Mutex<HashMap<String, auth::Session>>,
    pub login_failures: Mutex<HashMap<String, (u32, Instant)>>,
    pub recovery_failures: Mutex<(u32, Instant)>,
    pub license: Mutex<Option<license::LicenseState>>,
}

impl AppState {
    pub fn db(&self) -> Result<MutexGuard<'_, Connection>, String> {
        self.conn.lock().map_err(|_| "Database lock was poisoned. Restart the app.".to_string())
    }
}

/// Opens the operating system print dialog for the current window. Used instead
/// of `window.print()`, which some platform webviews ignore.
#[cfg(desktop)]
#[tauri::command]
fn print_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window.print().map_err(|e| format!("Could not open the print dialog: {e}"))
}

/// `WebviewWindow::print` does not exist on Android/iOS. Returning an error
/// makes the UI fall back to `window.print()`, which the mobile webview supports.
#[cfg(mobile)]
#[tauri::command]
fn print_window() -> Result<(), String> {
    Err("Native print dialog is not available on mobile".to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());
    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_process::init())
            .plugin(tauri_plugin_updater::Builder::new().build());
    }
    #[cfg(mobile)]
    {
        builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    }
    builder
        .setup(|app| {
            let path = db::db_path(app.handle()).map_err(std::io::Error::other)?;
            let conn = db::open(&path).map_err(std::io::Error::other)?;
            let lic = license::compute(app.handle(), &conn);
            app.manage(AppState {
                conn: Mutex::new(conn),
                sessions: Mutex::new(HashMap::new()),
                login_failures: Mutex::new(HashMap::new()),
                recovery_failures: Mutex::new((0, Instant::now())),
                license: Mutex::new(Some(lic)),
            });
            backup::start_auto(app.handle().clone());
            // No usage notice: this build is private to Annies Cosmetics.
            let _ = telemetry::start as fn(tauri::AppHandle);
            online_store::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // public
            auth::setup_status, auth::setup_owner, auth::login, apk_update::check_apk_update, settings::branding, templates::list_templates,
            recovery::recovery_options, recovery::recover_account,
            license::license_status, license::activate_license, license::fetch_online_license,
            // security (owner)
            recovery::security_status, recovery::regenerate_recovery_key, recovery::save_security_questions,
            // account
            auth::logout, auth::change_own_password, auth::list_users, auth::save_user,
            // settings
            settings::get_settings, settings::save_settings, templates::apply_business_template,
            // inventory
            inventory::list_products, inventory::save_product, inventory::remove_product, inventory::adjust_stock, inventory::list_movements,
            inventory::list_categories, inventory::save_category, inventory::delete_category,
            inventory::list_payment_methods, inventory::save_payment_method,
            inventory::list_batches, inventory::get_recipe, inventory::save_recipe, inventory::generate_barcodes, inventory::find_similar_products,
            catalogue::list_catalogue, catalogue::save_catalogue_item, units::unit_preset,
            excel::excel_template, excel::excel_price_list, excel::export_products_xlsx, excel::preview_product_import, excel::import_products,
            // sales
            sales::create_receipt, sales::list_receipts, sales::get_receipt, sales::record_payment, sales::void_receipt, sales::update_fulfilment,
            sales::create_return,
            // held receipts and the Edit Held Password
            held::hold_sale, held::update_held_sale, held::list_held_sales, held::delete_held_sale, held::authorize_held_reduction, held::list_held_sale_audit,
            held::held_password_status, held::set_held_password, held::held_reset_request, held::held_reset_apply,
            sales::list_customers, sales::save_customer, sales::delete_customer, sales::customer_statement,
            // shifts & expenses
            shifts::current_shift, shifts::open_shift, shifts::close_shift, shifts::list_shifts, shifts::shift_report,
            expenses::list_expenses, expenses::save_expense, expenses::delete_expense,
            // suppliers & purchases
            purchases::list_suppliers, purchases::save_supplier, purchases::delete_supplier,
            purchases::create_purchase, purchases::list_purchases, purchases::get_purchase, purchases::record_supplier_payment,
            // broiler flocks
            flocks::list_flocks, flocks::get_flock, flocks::save_flock, flocks::close_flock, flocks::add_flock_entry, flocks::delete_flock_entry, flocks::delete_flock,
            // reports, files & backups
            reports::dashboard, reports::sales_report, reports::business_summary, activity::list_activity, item_sales::product_stock_runs, item_sales::product_sales, reports::save_export,
            // online store (this app is the stock master; see online_store.rs)
            online_store::online_store_status, online_store::online_store_save, online_store::online_store_sync_now, online_store::online_store_disconnect,
            backup::backup_status, backup::save_backup_settings, backup::backup_now, reset::reset_business_data,
            // email
            email::send_receipt_email, email::send_test_email,
            // printing
            print_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Annies Cosmetics");
}
