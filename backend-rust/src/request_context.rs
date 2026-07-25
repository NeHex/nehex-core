tokio::task_local! {
    static REQUEST_ID: String;
    static LOCALE: crate::i18n::Locale;
}

#[derive(Clone)]
pub struct AuditActor(pub String);

pub async fn scope<F>(request_id: String, locale: crate::i18n::Locale, future: F) -> F::Output
where
    F: Future,
{
    REQUEST_ID
        .scope(request_id, LOCALE.scope(locale, future))
        .await
}

pub fn request_id() -> String {
    REQUEST_ID.try_with(Clone::clone).unwrap_or_default()
}

pub fn locale() -> crate::i18n::Locale {
    LOCALE
        .try_with(Clone::clone)
        .unwrap_or(crate::i18n::Locale::ZhCn)
}
