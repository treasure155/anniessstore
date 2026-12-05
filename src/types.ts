export type Role = 'owner' | 'manager' | 'cashier';
export type Kind = 'product' | 'service' | 'material';

export interface SessionInfo { token: string; user_id: number; username: string; full_name: string; role: Role }

export interface Branding { business_name: string; business_logo: string; theme_primary: string; theme_secondary: string; theme_mode: string }

export interface TemplateInfo { key: string; name: string; summary: string; categories: string[]; units: string[]; sample_count: number }

export interface Product {
  id: number; sku: string; barcode: string; name: string; category_id: number | null; category_name: string; kind: Kind; unit: string;
  selling_price_kobo: number; cost_price_kobo: number; track_stock: boolean; stock_qty: number; reorder_level: number; description: string; active: boolean;
  pack_unit: string; pack_size: number; pack_price_kobo: number; wholesale_price_kobo: number; wholesale_min_qty: number; track_expiry: boolean;
  has_recipe: boolean; recipe_cost_kobo: number;
  brand: string; variant: string; size: string;
  /** Extra selling units; stock is always counted in `unit`. */
  units: ProductUnit[];
  /** e.g. "499 bags, 227 cups" */
  stock_label: string;
}

export interface ProductUnit {
  id: number | null; name: string; factor: number; price_kobo: number; wholesale_price_kobo: number; wholesale_min_qty: number; barcode: string; is_purchase: boolean;
}

export interface CatalogueItem { id: number; name: string; category: string; preset: string; builtin: boolean; active: boolean; in_use: number }
export interface SimilarItem { id: number; name: string; brand: string; variant: string; size: string; unit: string; active: boolean; exact: boolean }

export interface ImportPlanItem {
  key: string; rows: number[]; name: string; brand: string; category: string; variant: string; size: string; base_unit: string; purchase_unit: string; purchase_factor: number;
  base_price_kobo: number; cost_base_kobo: number; opening_base: number; opening_label: string; reorder_base: number; sku: string; units: ProductUnit[];
  status: 'new' | 'existing' | 'error'; existing_id: number | null; existing_name: string; errors: string[]; warnings: string[];
}
export interface ImportPreview { file_rows: number; items: ImportPlanItem[]; new_count: number; existing_count: number; error_count: number }
export interface ImportResult { created: number; updated: number; skipped: number; with_errors: number; opening_stock: number }

export interface HeldPasswordStatus { configured: boolean; set_at: string; locked_minutes: number; pending_request: boolean }
export interface HeldAuditRow {
  held_sale_id: number; receipt_label: string; receipt_no: string; product_id: number; product_name: string; unit_label: string; original_qty: number; previous_qty: number; new_qty: number;
  action: string; username: string; authorized_by: string; note: string; change_detail: string; created_at: string;
}

export interface Category { id: number; name: string; sort_order: number; item_count: number }
export interface PaymentMethod { id: number; name: string; active: boolean; sort_order: number }

export interface Movement {
  id: number; product_id: number; product_name: string; unit: string; movement_type: string; quantity_delta: number;
  unit_cost_kobo: number; note: string; receipt_no: string; user_name: string; created_at: string;
  unit_label: string; unit_qty: number; reason: string; reference: string;
}

export interface ReceiptLine { id: number; product_id: number | null; returned_qty: number; sold_as: string; product_name: string; product_kind: Kind; unit: string; quantity: number; unit_price_kobo: number; line_total_kobo: number }
export interface ReceiptPayment { method: string; amount_kobo: number; reference: string; received_by: string; created_at: string }
export type PaymentStatus = 'paid' | 'partial' | 'unpaid' | 'void';
export type Fulfilment = 'none' | 'pending' | 'ready' | 'collected';

export interface Receipt {
  id: number; receipt_no: string; customer_id: number | null; customer_name: string; customer_phone: string; customer_email: string; cashier_name: string;
  subtotal_kobo: number; discount_kobo: number; tax_kobo: number; total_kobo: number; amount_paid_kobo: number; change_kobo: number; balance_kobo: number;
  payment_status: PaymentStatus; fulfilment_status: Fulfilment; collection_date: string; note: string; void_reason: string; voided_by: string; created_at: string;
  returned_kobo: number; refunded_kobo: number;
  items: ReceiptLine[]; payments: ReceiptPayment[]; returns: ReturnInfo[];
}
export interface ReturnInfo { return_no: string; value_kobo: number; refund_paid_kobo: number; refund_method: string; reason: string; user_name: string; created_at: string }

