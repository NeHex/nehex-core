use std::collections::HashSet;

use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::{
    error::{AppError, AppResult},
    text::normalize_optional_text_limited,
};

use super::public_api::is_valid_http_url;

const COMMENT_MAX_LINKS: usize = 8;
pub(super) const SUPPORTED_COMMENT_TARGET_TYPES: &[&str] = &[
    "article",
    "album",
    "daily",
    "project",
    "singlepage",
    "friend_page",
];

static WHITESPACE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\s+").expect("whitespace regex should compile"));
static LINK_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)https?://|www\.").expect("link regex should compile"));

#[derive(Deserialize)]
pub(super) struct CommentCreateRequest {
    pub(super) parent_id: Option<i64>,
    pub(super) target_type: String,
    pub(super) target_id: i64,
    pub(super) content: String,
    pub(super) nickname: String,
    pub(super) email: Option<String>,
    pub(super) website: Option<String>,
}

pub(super) struct NormalizedCommentCreatePayload {
    pub(super) parent_id: i64,
    pub(super) target_type: String,
    pub(super) target_id: i64,
    pub(super) content: String,
    pub(super) nickname: String,
    pub(super) email: Option<String>,
    pub(super) website: Option<String>,
}

pub(super) fn normalize_comment_create_payload(
    payload: CommentCreateRequest,
) -> AppResult<NormalizedCommentCreatePayload> {
    let parent_id = payload.parent_id.unwrap_or(0);
    if parent_id < 0 {
        return Err(AppError::Unprocessable(
            "parent_id must be >= 0".to_string(),
        ));
    }

    let target_type = payload.target_type.trim().to_lowercase();
    if target_type.is_empty()
        || target_type.len() > 20
        || !SUPPORTED_COMMENT_TARGET_TYPES.contains(&target_type.as_str())
    {
        return Err(AppError::Unprocessable(
            "Unsupported target_type".to_string(),
        ));
    }
    if payload.target_id <= 0 {
        return Err(AppError::Unprocessable(
            "target_id must be >= 1".to_string(),
        ));
    }

    let content = normalize_comment_content(&payload.content);
    if content.is_empty() || content.chars().count() > 1200 {
        return Err(AppError::Unprocessable("content is required".to_string()));
    }
    validate_comment_content_policy(&content)?;

    let nickname = payload.nickname.trim().to_string();
    if nickname.is_empty() || nickname.chars().count() > 100 {
        return Err(AppError::Unprocessable("nickname is required".to_string()));
    }

    let email = normalize_optional_text_limited(payload.email, 255)?;
    if let Some(email) = email.as_deref()
        && !is_valid_email_address(email)
    {
        return Err(AppError::Unprocessable(
            "email must be a valid address".to_string(),
        ));
    }
    let website = normalize_optional_text_limited(payload.website, 255)?;
    if let Some(website) = website.as_deref()
        && !is_valid_http_url(website)
    {
        return Err(AppError::Unprocessable(
            "website must be an http or https URL".to_string(),
        ));
    }

    Ok(NormalizedCommentCreatePayload {
        parent_id,
        target_type,
        target_id: payload.target_id,
        content,
        nickname,
        email,
        website,
    })
}

fn normalize_comment_content(value: &str) -> String {
    let value = value.replace("\r\n", "\n");
    WHITESPACE_RE.replace_all(&value, " ").trim().to_string()
}

pub(super) fn validate_comment_content_policy(content: &str) -> AppResult<()> {
    let lowered = format!(" {} ", content.to_lowercase());
    for pattern in [
        "<script",
        "</script",
        "javascript:",
        "onerror=",
        "onload=",
        " union select ",
        " drop table ",
        " delete from ",
    ] {
        if lowered.contains(pattern) {
            return Err(AppError::BadRequest(
                "Comment contains blocked content".to_string(),
            ));
        }
    }
    if looks_like_spam(content) {
        return Err(AppError::BadRequest("Comment looks like spam".to_string()));
    }
    Ok(())
}

fn is_valid_email_address(value: &str) -> bool {
    let normalized = value.trim();
    if normalized.is_empty() || normalized.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = normalized.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && !local.contains('@')
        && domain.contains('.')
        && !domain.contains('@')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn looks_like_spam(content: &str) -> bool {
    if has_long_repeated_char_run(content, 40) {
        return true;
    }
    let unique_count = content.chars().collect::<HashSet<_>>().len();
    if content.chars().count() >= 30 && unique_count <= 3 {
        return true;
    }
    LINK_RE.find_iter(content).count() > COMMENT_MAX_LINKS
}

fn has_long_repeated_char_run(content: &str, min_run: usize) -> bool {
    if min_run <= 1 {
        return !content.is_empty();
    }
    let mut prev = None;
    let mut run_len = 0_usize;
    for ch in content.chars() {
        if Some(ch) == prev {
            run_len += 1;
        } else {
            prev = Some(ch);
            run_len = 1;
        }
        if run_len >= min_run {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{
        CommentCreateRequest, is_valid_email_address, normalize_comment_create_payload,
        validate_comment_content_policy,
    };

    #[test]
    fn comment_input_enforces_parent_lengths_and_contact_formats() {
        let valid = CommentCreateRequest {
            parent_id: Some(0),
            target_type: " ARTICLE ".to_string(),
            target_id: 42,
            content: "  useful feedback  ".to_string(),
            nickname: " Reader ".to_string(),
            email: Some("reader@example.com".to_string()),
            website: Some("https://example.com/profile".to_string()),
        };
        let normalized = normalize_comment_create_payload(valid).unwrap();
        assert_eq!(normalized.parent_id, 0);
        assert_eq!(normalized.target_type, "article");
        assert_eq!(normalized.content, "useful feedback");

        let invalid_parent = CommentCreateRequest {
            parent_id: Some(-1),
            target_type: "article".to_string(),
            target_id: 42,
            content: "feedback".to_string(),
            nickname: "Reader".to_string(),
            email: None,
            website: None,
        };
        assert!(normalize_comment_create_payload(invalid_parent).is_err());

        let invalid_contacts = CommentCreateRequest {
            parent_id: None,
            target_type: "article".to_string(),
            target_id: 42,
            content: "feedback".to_string(),
            nickname: "Reader".to_string(),
            email: Some("not-an-email".to_string()),
            website: Some("javascript:alert(1)".to_string()),
        };
        assert!(normalize_comment_create_payload(invalid_contacts).is_err());

        let oversized = CommentCreateRequest {
            parent_id: None,
            target_type: "article".to_string(),
            target_id: 42,
            content: "x".repeat(1_201),
            nickname: "Reader".to_string(),
            email: None,
            website: None,
        };
        assert!(normalize_comment_create_payload(oversized).is_err());
    }

    #[test]
    fn comment_content_policy_blocks_active_content_and_link_floods() {
        assert!(validate_comment_content_policy("normal comment").is_ok());
        assert!(validate_comment_content_policy("<script>alert(1)</script>").is_err());
        assert!(validate_comment_content_policy("image onerror=alert(1)").is_err());
        let links = (0..9)
            .map(|index| format!("https://example.com/{index}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(validate_comment_content_policy(&links).is_err());
    }

    #[test]
    fn comment_email_validation_requires_one_address_and_domain() {
        assert!(is_valid_email_address("reader@example.com"));
        assert!(!is_valid_email_address("reader@example"));
        assert!(!is_valid_email_address("a@b@example.com"));
        assert!(!is_valid_email_address("reader @example.com"));
    }
}
