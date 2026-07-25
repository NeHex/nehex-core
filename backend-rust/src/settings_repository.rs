use std::collections::HashMap;

use sqlx::{PgPool, Row};

use crate::error::{AppError, AppResult};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SettingKey(&'static str);

impl SettingKey {
    pub const fn new(value: &'static str) -> Self {
        Self(value)
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

pub mod keys {
    use super::SettingKey;

    pub const SITE_TITLE: SettingKey = SettingKey::new("site_title");
    pub const SITE_URL: SettingKey = SettingKey::new("site_url");
    pub const SITE_LANGUAGE: SettingKey = SettingKey::new("site_language");

    pub const OBJECT_STORAGE_PROVIDER: SettingKey = SettingKey::new("object_storage_provider");
    pub const OBJECT_STORAGE_ENABLED: SettingKey = SettingKey::new("object_storage_enabled");
    pub const OBJECT_STORAGE_PUBLIC_BASE_URL: SettingKey =
        SettingKey::new("object_storage_public_base_url");
    pub const OBJECT_STORAGE_LOCAL_ROOT: SettingKey = SettingKey::new("object_storage_local_root");
    pub const OBJECT_STORAGE_LOCAL_PATH_RULE: SettingKey =
        SettingKey::new("object_storage_local_path_rule");
    pub const OBJECT_STORAGE_R2_ENDPOINT: SettingKey =
        SettingKey::new("object_storage_r2_endpoint");
    pub const OBJECT_STORAGE_R2_BUCKET: SettingKey = SettingKey::new("object_storage_r2_bucket");
    pub const OBJECT_STORAGE_R2_ACCESS_KEY_ID: SettingKey =
        SettingKey::new("object_storage_r2_access_key_id");
    pub const OBJECT_STORAGE_R2_SECRET_ACCESS_KEY: SettingKey =
        SettingKey::new("object_storage_r2_secret_access_key");
    pub const OBJECT_STORAGE_R2_REGION: SettingKey = SettingKey::new("object_storage_r2_region");
    pub const OBJECT_STORAGE_S3_ENDPOINT: SettingKey =
        SettingKey::new("object_storage_s3_endpoint");
    pub const OBJECT_STORAGE_S3_BUCKET: SettingKey = SettingKey::new("object_storage_s3_bucket");
    pub const OBJECT_STORAGE_S3_ACCESS_KEY_ID: SettingKey =
        SettingKey::new("object_storage_s3_access_key_id");
    pub const OBJECT_STORAGE_S3_SECRET_ACCESS_KEY: SettingKey =
        SettingKey::new("object_storage_s3_secret_access_key");
    pub const OBJECT_STORAGE_S3_REGION: SettingKey = SettingKey::new("object_storage_s3_region");
    pub const OBJECT_STORAGE_HI168_S3_ENDPOINT: SettingKey =
        SettingKey::new("object_storage_hi168_s3_endpoint");
    pub const OBJECT_STORAGE_HI168_S3_BUCKET: SettingKey =
        SettingKey::new("object_storage_hi168_s3_bucket");
    pub const OBJECT_STORAGE_HI168_S3_ACCESS_KEY_ID: SettingKey =
        SettingKey::new("object_storage_hi168_s3_access_key_id");
    pub const OBJECT_STORAGE_HI168_S3_SECRET_ACCESS_KEY: SettingKey =
        SettingKey::new("object_storage_hi168_s3_secret_access_key");
    pub const OBJECT_STORAGE_HI168_S3_REGION: SettingKey =
        SettingKey::new("object_storage_hi168_s3_region");
    pub const OBJECT_STORAGE_ALIYUN_OSS_ENDPOINT: SettingKey =
        SettingKey::new("object_storage_aliyun_oss_endpoint");
    pub const OBJECT_STORAGE_ALIYUN_OSS_BUCKET: SettingKey =
        SettingKey::new("object_storage_aliyun_oss_bucket");
    pub const OBJECT_STORAGE_ALIYUN_OSS_ACCESS_KEY_ID: SettingKey =
        SettingKey::new("object_storage_aliyun_oss_access_key_id");
    pub const OBJECT_STORAGE_ALIYUN_OSS_SECRET_ACCESS_KEY: SettingKey =
        SettingKey::new("object_storage_aliyun_oss_secret_access_key");
    pub const OBJECT_STORAGE_ALIYUN_OSS_REGION: SettingKey =
        SettingKey::new("object_storage_aliyun_oss_region");

    pub const LEGACY_OBJECT_STORAGE_OSS_ENDPOINT: SettingKey =
        SettingKey::new("object_storage_oss_endpoint");
    pub const LEGACY_OBJECT_STORAGE_OSS_BUCKET: SettingKey =
        SettingKey::new("object_storage_oss_bucket");
    pub const LEGACY_OBJECT_STORAGE_OSS_ACCESS_KEY_ID: SettingKey =
        SettingKey::new("object_storage_oss_access_key_id");
    pub const LEGACY_OBJECT_STORAGE_OSS_SECRET_ACCESS_KEY: SettingKey =
        SettingKey::new("object_storage_oss_secret_access_key");

    pub const AI_ENABLED: SettingKey = SettingKey::new("ai_enabled");
    pub const AI_PROVIDER: SettingKey = SettingKey::new("ai_provider");
    pub const AI_BASE_URL: SettingKey = SettingKey::new("ai_base_url");
    pub const AI_API_KEY: SettingKey = SettingKey::new("ai_api_key");
    pub const AI_MODEL: SettingKey = SettingKey::new("ai_model");
    pub const AI_ARTICLE_SUMMARY_ENABLED: SettingKey =
        SettingKey::new("ai_article_summary_enabled");
    pub const AI_ARTICLE_SUMMARY_PROMPT: SettingKey = SettingKey::new("ai_article_summary_prompt");
    pub const AI_LEGACY_SYSTEM_PROMPT: SettingKey = SettingKey::new("ai_system_prompt");

    pub const MAIL_SMTP_HOST: SettingKey = SettingKey::new("mail_smtp_host");
    pub const MAIL_SMTP_PORT: SettingKey = SettingKey::new("mail_smtp_port");
    pub const MAIL_SMTP_SECURITY: SettingKey = SettingKey::new("mail_smtp_security");
    pub const MAIL_SMTP_USERNAME: SettingKey = SettingKey::new("mail_smtp_username");
    pub const MAIL_SMTP_PASSWORD: SettingKey = SettingKey::new("mail_smtp_password");
    pub const MAIL_SMTP_FROM_EMAIL: SettingKey = SettingKey::new("mail_smtp_from_email");
    pub const MAIL_SMTP_FROM_NAME: SettingKey = SettingKey::new("mail_smtp_from_name");
    pub const MAIL_SMTP_TIMEOUT_SECONDS: SettingKey = SettingKey::new("mail_smtp_timeout_seconds");
    pub const MAIL_NOTIFY_ADMIN_EMAIL: SettingKey = SettingKey::new("mail_notify_admin_email");
    pub const MAIL_NOTIFY_NEW_COMMENT_ENABLED: SettingKey =
        SettingKey::new("mail_notify_new_comment_enabled");
    pub const MAIL_NOTIFY_REPLY_ENABLED: SettingKey = SettingKey::new("mail_notify_reply_enabled");
    pub const MAIL_REPLY_SUBJECT_TEMPLATE: SettingKey =
        SettingKey::new("mail_reply_subject_template");
    pub const MAIL_REPLY_BODY_TEMPLATE: SettingKey = SettingKey::new("mail_reply_body_template");
    pub const MAIL_NEW_COMMENT_SUBJECT_TEMPLATE: SettingKey =
        SettingKey::new("mail_new_comment_subject_template");
    pub const MAIL_NEW_COMMENT_BODY_TEMPLATE: SettingKey =
        SettingKey::new("mail_new_comment_body_template");
}

#[derive(Clone, Debug)]
struct SettingValue {
    setting_type: String,
    content: String,
}

#[derive(Clone, Debug, Default)]
pub struct SettingsSnapshot {
    values: HashMap<String, SettingValue>,
}

impl SettingsSnapshot {
    pub fn optional_string(&self, key: SettingKey) -> Option<String> {
        self.values
            .get(key.as_str())
            .map(|value| value.content.trim().to_string())
            .filter(|value| !value.is_empty())
    }

    pub fn string(&self, key: SettingKey, fallback: &str) -> String {
        self.optional_string(key)
            .unwrap_or_else(|| fallback.to_string())
    }

    pub fn boolean(&self, key: SettingKey, fallback: bool) -> bool {
        let Some(value) = self.values.get(key.as_str()) else {
            return fallback;
        };
        let normalized = value.content.trim().to_ascii_lowercase();
        if value.setting_type == "boolean" {
            return matches!(normalized.as_str(), "1" | "true" | "yes" | "on");
        }
        matches!(normalized.as_str(), "1" | "true" | "yes" | "on")
    }

    pub fn content_map(&self) -> HashMap<String, String> {
        self.values
            .iter()
            .map(|(key, value)| (key.clone(), value.content.clone()))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn from_strings(values: &[(SettingKey, &str)]) -> Self {
        Self {
            values: values
                .iter()
                .map(|(key, value)| {
                    (
                        key.as_str().to_string(),
                        SettingValue {
                            setting_type: "string".to_string(),
                            content: (*value).to_string(),
                        },
                    )
                })
                .collect(),
        }
    }
}

pub async fn load(pool: &PgPool, keys: &[SettingKey]) -> AppResult<SettingsSnapshot> {
    let key_names = keys.iter().map(|key| key.as_str()).collect::<Vec<_>>();
    let rows = sqlx::query(
        r#"
        SELECT setting_key, setting_type::text AS setting_type, setting_content
        FROM settings
        WHERE setting_key = ANY($1)
        "#,
    )
    .bind(key_names)
    .fetch_all(pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to load settings: {error}")))?;

    let mut values = HashMap::with_capacity(rows.len());
    for row in rows {
        let key = row.try_get::<String, _>("setting_key").unwrap_or_default();
        let setting_type = row
            .try_get::<String, _>("setting_type")
            .unwrap_or_else(|_| "string".to_string())
            .to_ascii_lowercase();
        let content = row
            .try_get::<Option<String>, _>("setting_content")
            .ok()
            .flatten()
            .unwrap_or_default();
        values.insert(
            key,
            SettingValue {
                setting_type,
                content,
            },
        );
    }
    Ok(SettingsSnapshot { values })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{SettingValue, SettingsSnapshot, keys};

    #[test]
    fn snapshot_normalizes_strings_and_booleans() {
        let snapshot = SettingsSnapshot {
            values: HashMap::from([
                (
                    keys::SITE_TITLE.as_str().to_string(),
                    SettingValue {
                        setting_type: "string".to_string(),
                        content: "  NeHex  ".to_string(),
                    },
                ),
                (
                    keys::AI_ENABLED.as_str().to_string(),
                    SettingValue {
                        setting_type: "boolean".to_string(),
                        content: "YES".to_string(),
                    },
                ),
            ]),
        };
        assert_eq!(snapshot.string(keys::SITE_TITLE, "fallback"), "NeHex");
        assert!(snapshot.boolean(keys::AI_ENABLED, false));
        assert_eq!(snapshot.string(keys::SITE_URL, "fallback"), "fallback");
        assert_eq!(snapshot.optional_string(keys::SITE_URL), None);

        let empty = SettingsSnapshot::from_strings(&[(keys::SITE_URL, "   ")]);
        assert_eq!(empty.optional_string(keys::SITE_URL), None);
        assert_eq!(empty.string(keys::SITE_URL, "fallback"), "fallback");
    }
}
