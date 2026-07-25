CREATE INDEX IF NOT EXISTS idx_article_public_order
    ON article (top DESC, "lastEditTime" DESC, id DESC)
    INCLUDE (scheduled_publish_at)
    WHERE status = 1 AND deleted_at IS NULL;
