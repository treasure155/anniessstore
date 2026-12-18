-- Migration 009 (Annies Cosmetics 1.0.4): the shop now also sells men's clothing.
-- Adds the clothing categories to an existing shop. A category that already
-- exists (any capitals) is left as it is; nothing is changed or removed.
INSERT OR IGNORE INTO categories(name, sort_order) VALUES
  ('Male Trousers', 200),
  ('Male Singlet', 201),
  ('Male Boxers - Shorts', 202),
  ('Male T-shirt', 203);
