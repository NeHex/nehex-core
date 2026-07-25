CREATE TABLE IF NOT EXISTS background_job (
    id UUID PRIMARY KEY,
    job_type VARCHAR(80) NOT NULL,
    status VARCHAR(20) NOT NULL DEFAULT 'queued',
    requested_by VARCHAR(255) NOT NULL,
    progress SMALLINT NOT NULL DEFAULT 0,
    result JSONB,
    error_message TEXT,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    started_at TIMESTAMP,
    finished_at TIMESTAMP,
    CONSTRAINT chk_background_job_status CHECK (
        status IN ('queued', 'running', 'succeeded', 'failed', 'cancelled')
    ),
    CONSTRAINT chk_background_job_progress CHECK (progress BETWEEN 0 AND 100)
);

CREATE INDEX IF NOT EXISTS idx_background_job_status_created
    ON background_job (status, created_at DESC, id);
CREATE INDEX IF NOT EXISTS idx_background_job_requester_created
    ON background_job (requested_by, created_at DESC, id);
