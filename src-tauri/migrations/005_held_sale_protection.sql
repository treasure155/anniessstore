-- v3.5.0: Held-sale edit protection and immutable activity log.
ALTER TABLE held_sales ADD COLUMN baseline_json TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS held_sale_audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  held_sale_id INTEGER NOT NULL,
  receipt_label TEXT NOT NULL DEFAULT '',
  product_id INTEGER NOT NULL,
  product_name TEXT NOT NULL DEFAULT '',
  sell_as TEXT NOT NULL DEFAULT 'unit',
  previous_qty REAL NOT NULL,
  new_qty REAL NOT NULL,
  action TEXT NOT NULL CHECK(action IN ('increase','decrease','authorized_decrease','note','price_change','discount_change','customer_change','label_change','deleted','completed','created','saved')),
  username TEXT NOT NULL DEFAULT '',
  authorized_by TEXT NOT NULL DEFAULT '',
  note TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
ALTER TABLE held_sale_audit ADD COLUMN change_detail TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS idx_held_sale_audit_sale ON held_sale_audit(held_sale_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_held_sale_audit_created ON held_sale_audit(created_at DESC);
CREATE TABLE IF NOT EXISTS held_sale_reset_tokens (
  token_hash TEXT PRIMARY KEY,
  used_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
