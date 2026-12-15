-- 清理冗余索引并补齐外键索引：
-- 1) idx_usage_logs_ts (ts DESC) 已被 idx_usage_logs_ts_id (ts DESC, id DESC) 前缀覆盖；
-- 2) 为 ON DELETE CASCADE 外键列补索引，避免删除上游/密钥时全表扫描。
DROP INDEX IF EXISTS idx_usage_logs_ts;

CREATE INDEX IF NOT EXISTS idx_model_routes_upstream ON model_routes (upstream_id);
CREATE INDEX IF NOT EXISTS idx_price_rules_upstream ON price_rules (upstream_id);
CREATE INDEX IF NOT EXISTS idx_idempotency_keys_key ON idempotency_keys (key_id);
