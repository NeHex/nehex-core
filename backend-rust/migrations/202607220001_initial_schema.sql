DO $$ BEGIN
    CREATE TYPE setting_type AS ENUM ('string', 'int', 'float', 'boolean', 'json');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;
DO $$ BEGIN
    CREATE TYPE friend_apply_status AS ENUM ('pending', 'approved', 'rejected', 'blocked');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;
DO $$ BEGIN
    CREATE TYPE mail_log_status AS ENUM ('success', 'failed');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

CREATE TABLE IF NOT EXISTS settings (
    setting_key VARCHAR(100) PRIMARY KEY,
    setting_type setting_type NOT NULL DEFAULT 'string',
    setting_content TEXT,
    description VARCHAR(255),
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS article (
    id BIGSERIAL PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    "articleTopImage" VARCHAR(500),
    ai_summary TEXT,
    class VARCHAR(100) NOT NULL,
    read BIGINT NOT NULL DEFAULT 0,
    like_count BIGINT NOT NULL DEFAULT 0,
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "lastEditTime" TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    tag VARCHAR(255),
    top BIGINT NOT NULL DEFAULT 0,
    status BIGINT NOT NULL DEFAULT 1,
    content TEXT
);

CREATE TABLE IF NOT EXISTS singlepage (
    id BIGSERIAL PRIMARY KEY,
    page_key VARCHAR(120) NOT NULL UNIQUE,
    title VARCHAR(255) NOT NULL,
    cover_image VARCHAR(500),
    content TEXT,
    sort BIGINT NOT NULL DEFAULT 0,
    status BIGINT NOT NULL DEFAULT 1,
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS daily (
    id BIGSERIAL PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    content TEXT,
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    weather VARCHAR(50),
    daily_type VARCHAR(20) NOT NULL DEFAULT 'note',
    kuma_movie_id BIGINT
);

CREATE TABLE IF NOT EXISTS project (
    id BIGSERIAL PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    cover VARCHAR(500),
    category VARCHAR(120),
    description VARCHAR(1000),
    content TEXT,
    tech_stack VARCHAR(500),
    project_url VARCHAR(1000),
    github_url VARCHAR(1000),
    sort BIGINT NOT NULL DEFAULT 0,
    status BIGINT NOT NULL DEFAULT 1,
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS album (
    id BIGSERIAL PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    cover VARCHAR(500),
    class VARCHAR(100) NOT NULL,
    like_count BIGINT NOT NULL DEFAULT 0,
    img_urls TEXT,
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS friends (
    id BIGSERIAL PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    description VARCHAR(500),
    category VARCHAR(100) NOT NULL,
    favicon VARCHAR(500),
    url VARCHAR(500) NOT NULL UNIQUE,
    status VARCHAR(20) NOT NULL DEFAULT 'ok',
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS comment (
    id BIGSERIAL PRIMARY KEY,
    parent_id BIGINT NOT NULL DEFAULT 0,
    target_type VARCHAR(20) NOT NULL,
    target_id BIGINT NOT NULL,
    content TEXT NOT NULL,
    nickname VARCHAR(100) NOT NULL,
    email VARCHAR(255),
    website VARCHAR(255),
    like_count BIGINT NOT NULL DEFAULT 0,
    status BIGINT NOT NULL DEFAULT 1,
    is_admin BIGINT NOT NULL DEFAULT 0,
    ip VARCHAR(50),
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS friend_apply (
    id BIGSERIAL PRIMARY KEY,
    site_title VARCHAR(255) NOT NULL,
    site_url VARCHAR(500) NOT NULL,
    site_description VARCHAR(1000),
    site_icon VARCHAR(500),
    contact VARCHAR(255),
    status friend_apply_status NOT NULL DEFAULT 'pending',
    ip VARCHAR(50),
    user_agent VARCHAR(255),
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS mail_log (
    id BIGSERIAL PRIMARY KEY,
    category VARCHAR(40) NOT NULL DEFAULT 'unknown',
    template_key VARCHAR(40) NOT NULL DEFAULT 'custom',
    to_email VARCHAR(255) NOT NULL,
    subject VARCHAR(255) NOT NULL,
    body TEXT NOT NULL,
    status mail_log_status NOT NULL DEFAULT 'success',
    error_message TEXT,
    trigger_comment_id BIGINT,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    sent_at TIMESTAMP
);

CREATE TABLE IF NOT EXISTS media_folder (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(120) NOT NULL UNIQUE,
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS media_image (
    id BIGSERIAL PRIMARY KEY,
    folder_id BIGINT REFERENCES media_folder(id) ON DELETE SET NULL,
    provider VARCHAR(40) NOT NULL DEFAULT 'local',
    storage_key VARCHAR(800) NOT NULL,
    url VARCHAR(1200) NOT NULL,
    file_name VARCHAR(255),
    content_type VARCHAR(120),
    size_bytes BIGINT NOT NULL DEFAULT 0,
    is_public BOOLEAN NOT NULL DEFAULT FALSE,
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(provider, storage_key)
);

CREATE TABLE IF NOT EXISTS kuma_movie (
    id BIGSERIAL PRIMARY KEY,
    provider VARCHAR(20) NOT NULL,
    movie_id VARCHAR(120) NOT NULL,
    watch_status VARCHAR(20) NOT NULL DEFAULT 'want',
    cover VARCHAR(1200),
    title VARCHAR(500) NOT NULL,
    years VARCHAR(120),
    score VARCHAR(60),
    description TEXT,
    source_url VARCHAR(1200),
    create_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(provider, movie_id)
);

CREATE TABLE IF NOT EXISTS content_change_log (
    seq BIGSERIAL PRIMARY KEY,
    event_type VARCHAR(40) NOT NULL DEFAULT 'content.updated',
    resource VARCHAR(40) NOT NULL,
    action VARCHAR(20) NOT NULL,
    ids JSONB NOT NULL DEFAULT '[]'::jsonb,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

DO $$
DECLARE
    constraint_name TEXT;
BEGIN
    SELECT conname INTO constraint_name
    FROM pg_constraint
    WHERE conrelid = 'media_image'::regclass
      AND contype = 'f'
      AND confrelid = 'media_folder'::regclass
    LIMIT 1;
    IF constraint_name IS NOT NULL THEN
        EXECUTE format('ALTER TABLE media_image DROP CONSTRAINT %I', constraint_name);
    END IF;
END $$;

DO $$
DECLARE
    item RECORD;
BEGIN
    FOR item IN
        SELECT * FROM (VALUES
            ('article','top'), ('article','status'),
            ('singlepage','status'), ('project','status'),
            ('comment','status'), ('comment','is_admin')
        ) AS targets(table_name, column_name)
    LOOP
        IF EXISTS (
            SELECT 1 FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = item.table_name
              AND column_name = item.column_name
              AND data_type = 'boolean'
        ) THEN
            EXECUTE format(
                'ALTER TABLE %I ALTER COLUMN %I DROP DEFAULT',
                item.table_name, item.column_name
            );
            EXECUTE format(
                'ALTER TABLE %I ALTER COLUMN %I TYPE BIGINT USING (CASE WHEN %I THEN 1 ELSE 0 END)',
                item.table_name, item.column_name, item.column_name
            );
            EXECUTE format(
                'ALTER TABLE %I ALTER COLUMN %I SET DEFAULT %s',
                item.table_name,
                item.column_name,
                CASE
                    WHEN item.column_name = 'status' THEN '1'
                    ELSE '0'
                END
            );
        END IF;
    END LOOP;
END $$;

DO $$
DECLARE
    item RECORD;
BEGIN
    FOR item IN
        SELECT * FROM (VALUES
            ('article','id'), ('article','read'), ('article','like_count'),
            ('article','top'), ('article','status'), ('daily','id'),
            ('daily','kuma_movie_id'), ('album','id'), ('album','like_count'),
            ('singlepage','id'), ('singlepage','sort'), ('singlepage','status'),
            ('project','id'), ('project','sort'), ('project','status'),
            ('friends','id'), ('friend_apply','id'), ('comment','id'),
            ('comment','parent_id'), ('comment','target_id'), ('comment','like_count'),
            ('comment','status'), ('comment','is_admin'), ('mail_log','id'),
            ('mail_log','trigger_comment_id'), ('media_image','folder_id'),
            ('media_image','id'), ('media_image','size_bytes'), ('media_folder','id'),
            ('kuma_movie','id')
        ) AS targets(table_name, column_name)
    LOOP
        IF EXISTS (
            SELECT 1 FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = item.table_name
              AND column_name = item.column_name
              AND data_type = 'integer'
        ) THEN
            EXECUTE format(
                'ALTER TABLE %I ALTER COLUMN %I TYPE BIGINT USING %I::BIGINT',
                item.table_name, item.column_name, item.column_name
            );
        END IF;
    END LOOP;
END $$;

ALTER TABLE article ADD COLUMN IF NOT EXISTS like_count BIGINT NOT NULL DEFAULT 0;
ALTER TABLE article ADD COLUMN IF NOT EXISTS status BIGINT NOT NULL DEFAULT 1;
ALTER TABLE article ADD COLUMN IF NOT EXISTS ai_summary TEXT;
ALTER TABLE article ADD COLUMN IF NOT EXISTS create_time TIMESTAMP;
UPDATE article SET create_time = "lastEditTime" WHERE create_time IS NULL;
ALTER TABLE article ALTER COLUMN create_time SET DEFAULT CURRENT_TIMESTAMP;
ALTER TABLE article ALTER COLUMN create_time SET NOT NULL;
ALTER TABLE comment ADD COLUMN IF NOT EXISTS is_admin BIGINT NOT NULL DEFAULT 0;
ALTER TABLE daily ADD COLUMN IF NOT EXISTS daily_type VARCHAR(20) NOT NULL DEFAULT 'note';
ALTER TABLE daily ADD COLUMN IF NOT EXISTS kuma_movie_id BIGINT;
ALTER TABLE kuma_movie ADD COLUMN IF NOT EXISTS watch_status VARCHAR(20) NOT NULL DEFAULT 'want';
ALTER TABLE media_image ADD COLUMN IF NOT EXISTS is_public BOOLEAN NOT NULL DEFAULT FALSE;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'media_image'::regclass
          AND contype = 'f'
          AND confrelid = 'media_folder'::regclass
    ) THEN
        ALTER TABLE media_image
            ADD CONSTRAINT media_image_folder_id_fkey
            FOREIGN KEY (folder_id) REFERENCES media_folder(id) ON DELETE SET NULL;
    END IF;
END $$;

CREATE INDEX IF NOT EXISTS idx_comment_target_status_time ON comment (target_type,target_id,status,create_time,id);
CREATE INDEX IF NOT EXISTS idx_comment_ip_time ON comment (ip,create_time);
CREATE INDEX IF NOT EXISTS idx_album_update_time ON album (update_time,id);
CREATE INDEX IF NOT EXISTS idx_daily_create_time ON daily (create_time,id);
CREATE INDEX IF NOT EXISTS idx_singlepage_status_sort ON singlepage (status,sort,id);
CREATE INDEX IF NOT EXISTS idx_project_status_sort ON project (status,sort,id);
CREATE INDEX IF NOT EXISTS idx_friends_status_time ON friends (status,create_time,id);
CREATE INDEX IF NOT EXISTS idx_friend_apply_status_time ON friend_apply (status,create_time,id);
CREATE INDEX IF NOT EXISTS idx_friend_apply_url_time ON friend_apply (site_url,create_time,id);
CREATE INDEX IF NOT EXISTS idx_mail_log_status_time ON mail_log (status,created_at,id);
CREATE INDEX IF NOT EXISTS idx_mail_log_comment ON mail_log (trigger_comment_id,created_at,id);
CREATE INDEX IF NOT EXISTS idx_media_folder_create_time ON media_folder (create_time,id);
CREATE INDEX IF NOT EXISTS idx_media_image_folder_time ON media_image (folder_id,create_time,id);
CREATE INDEX IF NOT EXISTS idx_media_image_public_key ON media_image (storage_key) WHERE is_public = TRUE;
CREATE INDEX IF NOT EXISTS idx_kuma_movie_create_time ON kuma_movie (create_time,id);
CREATE INDEX IF NOT EXISTS idx_content_change_log_resource_seq ON content_change_log (resource,seq);

ALTER TABLE comment DROP CONSTRAINT IF EXISTS chk_comment_parent_nonnegative;
ALTER TABLE comment ADD CONSTRAINT chk_comment_parent_nonnegative CHECK (parent_id >= 0);
ALTER TABLE comment DROP CONSTRAINT IF EXISTS chk_comment_target_positive;
ALTER TABLE comment ADD CONSTRAINT chk_comment_target_positive CHECK (target_id >= 0);
ALTER TABLE media_image DROP CONSTRAINT IF EXISTS chk_media_size_nonnegative;
ALTER TABLE media_image ADD CONSTRAINT chk_media_size_nonnegative CHECK (size_bytes >= 0);
