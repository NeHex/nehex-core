ALTER TABLE article
    ADD COLUMN IF NOT EXISTS scheduled_publish_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_by VARCHAR(255);

ALTER TABLE daily
    ADD COLUMN IF NOT EXISTS status BIGINT NOT NULL DEFAULT 1,
    ADD COLUMN IF NOT EXISTS scheduled_publish_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_by VARCHAR(255);

ALTER TABLE album
    ADD COLUMN IF NOT EXISTS status BIGINT NOT NULL DEFAULT 1,
    ADD COLUMN IF NOT EXISTS scheduled_publish_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_by VARCHAR(255);

ALTER TABLE singlepage
    ADD COLUMN IF NOT EXISTS scheduled_publish_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_by VARCHAR(255);

ALTER TABLE project
    ADD COLUMN IF NOT EXISTS scheduled_publish_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMP,
    ADD COLUMN IF NOT EXISTS deleted_by VARCHAR(255);

CREATE TABLE IF NOT EXISTS content_version (
    id BIGSERIAL PRIMARY KEY,
    resource_type VARCHAR(40) NOT NULL,
    resource_id BIGINT NOT NULL,
    action VARCHAR(20) NOT NULL,
    snapshot JSONB NOT NULL,
    actor VARCHAR(255),
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT chk_content_version_resource CHECK (
        resource_type IN ('article', 'daily', 'album', 'page', 'project')
    ),
    CONSTRAINT chk_content_version_action CHECK (
        action IN ('update', 'delete', 'restore')
    )
);

CREATE INDEX IF NOT EXISTS idx_content_version_resource
    ON content_version (resource_type, resource_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_article_public_lifecycle
    ON article (status, scheduled_publish_at, deleted_at, "lastEditTime" DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_daily_public_lifecycle
    ON daily (status, scheduled_publish_at, deleted_at, create_time DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_album_public_lifecycle
    ON album (status, scheduled_publish_at, deleted_at, update_time DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_singlepage_public_lifecycle
    ON singlepage (status, scheduled_publish_at, deleted_at, sort, id);
CREATE INDEX IF NOT EXISTS idx_project_public_lifecycle
    ON project (status, scheduled_publish_at, deleted_at, sort, id);

CREATE OR REPLACE FUNCTION capture_content_version()
RETURNS TRIGGER AS $$
DECLARE
    resource_name TEXT := TG_ARGV[0];
    old_payload JSONB := to_jsonb(OLD);
    new_payload JSONB;
    actor_name TEXT := NULLIF(current_setting('nehex.actor', TRUE), '');
BEGIN
    IF TG_OP = 'UPDATE' THEN
        new_payload := to_jsonb(NEW);
        IF (old_payload - ARRAY['read', 'like_count', 'lastEditTime', 'update_time'])
            IS NOT DISTINCT FROM
           (new_payload - ARRAY['read', 'like_count', 'lastEditTime', 'update_time']) THEN
            RETURN NEW;
        END IF;
    END IF;

    INSERT INTO content_version (resource_type, resource_id, action, snapshot, actor)
    VALUES (
        resource_name,
        OLD.id,
        CASE
            WHEN TG_OP = 'DELETE' OR (TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL)
                THEN 'delete'
            ELSE 'update'
        END,
        old_payload,
        actor_name
    );

    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_article_content_version ON article;
CREATE TRIGGER trg_article_content_version
BEFORE UPDATE OR DELETE ON article
FOR EACH ROW EXECUTE FUNCTION capture_content_version('article');

DROP TRIGGER IF EXISTS trg_daily_content_version ON daily;
CREATE TRIGGER trg_daily_content_version
BEFORE UPDATE OR DELETE ON daily
FOR EACH ROW EXECUTE FUNCTION capture_content_version('daily');

DROP TRIGGER IF EXISTS trg_album_content_version ON album;
CREATE TRIGGER trg_album_content_version
BEFORE UPDATE OR DELETE ON album
FOR EACH ROW EXECUTE FUNCTION capture_content_version('album');

DROP TRIGGER IF EXISTS trg_singlepage_content_version ON singlepage;
CREATE TRIGGER trg_singlepage_content_version
BEFORE UPDATE OR DELETE ON singlepage
FOR EACH ROW EXECUTE FUNCTION capture_content_version('page');

DROP TRIGGER IF EXISTS trg_project_content_version ON project;
CREATE TRIGGER trg_project_content_version
BEFORE UPDATE OR DELETE ON project
FOR EACH ROW EXECUTE FUNCTION capture_content_version('project');
