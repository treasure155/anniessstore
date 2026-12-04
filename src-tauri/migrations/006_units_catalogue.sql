-- Migration 006 (v3.6.0): selling units per item, brand/variant/size, a
-- product catalogue, a richer stock ledger, held-receipt baselines per item
-- and an import log. Only adds tables and columns; nothing is deleted.

-- ---------------------------------------------------------------- items: brand, variant, size
ALTER TABLE products ADD COLUMN brand TEXT NOT NULL DEFAULT '';
ALTER TABLE products ADD COLUMN variant TEXT NOT NULL DEFAULT '';
ALTER TABLE products ADD COLUMN size TEXT NOT NULL DEFAULT '';

-- ---------------------------------------------------------------- selling units
-- Stock is always kept in the item's base unit (products.unit). Each extra
-- selling unit says how many base units it holds (factor), e.g. a carton of
-- Indomie = 40 packets, a bag of rice = 228 cups, a half custard = 9.5 cups.
CREATE TABLE IF NOT EXISTS product_units (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  product_id INTEGER NOT NULL REFERENCES products(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  factor REAL NOT NULL CHECK(factor > 0),
  -- 0 = base price × factor
  price_kobo INTEGER NOT NULL DEFAULT 0 CHECK(price_kobo >= 0),
  wholesale_price_kobo INTEGER NOT NULL DEFAULT 0 CHECK(wholesale_price_kobo >= 0),
  wholesale_min_qty REAL NOT NULL DEFAULT 0 CHECK(wholesale_min_qty >= 0),
  barcode TEXT NOT NULL DEFAULT '',
  is_purchase INTEGER NOT NULL DEFAULT 0 CHECK(is_purchase IN (0,1)),
  sort_order INTEGER NOT NULL DEFAULT 0,
  active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1)),
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX IF NOT EXISTS idx_product_units_product ON product_units(product_id, sort_order);
CREATE INDEX IF NOT EXISTS idx_product_units_barcode ON product_units(barcode) WHERE barcode <> '';

-- Existing cartons/packs become the item's purchase unit.
INSERT INTO product_units(product_id, name, factor, price_kobo, is_purchase, sort_order)
  SELECT id, pack_unit, pack_size, pack_price_kobo, 1, 0 FROM products WHERE pack_unit <> '' AND pack_size > 1;

-- ---------------------------------------------------------------- history keeps the conversion used
ALTER TABLE receipt_items ADD COLUMN unit_id INTEGER;
ALTER TABLE receipt_items ADD COLUMN unit_factor REAL NOT NULL DEFAULT 1;
UPDATE receipt_items SET unit_factor = base_quantity / quantity WHERE quantity > 0 AND base_quantity > 0;
ALTER TABLE purchase_items ADD COLUMN unit_factor REAL NOT NULL DEFAULT 1;
UPDATE purchase_items SET unit_factor = base_quantity / quantity WHERE quantity > 0 AND base_quantity > 0;

-- ---------------------------------------------------------------- stock ledger detail
ALTER TABLE stock_movements ADD COLUMN unit_label TEXT NOT NULL DEFAULT '';
ALTER TABLE stock_movements ADD COLUMN unit_qty REAL NOT NULL DEFAULT 0;
ALTER TABLE stock_movements ADD COLUMN reason TEXT NOT NULL DEFAULT '';
ALTER TABLE stock_movements ADD COLUMN reference TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS idx_movements_product_time ON stock_movements(product_id, created_at);

-- ---------------------------------------------------------------- held receipts: per-item minimum
ALTER TABLE held_sale_audit ADD COLUMN original_qty REAL NOT NULL DEFAULT 0;
ALTER TABLE held_sale_audit ADD COLUMN unit_label TEXT NOT NULL DEFAULT '';
ALTER TABLE held_sale_audit ADD COLUMN receipt_no TEXT NOT NULL DEFAULT '';

-- ---------------------------------------------------------------- catalogue (a list to pick names from, not stock)
CREATE TABLE IF NOT EXISTS catalogue_items (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  category TEXT NOT NULL DEFAULT '',
  -- '' or 'rice' (bag / custard / cup units)
  preset TEXT NOT NULL DEFAULT '',
  builtin INTEGER NOT NULL DEFAULT 0 CHECK(builtin IN (0,1)),
  -- the original built-in name, so a renamed entry is not added back
  builtin_key TEXT NOT NULL DEFAULT '',
  active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1)),
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE UNIQUE INDEX IF NOT EXISTS ux_catalogue_name ON catalogue_items(name COLLATE NOCASE);

-- ---------------------------------------------------------------- Excel imports
CREATE TABLE IF NOT EXISTS import_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  file_name TEXT NOT NULL DEFAULT '',
  created_count INTEGER NOT NULL DEFAULT 0,
  updated_count INTEGER NOT NULL DEFAULT 0,
  skipped_count INTEGER NOT NULL DEFAULT 0,
  opening_stock_count INTEGER NOT NULL DEFAULT 0,
  user_name TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
