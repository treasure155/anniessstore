-- Migration 008 (v3.9.0): link to the business's online store.
-- Online orders are recorded as ordinary receipts; this table remembers which
-- online order became which receipt, so an order is never recorded twice, and
-- holds the answer for the store until the store confirms it received it.
-- Only adds a table, a payment method and settings.
CREATE TABLE IF NOT EXISTS online_orders (
  order_id TEXT PRIMARY KEY,
  order_number TEXT NOT NULL DEFAULT '',
  receipt_id INTEGER REFERENCES receipts(id) ON DELETE SET NULL,
  receipt_no TEXT NOT NULL DEFAULT '',
  applied_lines INTEGER NOT NULL DEFAULT 0,
  short_lines INTEGER NOT NULL DEFAULT 0,
  result_json TEXT NOT NULL,
  received_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  acked_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_online_orders_unacked ON online_orders(acked_at);

-- Payments for online orders are taken by the website (Paystack / wallet).
-- Hidden from the till's payment buttons; it only appears on online receipts.
INSERT OR IGNORE INTO payment_methods(name, active, sort_order) VALUES ('Online store', 0, 99);

INSERT OR IGNORE INTO settings(key, value) VALUES
  ('online_store_enabled', '0'),
  ('online_store_url', ''),
  ('online_store_key', ''),
  ('online_store_interval_min', '60'),
  ('online_store_last_sync', ''),
  ('online_store_last_result', ''),
  ('online_store_last_error', '');
