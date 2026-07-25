CREATE TABLE IF NOT EXISTS audit_log (
    id BIGSERIAL PRIMARY KEY,
    actor VARCHAR(255) NOT NULL,
    source_ip VARCHAR(64),
    method VARCHAR(12) NOT NULL,
    resource VARCHAR(1200) NOT NULL,
    action VARCHAR(80) NOT NULL,
    success BOOLEAN NOT NULL,
    status_code INTEGER NOT NULL,
    request_id VARCHAR(128),
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_audit_log_created_at ON audit_log (created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_audit_log_actor_time ON audit_log (actor, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_audit_log_resource_time ON audit_log (resource, created_at DESC, id DESC);

CREATE OR REPLACE FUNCTION prevent_audit_log_mutation() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'audit_log rows are append-only';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS audit_log_prevent_update_delete ON audit_log;
CREATE TRIGGER audit_log_prevent_update_delete
BEFORE UPDATE OR DELETE ON audit_log
FOR EACH ROW EXECUTE FUNCTION prevent_audit_log_mutation();