export interface ReceiptSummary {
  id: number; receipt_no: string; customer_name: string; customer_email: string; cashier_name: string; total_kobo: number; amount_paid_kobo: number;
  returned_kobo: number; refunded_kobo: number; payment_status: PaymentStatus; fulfilment_status: Fulfilment; collection_date: string; created_at: string; item_count: number;
}

export interface Customer { id: number; name: string; phone: string; email: string; address: string; notes: string; receipt_count: number; total_spent_kobo: number; balance_kobo: number }

export interface UserRow { id: number; username: string; full_name: string; role: Role; active: boolean; last_login_at: string | null; created_at: string }

export interface DayPoint { date: string; total_kobo: number; receipts: number }
export interface Dashboard {
  today_sales_kobo: number; today_receipts: number; today_collected_kobo: number; yesterday_sales_kobo: number; outstanding_kobo: number; owing_receipts: number;
  pending_collections: number; ready_collections: number; product_count: number; low_stock_count: number;
  expiring_count: number; expired_count: number; today_expenses_kobo: number; today_returns_kobo: number;
  low_stock: Array<{ id: number; name: string; unit: string; stock_qty: number; reorder_level: number }>; last_7_days: DayPoint[]; scope: 'all' | 'mine';
  /** Profit is only filled in for managers and owners. */
  show_profit: boolean; today_profit_kobo: number; month_sales_kobo: number; month_receipts: number; month_profit_kobo: number; month_net_profit_kobo: number;
}

export interface PeriodTotals {
  receipts: number; sales_kobo: number; cost_kobo: number; profit_kobo: number; expenses_kobo: number; net_profit_kobo: number;
  discount_kobo: number; tax_kobo: number; returns_kobo: number;
}
export interface PeriodRow { label: string; from: string; to: string; totals: PeriodTotals }
export interface BusinessSummary {
  all_time: PeriodTotals; this_year: PeriodTotals; this_month: PeriodTotals; first_sale: string; days_trading: number; voided: number;
  collected_kobo: number; outstanding_kobo: number; owing_receipts: number; supplier_owed_kobo: number; purchases_kobo: number;
  customers: number; items: number; staff: number; stock_cost_kobo: number; stock_retail_kobo: number; low_stock: number; out_of_stock: number;
  by_year: PeriodRow[]; by_month: PeriodRow[]; best_month: PeriodRow | null;
  top_items: ItemPerformance[]; top_profit_items: ItemPerformance[]; top_customers: NamedTotal[]; by_method: NamedTotal[]; by_cashier: NamedTotal[]; by_expense: NamedTotal[];
}

export interface ActivityChange { field: string; from: string; to: string }
export interface ActivityRow { key: string; created_at: string; area: string; action: string; entity_name: string; summary: string; changes: ActivityChange[]; user_name: string; reference: string }
export interface ActivityPage { rows: ActivityRow[]; total: number; areas: Array<[string, number]>; users: string[] }

export interface NamedTotal { name: string; count: number; total_kobo: number }
export interface ItemPerformance { name: string; unit: string; quantity: number; revenue_kobo: number; cost_kobo: number; profit_kobo: number }
export interface SalesReport {
  from: string; to: string; receipts: number; voided: number; gross_kobo: number; discount_kobo: number; tax_kobo: number; net_kobo: number;
  collected_kobo: number; outstanding_kobo: number; cost_kobo: number; profit_kobo: number;
  returns_kobo: number; refunds_kobo: number; expenses_kobo: number; net_profit_kobo: number; by_expense: NamedTotal[];
  by_day: DayPoint[]; by_method: NamedTotal[]; by_cashier: NamedTotal[]; by_category: NamedTotal[]; items: ItemPerformance[];
}

export type Settings = Record<string, string>;

export interface LicenseStatus {
  state: 'licensed' | 'trial' | 'expired'; install_id: string; trial_days_left: number; trial_days: number;
  expires_on: string; licensed_since: string; can_activate: boolean; message: string;
}

export interface MethodTotal { method: string; amount_kobo: number }
export interface ShiftReport {
  id: number; user_name: string; status: 'open' | 'closed'; opened_at: string; closed_at: string | null;
  opening_float_kobo: number; cash_sales_kobo: number; cash_refunds_kobo: number; cash_expenses_kobo: number;
  expected_cash_kobo: number; counted_cash_kobo: number; difference_kobo: number; receipts: number; sales_kobo: number; by_method: MethodTotal[]; note: string;
}
export interface ShiftRow { id: number; user_name: string; status: 'open' | 'closed'; opened_at: string; closed_at: string | null; opening_float_kobo: number; expected_cash_kobo: number; counted_cash_kobo: number; difference_kobo: number }

