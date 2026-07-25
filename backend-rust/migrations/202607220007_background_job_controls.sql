ALTER TABLE background_job
    ADD COLUMN IF NOT EXISTS attempt_count SMALLINT NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS max_attempts SMALLINT NOT NULL DEFAULT 1,
    ADD COLUMN IF NOT EXISTS dedupe_key VARCHAR(255);

ALTER TABLE background_job
    DROP CONSTRAINT IF EXISTS chk_background_job_attempt_count;
ALTER TABLE background_job
    ADD CONSTRAINT chk_background_job_attempt_count
    CHECK (attempt_count >= 0 AND max_attempts BETWEEN 1 AND 10 AND attempt_count <= max_attempts);

CREATE UNIQUE INDEX IF NOT EXISTS uq_background_job_active_dedupe
    ON background_job (dedupe_key)
    WHERE dedupe_key IS NOT NULL AND status IN ('queued', 'running');
