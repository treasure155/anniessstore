-- Migration 007 (v3.7.0): one activity log for edits, changes and corrections
-- that were not recorded anywhere before (item edits and price changes,
-- customers, staff, settings, categories, payment methods, expenses,
-- suppliers, payments taken later, pickup status, licence). Stock movements,
-- voids, returns, held-receipt changes, imports and security events already
-- have their own tables and are read from there. Only adds a table.
CREATE TABLE IF NOT EXISTS activity_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  area TEXT NOT NULL,
  action TEXT NOT NULL,
  entity_id INTEGER,
  entity_name TEXT NOT NULL DEFAULT '',
  summary TEXT NOT NULL DEFAULT '',
  changes TEXT NOT NULL DEFAULT '',
  user_name TEXT NOT NULL DEFAULT '',
  user_role TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX IF NOT EXISTS idx_activity_log_created_at ON activity_log(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_activity_log_area ON activity_log(area);
