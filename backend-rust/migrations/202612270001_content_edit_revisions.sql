-- A constant initial value avoids rewriting existing tables. Revisions are
-- compared within a single row, and all inserts (including backup restores)
-- get a fresh value even if the input record has no revision.
ALTER TABLE article ADD COLUMN edit_revision UUID NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000';
ALTER TABLE album ADD COLUMN edit_revision UUID NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000';
ALTER TABLE comment ADD COLUMN edit_revision UUID NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000';

CREATE FUNCTION assign_edit_revision() RETURNS TRIGGER AS $$
BEGIN
    NEW.edit_revision := gen_random_uuid();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

-- Count-only writes must not invalidate an editor's version. Run after the
-- existing content_version triggers so they compare only the edited fields.
CREATE TRIGGER trg_article_edit_revision
BEFORE INSERT OR UPDATE OF title, "articleTopImage", ai_summary, class, create_time,
    "lastEditTime", tag, top, status, content, scheduled_publish_at, deleted_at, deleted_by
ON article FOR EACH ROW EXECUTE FUNCTION assign_edit_revision();

CREATE TRIGGER trg_album_edit_revision
BEFORE INSERT OR UPDATE OF title, cover, class, img_urls, create_time, update_time,
    status, scheduled_publish_at, deleted_at, deleted_by
ON album FOR EACH ROW EXECUTE FUNCTION assign_edit_revision();

CREATE TRIGGER trg_comment_edit_revision
BEFORE INSERT OR UPDATE OF parent_id, target_type, target_id, content, nickname,
    email, website, status, is_admin, ip, create_time, update_time
ON comment FOR EACH ROW EXECUTE FUNCTION assign_edit_revision();
