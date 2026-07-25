CREATE TABLE IF NOT EXISTS backup_restore_job (
    id UUID PRIMARY KEY,
    source_filename VARCHAR(255) NOT NULL,
    safety_backup_filename VARCHAR(255),
    requested_by VARCHAR(255) NOT NULL,
    status VARCHAR(20) NOT NULL,
    error_message TEXT,
    started_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    finished_at TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_backup_restore_job_started_at
    ON backup_restore_job (started_at DESC, id);

ALTER TABLE backup_restore_job DROP CONSTRAINT IF EXISTS chk_backup_restore_job_status;
ALTER TABLE backup_restore_job ADD CONSTRAINT chk_backup_restore_job_status
    CHECK (status IN ('running', 'succeeded', 'failed'));