export interface Expense { id: number; expense_date: string; category: string; description: string; amount_kobo: number; method: string; paid_to: string; user_name: string; created_at: string }
export interface ExpenseList { items: Expense[]; total_kobo: number; by_category: Array<[string, number]>; categories: string[] }

export interface Supplier { id: number; name: string; phone: string; email: string; address: string; notes: string; purchase_count: number; total_bought_kobo: number; owed_kobo: number }
export interface PurchaseLine { product_name: string; unit: string; quantity: number; base_quantity: number; unit_cost_kobo: number; line_total_kobo: number; batch_no: string; expiry_date: string }
export interface Purchase {
  id: number; purchase_no: string; supplier_id: number | null; supplier_name: string; invoice_ref: string; total_kobo: number; amount_paid_kobo: number; balance_kobo: number;
  note: string; user_name: string; created_at: string; lines: PurchaseLine[]; payments: Array<{ amount_kobo: number; method: string; reference: string; user_name: string; created_at: string }>;
}
export interface PurchaseSummary { id: number; purchase_no: string; supplier_name: string; invoice_ref: string; total_kobo: number; amount_paid_kobo: number; balance_kobo: number; item_count: number; user_name: string; created_at: string }

export interface Batch { id: number; product_id: number; product_name: string; unit: string; batch_no: string; expiry_date: string; quantity_left: number; days_left: number }
export interface RecipeLine { material_id: number; material_name: string; unit: string; quantity: number; cost_kobo: number }
/** `baseline`: protected minimum per item, in base units, as [product_id, qty]. */
export interface HeldSale { id: number; label: string; item_count: number; total_kobo: number; cart_json: string; baseline: Array<[number, number]>; user_name: string; created_at: string }

export interface StatementLine { date: string; kind: string; reference: string; description: string; debit_kobo: number; credit_kobo: number; balance_kobo: number }
export interface Statement { customer_name: string; customer_phone: string; customer_email: string; customer_address: string; from: string; to: string; opening_kobo: number; closing_kobo: number; lines: StatementLine[] }

export interface Flock {
  id: number; code: string; breed: string; house: string; placed_date: string; chicks_placed: number; chick_cost_kobo: number; status: 'active' | 'closed'; closed_date: string; notes: string;
  age_days: number; dead: number; culled: number; sold: number; alive: number; mortality_pct: number; feed_kg: number; latest_weight_kg: number; sold_weight_kg: number; fcr: number;
  costs_kobo: number; revenue_kobo: number; profit_kobo: number; cost_per_bird_kobo: number; cost_per_kg_kobo: number;
}
export interface FlockEntry { id: number; kind: 'log' | 'cost' | 'sale'; date: string; description: string; quantity: number; amount_kobo: number; mortality: number; culls: number; feed_kg: number; avg_weight_kg: number; user_name: string }

export interface BackupStatus { auto: boolean; dir: string; default_dir: string; keep: number; last_auto: string; last_error: string; files: Array<{ name: string; size: number; modified: string }> }

/** Sales history of one product, stock lot by stock lot (see item_sales.rs). */
export interface ItemTotals { receipts: number; qty_sold: number; sales_kobo: number; cost_kobo: number; profit_kobo: number }
export interface StockAddition { at: string; movement_type: string; qty: number; unit_label: string; unit_qty: number; unit_cost_kobo: number; user_name: string; note: string }
export interface StockRun {
  start_movement_id: number; end_movement_id: number | null; started_at: string; ended_at: string | null; finished: boolean;
  carried_in: number; added_qty: number; additions: StockAddition[]; other_out: number; left_qty: number; totals: ItemTotals;
}
export interface ProductRuns { product: { id: number; name: string; unit: string; kind: Kind; stock_qty: number; track_stock: boolean }; runs: StockRun[] }
export interface ItemSaleLine {
  receipt_id: number; receipt_no: string; created_at: string; cashier_name: string; customer_name: string; sold_as: string;
  quantity: number; returned_qty: number; base_qty: number; unit_price_kobo: number; sales_kobo: number; cost_kobo: number; profit_kobo: number;
}
export interface ProductSales { lines: ItemSaleLine[]; totals: ItemTotals }
