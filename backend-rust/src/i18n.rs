use axum::http::HeaderMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Locale {
    ZhCn,
    En,
}

impl Locale {
    pub fn from_headers(headers: &HeaderMap) -> Self {
        let value = headers
            .get("accept-language")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if value.split(',').any(|part| part.trim().starts_with("en")) {
            Self::En
        } else {
            Self::ZhCn
        }
    }

    pub fn from_setting(value: &str) -> Self {
        if value.trim().to_ascii_lowercase().starts_with("en") {
            Self::En
        } else {
            Self::ZhCn
        }
    }

    pub const fn content_language(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }
}

pub fn message(locale: Locale, key: &str) -> &'static str {
    match (locale, key) {
        (Locale::ZhCn, "auth.admin_client_not_allowed") => "管理端客户端标识无效",
        (Locale::ZhCn, "auth.missing_token") => "缺少管理员令牌",
        (Locale::ZhCn, "auth.invalid_token") => "管理员令牌无效",
        (Locale::ZhCn, "auth.token_expired") => "管理员令牌已过期",
        (Locale::ZhCn, "auth.token_revoked") => "管理员令牌已吊销",
        (Locale::ZhCn, "auth.session_expired") => "管理员会话已失效",
        (Locale::ZhCn, "auth.account_disabled") => "管理员账号已停用",
        (Locale::ZhCn, "auth.csrf_mismatch") => "CSRF 来源校验失败",
        (Locale::ZhCn, "auth.csrf_missing") => "缺少 CSRF 来源请求头",
        (Locale::ZhCn, "job.invalid_status") => "后台任务状态无效",
        (Locale::ZhCn, "job.not_found") => "后台任务不存在",
        (Locale::ZhCn, "job.forbidden") => "无权访问其他账号的后台任务",
        (Locale::ZhCn, "upload.too_many") => "并发上传过多",
        (Locale::ZhCn, "upload.timeout") => "上传超时",
        (_, "auth.admin_client_not_allowed") => "Admin client is not allowed",
        (_, "auth.missing_token") => "Missing admin token",
        (_, "auth.invalid_token") => "Invalid admin token",
        (_, "auth.token_expired") => "Admin token expired",
        (_, "auth.token_revoked") => "Admin token revoked",
        (_, "auth.session_expired") => "Admin session expired",
        (_, "auth.account_disabled") => "Admin account is disabled",
        (_, "auth.csrf_mismatch") => "CSRF origin mismatch",
        (_, "auth.csrf_missing") => "Missing CSRF origin headers",
        (_, "job.invalid_status") => "Invalid background job status",
        (_, "job.not_found") => "Background job not found",
        (_, "job.forbidden") => "Background job belongs to another account",
        (_, "upload.too_many") => "Too many concurrent uploads",
        (_, "upload.timeout") => "Upload timed out",
        _ => "Unknown message",
    }
}

pub fn current_message(key: &str) -> String {
    message(crate::request_context::locale(), key).to_string()
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue};

    use super::{Locale, message};

    #[test]
    fn accept_language_selects_supported_locale() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "accept-language",
            HeaderValue::from_static("en-US,en;q=0.9"),
        );
        assert_eq!(Locale::from_headers(&headers), Locale::En);
        assert_eq!(
            message(Locale::En, "auth.missing_token"),
            "Missing admin token"
        );
        assert_eq!(Locale::from_headers(&HeaderMap::new()), Locale::ZhCn);
    }
}
