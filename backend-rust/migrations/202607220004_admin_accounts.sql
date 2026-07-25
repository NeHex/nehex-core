CREATE TABLE IF NOT EXISTS admin_account (
    id BIGSERIAL PRIMARY KEY,
    account VARCHAR(255) NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    role VARCHAR(40) NOT NULL DEFAULT 'viewer',
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT chk_admin_account_role CHECK (
        role IN ('super_admin', 'editor', 'moderator', 'media_manager', 'operator', 'viewer')
    )
);

CREATE INDEX IF NOT EXISTS idx_admin_account_role_enabled
    ON admin_account (role, enabled, id);

INSERT INTO admin_account (account, password_hash, role, enabled)
SELECT account.setting_content, password.setting_content, 'super_admin', TRUE
FROM settings account
JOIN settings password ON password.setting_key = 'user_account_password'
WHERE account.setting_key = 'user_account'
  AND COALESCE(account.setting_content, '') <> ''
  AND COALESCE(password.setting_content, '') <> ''
ON CONFLICT (account) DO NOTHING;
