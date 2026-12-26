use serde::{Deserialize, Deserializer};

use crate::error::{AppError, AppResult};

pub fn normalize_required_text(value: String, field_name: &str) -> AppResult<String> {
    let normalized = value.trim().to_string();
    if normalized.is_empty() {
        return Err(AppError::Unprocessable(format!("{field_name} is required")));
    }
    Ok(normalized)
}

pub fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|raw| {
        let normalized = raw.trim().to_string();
        if normalized.is_empty() {
            None
        } else {
            Some(normalized)
        }
    })
}

/// With `#[serde(default)]`, omission leaves the outer option empty. A present
/// null or blank string clears the field, and other strings replace it.
pub(crate) fn deserialize_optional_text_update<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(Some(normalize_optional_text(value)))
}

pub fn normalize_optional_owned_text(value: String) -> Option<String> {
    normalize_optional_text(Some(value))
}

pub fn normalize_optional_text_limited(
    value: Option<String>,
    max_len: usize,
) -> AppResult<Option<String>> {
    let normalized = normalize_optional_text(value);
    if normalized
        .as_ref()
        .is_some_and(|value| value.chars().count() > max_len)
    {
        return Err(AppError::Unprocessable(format!(
            "Field length must be <= {max_len}"
        )));
    }
    Ok(normalized)
}

pub fn truncate_text(value: String, max_len: usize) -> String {
    value.chars().take(max_len).collect()
}

#[cfg(test)]
mod tests {
    use super::{normalize_optional_text, normalize_optional_text_limited, truncate_text};

    #[test]
    fn optional_text_trims_and_collapses_empty_values() {
        assert_eq!(
            normalize_optional_text(Some("  value  ".to_string())),
            Some("value".to_string())
        );
        assert_eq!(normalize_optional_text(Some("  ".to_string())), None);
    }

    #[test]
    fn text_limits_count_unicode_characters() {
        assert!(normalize_optional_text_limited(Some("中文".to_string()), 2).is_ok());
        assert!(normalize_optional_text_limited(Some("中文本".to_string()), 2).is_err());
        assert_eq!(truncate_text("中文本".to_string(), 2), "中文");
    }
}
