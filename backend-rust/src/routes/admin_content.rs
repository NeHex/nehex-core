use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

use crate::{
    api_response::Pagination,
    error::{AppError, AppResult},
    state::AppState,
    text::{normalize_optional_text, normalize_required_text},
};

use super::{admin_auth, admin_content_lifecycle, sync_api};

const ARTICLES_CACHE_KEY: &str = "articles:list";
const DAILIES_CACHE_KEY: &str = "dailies:list";
const ALBUMS_CACHE_KEY: &str = "albums:list";
const PAGES_CACHE_KEY: &str = "pages:list";
const PROJECTS_CACHE_KEY: &str = "projects:list";
const DAILY_CLASS_SETTING_KEY: &str = "nehex_daily_class";

#[derive(Serialize)]
pub struct AdminActionResponse {
    success: bool,
    message: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct ArticleItem {
    id: i64,
    version: String,
    title: String,
    #[serde(rename = "articleTopImage")]
    article_top_image: Option<String>,
    #[serde(rename = "aiSummary")]
    ai_summary: Option<String>,
    #[serde(rename = "class")]
    class_name: String,
    read: i64,
    like_count: i64,
    create_time: NaiveDateTime,
    #[serde(rename = "lastEditTime")]
    last_edit_time: NaiveDateTime,
    tag: Option<String>,
    top: i64,
    status: i64,
    content: Option<String>,
}

#[derive(Serialize)]
pub struct AdminArticleListResponse {
    data: Vec<ArticleItem>,
    pagination: Pagination,
}

#[derive(Serialize)]
pub struct AdminArticleDetailResponse {
    data: ArticleItem,
}

#[derive(sqlx::FromRow, Serialize)]
struct DailyItem {
    id: i64,
    version: String,
    title: String,
    content: Option<String>,
    create_time: NaiveDateTime,
    weather: Option<String>,
    daily_type: String,
    kuma_movie_id: Option<i64>,
    movie_title: Option<String>,
    movie_cover: Option<String>,
}

#[derive(Serialize)]
pub struct AdminDailyListResponse {
    data: Vec<DailyItem>,
}

#[derive(Serialize)]
pub struct AdminDailyDetailResponse {
    data: DailyItem,
}

#[derive(sqlx::FromRow, Serialize)]
struct AlbumItem {
    id: i64,
    version: String,
    title: String,
    cover: Option<String>,
    #[serde(rename = "class")]
    class_name: String,
    like_count: i64,
    img_urls: Option<String>,
    create_time: NaiveDateTime,
    update_time: NaiveDateTime,
}

#[derive(Serialize)]
pub struct AdminAlbumListResponse {
    data: Vec<AlbumItem>,
}

#[derive(Serialize)]
pub struct AdminAlbumDetailResponse {
    data: AlbumItem,
}

#[derive(sqlx::FromRow, Serialize)]
struct PageItem {
    id: i64,
    version: String,
    page_key: String,
    title: String,
    cover_image: Option<String>,
    content: Option<String>,
    sort: i64,
    status: i64,
    create_time: NaiveDateTime,
    update_time: NaiveDateTime,
}

#[derive(Serialize)]
pub struct AdminPageListResponse {
    data: Vec<PageItem>,
}

#[derive(Serialize)]
pub struct AdminPageDetailResponse {
    data: PageItem,
}

#[derive(sqlx::FromRow, Serialize)]
struct ProjectItem {
    id: i64,
    version: String,
    title: String,
    cover: Option<String>,
    category: Option<String>,
    description: Option<String>,
    content: Option<String>,
    tech_stack: Option<String>,
    project_url: Option<String>,
    github_url: Option<String>,
    sort: i64,
    status: i64,
    create_time: NaiveDateTime,
    update_time: NaiveDateTime,
}

#[derive(Serialize)]
pub struct AdminProjectListResponse {
    data: Vec<ProjectItem>,
}

#[derive(Serialize)]
pub struct AdminProjectDetailResponse {
    data: ProjectItem,
}

#[derive(Deserialize)]
pub struct PaginationQuery {
    page: Option<i64>,
    size: Option<i64>,
}

#[derive(Deserialize)]
pub struct ArticlePayload {
    expected_version: Option<String>,
    title: String,
    #[serde(rename = "articleTopImage")]
    article_top_image: Option<String>,
    #[serde(rename = "aiSummary")]
    ai_summary: Option<String>,
    #[serde(rename = "class")]
    class_name: String,
    read: Option<i64>,
    expected_read: Option<i64>,
    like_count: Option<i64>,
    expected_like_count: Option<i64>,
    tag: Option<String>,
    top: i64,
    status: i64,
    content: Option<String>,
}

#[derive(Deserialize)]
pub struct DailyPayload {
    expected_version: Option<String>,
    title: String,
    content: Option<String>,
    weather: Option<String>,
    daily_type: Option<String>,
    kuma_movie_id: Option<i64>,
}

struct NormalizedDailyPayload {
    title: String,
    content: Option<String>,
    weather: Option<String>,
    daily_type: String,
    kuma_movie_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct AlbumPayload {
    expected_version: Option<String>,
    title: String,
    cover: Option<String>,
    #[serde(rename = "class")]
    class_name: String,
    like_count: Option<i64>,
    expected_like_count: Option<i64>,
    img_urls: Option<String>,
}

#[derive(Deserialize)]
pub struct PagePayload {
    expected_version: Option<String>,
    page_key: String,
    title: String,
    cover_image: Option<String>,
    content: Option<String>,
    sort: i64,
    status: i64,
}

#[derive(Deserialize)]
pub struct ProjectPayload {
    expected_version: Option<String>,
    title: String,
    cover: Option<String>,
    category: Option<String>,
    description: Option<String>,
    content: Option<String>,
    tech_stack: Option<String>,
    project_url: Option<String>,
    github_url: Option<String>,
    sort: i64,
    status: i64,
}

pub async fn admin_list_articles(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<PaginationQuery>,
) -> AppResult<Json<AdminArticleListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let page = query.page.unwrap_or(1).max(1);
    let size = query.size.unwrap_or(24).clamp(1, 100);
    let offset = (page - 1) * size;

    let total = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*)::bigint FROM article WHERE deleted_at IS NULL",
    )
    .fetch_one(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to count articles: {error}")))?
    .max(0);

    let data = if total <= 0 {
        vec![]
    } else {
        sqlx::query_as::<_, ArticleItem>(
            r#"
            SELECT
                id::bigint AS id, edit_revision::text AS version,
                title,
                "articleTopImage" AS article_top_image,
                ai_summary,
                class AS class_name,
                read::bigint AS read,
                like_count::bigint AS like_count,
                create_time,
                "lastEditTime" AS last_edit_time,
                tag,
                top::bigint AS top,
                status::bigint AS status,
                content
            FROM article
            WHERE deleted_at IS NULL
            ORDER BY top DESC, "lastEditTime" DESC, id DESC
            OFFSET $1 LIMIT $2
            "#,
        )
        .bind(offset)
        .bind(size)
        .fetch_all(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to list articles: {error}")))?
    };

    Ok(Json(AdminArticleListResponse {
        data,
        pagination: Pagination::new(page, size, total),
    }))
}

pub async fn admin_get_article(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(article_id): Path<i64>,
) -> AppResult<Json<AdminArticleDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let item = sqlx::query_as::<_, ArticleItem>(
        r#"
        SELECT
            id::bigint AS id, edit_revision::text AS version,
            title,
            "articleTopImage" AS article_top_image,
            ai_summary,
            class AS class_name,
            read::bigint AS read,
            like_count::bigint AS like_count,
            create_time,
            "lastEditTime" AS last_edit_time,
            tag,
            top::bigint AS top,
            status::bigint AS status,
            content
        FROM article
        WHERE id = $1 AND deleted_at IS NULL
        LIMIT 1
        "#,
    )
    .bind(article_id)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to get article: {error}")))?
    .ok_or_else(|| AppError::not_found("Article not found"))?;

    Ok(Json(AdminArticleDetailResponse { data: item }))
}

pub async fn admin_create_article(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<ArticlePayload>,
) -> AppResult<Json<AdminArticleDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let normalized = normalize_article_payload(payload)?;

    let item = sqlx::query_as::<_, ArticleItem>(
        r#"
        INSERT INTO article (
            title,
            "articleTopImage",
            ai_summary,
            class,
            read,
            like_count,
            tag,
            top,
            status,
            content
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING
            id::bigint AS id, edit_revision::text AS version,
            title,
            "articleTopImage" AS article_top_image,
            ai_summary,
            class AS class_name,
            read::bigint AS read,
            like_count::bigint AS like_count,
            create_time,
            "lastEditTime" AS last_edit_time,
            tag,
            top::bigint AS top,
            status::bigint AS status,
            content
        "#,
    )
    .bind(normalized.title)
    .bind(normalized.article_top_image)
    .bind(normalized.ai_summary)
    .bind(normalized.class_name)
    .bind(normalized.read.unwrap_or_default())
    .bind(normalized.like_count.unwrap_or_default())
    .bind(normalized.tag)
    .bind(normalized.top)
    .bind(normalized.status)
    .bind(normalized.content)
    .fetch_one(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to create article: {error}")))?;
    invalidate_cache_key(&state, ARTICLES_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "article", "create", vec![item.id]).await;

    Ok(Json(AdminArticleDetailResponse { data: item }))
}

pub async fn admin_update_article(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(article_id): Path<i64>,
    Json(payload): Json<ArticlePayload>,
) -> AppResult<Json<AdminArticleDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let expected_version = payload.expected_version.clone();
    let normalized = normalize_article_payload(payload)?;

    let item = sqlx::query_as::<_, ArticleItem>(
        r#"
        UPDATE article
        SET
            title = $2,
            "articleTopImage" = $3,
            ai_summary = $4,
            class = $5,
            read = COALESCE($6, read),
            like_count = COALESCE($7, like_count),
            tag = $8,
            top = $9,
            status = $10,
            content = $11,
            "lastEditTime" = CURRENT_TIMESTAMP
        WHERE id = $1 AND deleted_at IS NULL
          AND ($12::text IS NULL OR edit_revision::text = $12)
          AND ($13::bigint IS NULL OR read = $13)
          AND ($14::bigint IS NULL OR like_count = $14)
        RETURNING
            id::bigint AS id, edit_revision::text AS version,
            title,
            "articleTopImage" AS article_top_image,
            ai_summary,
            class AS class_name,
            read::bigint AS read,
            like_count::bigint AS like_count,
            create_time,
            "lastEditTime" AS last_edit_time,
            tag,
            top::bigint AS top,
            status::bigint AS status,
            content
        "#,
    )
    .bind(article_id)
    .bind(normalized.title)
    .bind(normalized.article_top_image)
    .bind(normalized.ai_summary)
    .bind(normalized.class_name)
    .bind(normalized.read)
    .bind(normalized.like_count)
    .bind(normalized.tag)
    .bind(normalized.top)
    .bind(normalized.status)
    .bind(normalized.content)
    .bind(expected_version.as_deref())
    .bind(normalized.expected_read)
    .bind(normalized.expected_like_count)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to update article: {error}")))?
    .ok_or_else(|| {
        update_conflict_or_not_found(
            "Article",
            expected_version.is_some()
                || normalized.expected_read.is_some()
                || normalized.expected_like_count.is_some(),
        )
    })?;
    invalidate_cache_key(&state, ARTICLES_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "article", "update", vec![item.id]).await;

    Ok(Json(AdminArticleDetailResponse { data: item }))
}

pub async fn admin_delete_article(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(article_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    admin_content_lifecycle::soft_delete_content(&state, "article", article_id, &principal.account)
        .await?;

    Ok(Json(AdminActionResponse {
        success: true,
        message: "Article moved to trash".to_string(),
    }))
}

pub async fn admin_create_daily(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<DailyPayload>,
) -> AppResult<Json<AdminDailyDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let normalized = normalize_daily_payload(&state, payload).await?;

    let inserted_id = sqlx::query_scalar::<_, i64>(
        r#"
        INSERT INTO daily (title, content, weather, daily_type, kuma_movie_id)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id::bigint AS id
        "#,
    )
    .bind(normalized.title)
    .bind(normalized.content)
    .bind(normalized.weather)
    .bind(normalized.daily_type)
    .bind(normalized.kuma_movie_id)
    .fetch_one(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to create daily: {error}")))?;
    let item = fetch_daily_item_by_id(&state, inserted_id).await?;
    invalidate_cache_key(&state, DAILIES_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "daily", "create", vec![item.id]).await;

    Ok(Json(AdminDailyDetailResponse { data: item }))
}

pub async fn admin_list_dailies(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Json<AdminDailyListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let data = sqlx::query_as::<_, DailyItem>(
        r#"
        SELECT
            d.id::bigint AS id, d.xmin::text AS version,
            d.title,
            d.content,
            d.create_time,
            d.weather,
            COALESCE(d.daily_type, 'note') AS daily_type,
            d.kuma_movie_id::bigint AS kuma_movie_id,
            km.title AS movie_title,
            km.cover AS movie_cover
        FROM daily d
        LEFT JOIN kuma_movie km ON km.id = d.kuma_movie_id
        WHERE d.deleted_at IS NULL
        ORDER BY d.create_time DESC, d.id DESC
        "#,
    )
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list dailies: {error}")))?;

    Ok(Json(AdminDailyListResponse { data }))
}

pub async fn admin_update_daily(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(daily_id): Path<i64>,
    Json(payload): Json<DailyPayload>,
) -> AppResult<Json<AdminDailyDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let expected_version = payload.expected_version.clone();
    let normalized = normalize_daily_payload(&state, payload).await?;

    let updated_id = sqlx::query_scalar::<_, i64>(
        r#"
        UPDATE daily
        SET title = $2, content = $3, weather = $4, daily_type = $5, kuma_movie_id = $6
        WHERE id = $1 AND deleted_at IS NULL AND ($7::text IS NULL OR xmin::text = $7)
        RETURNING id::bigint AS id
        "#,
    )
    .bind(daily_id)
    .bind(normalized.title)
    .bind(normalized.content)
    .bind(normalized.weather)
    .bind(normalized.daily_type)
    .bind(normalized.kuma_movie_id)
    .bind(expected_version.as_deref())
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to update daily: {error}")))?
    .ok_or_else(|| update_conflict_or_not_found("Daily", expected_version.is_some()))?;
    let item = fetch_daily_item_by_id(&state, updated_id).await?;
    invalidate_cache_key(&state, DAILIES_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "daily", "update", vec![item.id]).await;

    Ok(Json(AdminDailyDetailResponse { data: item }))
}

pub async fn admin_get_daily(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(daily_id): Path<i64>,
) -> AppResult<Json<AdminDailyDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let item = fetch_daily_item_by_id(&state, daily_id).await?;
    Ok(Json(AdminDailyDetailResponse { data: item }))
}

pub async fn admin_delete_daily(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(daily_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    admin_content_lifecycle::soft_delete_content(&state, "daily", daily_id, &principal.account)
        .await?;

    Ok(Json(AdminActionResponse {
        success: true,
        message: "Daily moved to trash".to_string(),
    }))
}

pub async fn admin_create_album(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<AlbumPayload>,
) -> AppResult<Json<AdminAlbumDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let title = normalize_required_text(payload.title, "title")?;
    let class_name = normalize_required_text(payload.class_name, "class")?;

    let item = sqlx::query_as::<_, AlbumItem>(
        r#"
        INSERT INTO album (title, cover, class, like_count, img_urls)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING
            id::bigint AS id, edit_revision::text AS version,
            title,
            cover,
            class AS class_name,
            like_count::bigint AS like_count,
            img_urls,
            create_time,
            update_time
        "#,
    )
    .bind(title)
    .bind(normalize_optional_text(payload.cover))
    .bind(class_name)
    .bind(payload.like_count.unwrap_or_default().max(0))
    .bind(normalize_optional_text(payload.img_urls))
    .fetch_one(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to create album: {error}")))?;
    invalidate_cache_key(&state, ALBUMS_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "album", "create", vec![item.id]).await;

    Ok(Json(AdminAlbumDetailResponse { data: item }))
}

pub async fn admin_list_albums(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Json<AdminAlbumListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let data = sqlx::query_as::<_, AlbumItem>(
        r#"
        SELECT
            id::bigint AS id, edit_revision::text AS version,
            title,
            cover,
            class AS class_name,
            like_count::bigint AS like_count,
            img_urls,
            create_time,
            update_time
        FROM album
        WHERE deleted_at IS NULL
        ORDER BY update_time DESC, id DESC
        "#,
    )
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list albums: {error}")))?;

    Ok(Json(AdminAlbumListResponse { data }))
}

pub async fn admin_update_album(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(album_id): Path<i64>,
    Json(payload): Json<AlbumPayload>,
) -> AppResult<Json<AdminAlbumDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let expected_version = payload.expected_version.clone();
    let title = normalize_required_text(payload.title, "title")?;
    let class_name = normalize_required_text(payload.class_name, "class")?;

    let item = sqlx::query_as::<_, AlbumItem>(
        r#"
        UPDATE album
        SET title = $2, cover = $3, class = $4, like_count = COALESCE($5, like_count),
            img_urls = $6, update_time = CURRENT_TIMESTAMP
        WHERE id = $1 AND deleted_at IS NULL
          AND ($7::text IS NULL OR edit_revision::text = $7)
          AND ($8::bigint IS NULL OR like_count = $8)
        RETURNING
            id::bigint AS id, edit_revision::text AS version,
            title,
            cover,
            class AS class_name,
            like_count::bigint AS like_count,
            img_urls,
            create_time,
            update_time
        "#,
    )
    .bind(album_id)
    .bind(title)
    .bind(normalize_optional_text(payload.cover))
    .bind(class_name)
    .bind(payload.like_count.map(|v| v.max(0)))
    .bind(normalize_optional_text(payload.img_urls))
    .bind(expected_version.as_deref())
    .bind(payload.expected_like_count)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to update album: {error}")))?
    .ok_or_else(|| {
        update_conflict_or_not_found(
            "Album",
            expected_version.is_some() || payload.expected_like_count.is_some(),
        )
    })?;
    invalidate_cache_key(&state, ALBUMS_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "album", "update", vec![item.id]).await;

    Ok(Json(AdminAlbumDetailResponse { data: item }))
}

pub async fn admin_get_album(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(album_id): Path<i64>,
) -> AppResult<Json<AdminAlbumDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let item = fetch_album_item_by_id(&state, album_id).await?;
    Ok(Json(AdminAlbumDetailResponse { data: item }))
}

pub async fn admin_delete_album(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(album_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    admin_content_lifecycle::soft_delete_content(&state, "album", album_id, &principal.account)
        .await?;

    Ok(Json(AdminActionResponse {
        success: true,
        message: "Album moved to trash".to_string(),
    }))
}

pub async fn admin_list_pages(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Json<AdminPageListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let data = sqlx::query_as::<_, PageItem>(
        r#"
        SELECT
            id::bigint AS id, xmin::text AS version,
            page_key,
            title,
            cover_image,
            content,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        FROM singlepage
        WHERE deleted_at IS NULL
        ORDER BY sort ASC, update_time DESC, id DESC
        "#,
    )
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list pages: {error}")))?;

    Ok(Json(AdminPageListResponse { data }))
}

pub async fn admin_create_page(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<PagePayload>,
) -> AppResult<Json<AdminPageDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let normalized = normalize_page_payload(payload)?;

    let item = sqlx::query_as::<_, PageItem>(
        r#"
        INSERT INTO singlepage (page_key, title, cover_image, content, sort, status)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING
            id::bigint AS id, xmin::text AS version,
            page_key,
            title,
            cover_image,
            content,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        "#,
    )
    .bind(normalized.page_key)
    .bind(normalized.title)
    .bind(normalized.cover_image)
    .bind(normalized.content)
    .bind(normalized.sort)
    .bind(normalized.status)
    .fetch_one(&state.db_pool)
    .await
    .map_err(map_unique_violation("Page key already exists"))?;
    invalidate_cache_key(&state, PAGES_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "page", "create", vec![item.id]).await;

    Ok(Json(AdminPageDetailResponse { data: item }))
}

pub async fn admin_get_page(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(page_id): Path<i64>,
) -> AppResult<Json<AdminPageDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let item = sqlx::query_as::<_, PageItem>(
        r#"
        SELECT
            id::bigint AS id, xmin::text AS version,
            page_key,
            title,
            cover_image,
            content,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        FROM singlepage
        WHERE id = $1 AND deleted_at IS NULL
        LIMIT 1
        "#,
    )
    .bind(page_id)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to get page: {error}")))?
    .ok_or_else(|| AppError::not_found("Standalone page not found"))?;

    Ok(Json(AdminPageDetailResponse { data: item }))
}

pub async fn admin_update_page(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(page_id): Path<i64>,
    Json(payload): Json<PagePayload>,
) -> AppResult<Json<AdminPageDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let expected_version = payload.expected_version.clone();
    let normalized = normalize_page_payload(payload)?;

    let item = sqlx::query_as::<_, PageItem>(
        r#"
        UPDATE singlepage
        SET
            page_key = $2,
            title = $3,
            cover_image = $4,
            content = $5,
            sort = $6,
            status = $7,
            update_time = CURRENT_TIMESTAMP
        WHERE id = $1 AND deleted_at IS NULL AND ($8::text IS NULL OR xmin::text = $8)
        RETURNING
            id::bigint AS id, xmin::text AS version,
            page_key,
            title,
            cover_image,
            content,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        "#,
    )
    .bind(page_id)
    .bind(normalized.page_key)
    .bind(normalized.title)
    .bind(normalized.cover_image)
    .bind(normalized.content)
    .bind(normalized.sort)
    .bind(normalized.status)
    .bind(expected_version.as_deref())
    .fetch_optional(&state.db_pool)
    .await
    .map_err(map_unique_violation("Page key already exists"))?
    .ok_or_else(|| update_conflict_or_not_found("Standalone page", expected_version.is_some()))?;
    invalidate_cache_key(&state, PAGES_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "page", "update", vec![item.id]).await;

    Ok(Json(AdminPageDetailResponse { data: item }))
}

pub async fn admin_delete_page(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(page_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    admin_content_lifecycle::soft_delete_content(&state, "page", page_id, &principal.account)
        .await?;

    Ok(Json(AdminActionResponse {
        success: true,
        message: "Standalone page moved to trash".to_string(),
    }))
}

pub async fn admin_list_projects(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Json<AdminProjectListResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;

    let data = sqlx::query_as::<_, ProjectItem>(
        r#"
        SELECT
            id::bigint AS id, xmin::text AS version,
            title,
            cover,
            category,
            description,
            content,
            tech_stack,
            project_url,
            github_url,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        FROM project
        WHERE deleted_at IS NULL
        ORDER BY sort ASC, update_time DESC, id DESC
        "#,
    )
    .fetch_all(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to list projects: {error}")))?;

    Ok(Json(AdminProjectListResponse { data }))
}

pub async fn admin_create_project(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(payload): Json<ProjectPayload>,
) -> AppResult<Json<AdminProjectDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let normalized = normalize_project_payload(payload)?;

    let item = sqlx::query_as::<_, ProjectItem>(
        r#"
        INSERT INTO project (
            title,
            cover,
            category,
            description,
            content,
            tech_stack,
            project_url,
            github_url,
            sort,
            status
        )
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
        RETURNING
            id::bigint AS id, xmin::text AS version,
            title,
            cover,
            category,
            description,
            content,
            tech_stack,
            project_url,
            github_url,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        "#,
    )
    .bind(normalized.title)
    .bind(normalized.cover)
    .bind(normalized.category)
    .bind(normalized.description)
    .bind(normalized.content)
    .bind(normalized.tech_stack)
    .bind(normalized.project_url)
    .bind(normalized.github_url)
    .bind(normalized.sort)
    .bind(normalized.status)
    .fetch_one(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to create project: {error}")))?;
    invalidate_cache_key(&state, PROJECTS_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "project", "create", vec![item.id]).await;

    Ok(Json(AdminProjectDetailResponse { data: item }))
}

pub async fn admin_get_project(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(project_id): Path<i64>,
) -> AppResult<Json<AdminProjectDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let item = fetch_project_item_by_id(&state, project_id).await?;
    Ok(Json(AdminProjectDetailResponse { data: item }))
}

pub async fn admin_update_project(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(project_id): Path<i64>,
    Json(payload): Json<ProjectPayload>,
) -> AppResult<Json<AdminProjectDetailResponse>> {
    let _principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    let expected_version = payload.expected_version.clone();
    let normalized = normalize_project_payload(payload)?;

    let item = sqlx::query_as::<_, ProjectItem>(
        r#"
        UPDATE project
        SET
            title = $2,
            cover = $3,
            category = $4,
            description = $5,
            content = $6,
            tech_stack = $7,
            project_url = $8,
            github_url = $9,
            sort = $10,
            status = $11,
            update_time = CURRENT_TIMESTAMP
        WHERE id = $1 AND deleted_at IS NULL AND ($12::text IS NULL OR xmin::text = $12)
        RETURNING
            id::bigint AS id, xmin::text AS version,
            title,
            cover,
            category,
            description,
            content,
            tech_stack,
            project_url,
            github_url,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        "#,
    )
    .bind(project_id)
    .bind(normalized.title)
    .bind(normalized.cover)
    .bind(normalized.category)
    .bind(normalized.description)
    .bind(normalized.content)
    .bind(normalized.tech_stack)
    .bind(normalized.project_url)
    .bind(normalized.github_url)
    .bind(normalized.sort)
    .bind(normalized.status)
    .bind(expected_version.as_deref())
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to update project: {error}")))?
    .ok_or_else(|| update_conflict_or_not_found("Project", expected_version.is_some()))?;
    invalidate_cache_key(&state, PROJECTS_CACHE_KEY).await;
    sync_api::record_content_change_best_effort(&state, "project", "update", vec![item.id]).await;

    Ok(Json(AdminProjectDetailResponse { data: item }))
}

pub async fn admin_delete_project(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(project_id): Path<i64>,
) -> AppResult<Json<AdminActionResponse>> {
    let principal = admin_auth::require_admin_principal(&state, &method, &headers).await?;
    admin_content_lifecycle::soft_delete_content(&state, "project", project_id, &principal.account)
        .await?;

    Ok(Json(AdminActionResponse {
        success: true,
        message: "Project moved to trash".to_string(),
    }))
}

fn normalize_status(status: i64) -> i64 {
    if status > 0 { 1 } else { 0 }
}

fn parse_class_values_from_setting(raw: &str) -> Vec<String> {
    let text = raw.trim();
    if text.is_empty() {
        return Vec::new();
    }

    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text)
        && let Some(class_map) = parsed
            .as_object()
            .and_then(|root| root.get("class"))
            .and_then(|class_value| class_value.as_object())
    {
        return class_map
            .keys()
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
            .collect();
    }

    text.split(',')
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

async fn load_daily_type_allow_list(state: &AppState) -> AppResult<HashSet<String>> {
    let raw_setting = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(setting_content, '') AS setting_content FROM settings WHERE setting_key = $1 LIMIT 1",
    )
    .bind(DAILY_CLASS_SETTING_KEY)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to read daily class setting: {error}")))?
    .unwrap_or_default();

    let mut allow_set = parse_class_values_from_setting(&raw_setting)
        .into_iter()
        .collect::<HashSet<_>>();

    if allow_set.is_empty() {
        allow_set.insert("note".to_string());
        allow_set.insert("review".to_string());
    }

    Ok(allow_set)
}

fn normalize_daily_type(raw: Option<String>, allow_set: &HashSet<String>) -> AppResult<String> {
    let original = raw.unwrap_or_default().trim().to_string();
    let lowered = original.to_lowercase();
    let normalized =
        if original.is_empty() || lowered == "note" || lowered == "daily" || original == "日常" {
            "note".to_string()
        } else if lowered == "review" || lowered == "movie_review" || original == "影评" {
            "review".to_string()
        } else {
            original
        };

    if allow_set.contains(&normalized) {
        return Ok(normalized);
    }

    let mut allowed_values = allow_set.iter().cloned().collect::<Vec<_>>();
    allowed_values.sort_unstable();
    Err(AppError::Unprocessable(format!(
        "daily_type 不在允许范围内，当前可用分类：{}",
        allowed_values.join(", ")
    )))
}

async fn normalize_daily_payload(
    state: &AppState,
    payload: DailyPayload,
) -> AppResult<NormalizedDailyPayload> {
    let title = normalize_required_text(payload.title, "title")?;
    let allow_set = load_daily_type_allow_list(state).await?;
    let daily_type = normalize_daily_type(payload.daily_type, &allow_set)?;
    let requested_movie_id = payload.kuma_movie_id.filter(|&id| id > 0);
    let kuma_movie_id = if daily_type == "review" {
        let movie_id = requested_movie_id
            .ok_or_else(|| AppError::Unprocessable("影评类型必须选择一条 Kuma 电影".to_string()))?;
        let exists = sqlx::query_scalar::<_, i64>(
            "SELECT id::bigint AS id FROM kuma_movie WHERE id = $1 LIMIT 1",
        )
        .bind(movie_id)
        .fetch_optional(&state.db_pool)
        .await
        .map_err(|error| AppError::internal(format!("Failed to verify kuma movie id: {error}")))?;
        if exists.is_none() {
            return Err(AppError::Unprocessable("所选 Kuma 电影不存在".to_string()));
        }
        Some(movie_id)
    } else {
        None
    };

    Ok(NormalizedDailyPayload {
        title,
        content: normalize_optional_text(payload.content),
        weather: normalize_optional_text(payload.weather),
        daily_type,
        kuma_movie_id,
    })
}

fn normalize_article_payload(payload: ArticlePayload) -> AppResult<ArticlePayload> {
    Ok(ArticlePayload {
        expected_version: payload.expected_version,
        title: normalize_required_text(payload.title, "title")?,
        article_top_image: normalize_optional_text(payload.article_top_image),
        ai_summary: normalize_optional_text(payload.ai_summary),
        class_name: normalize_required_text(payload.class_name, "class")?,
        read: payload.read.map(|v| v.max(0)),
        expected_read: payload.expected_read,
        like_count: payload.like_count.map(|v| v.max(0)),
        expected_like_count: payload.expected_like_count,
        tag: normalize_optional_text(payload.tag),
        top: payload.top.max(0),
        status: normalize_status(payload.status),
        content: normalize_optional_text(payload.content),
    })
}

fn normalize_page_payload(payload: PagePayload) -> AppResult<PagePayload> {
    let page_key = payload.page_key.trim().trim_matches('/').to_string();
    if page_key.is_empty() {
        return Err(AppError::Unprocessable("page_key is required".to_string()));
    }

    Ok(PagePayload {
        expected_version: payload.expected_version,
        page_key,
        title: normalize_required_text(payload.title, "title")?,
        cover_image: normalize_optional_text(payload.cover_image),
        content: normalize_optional_text(payload.content),
        sort: payload.sort,
        status: normalize_status(payload.status),
    })
}

fn normalize_project_payload(payload: ProjectPayload) -> AppResult<ProjectPayload> {
    Ok(ProjectPayload {
        expected_version: payload.expected_version,
        title: normalize_required_text(payload.title, "title")?,
        cover: normalize_optional_text(payload.cover),
        category: normalize_optional_text(payload.category),
        description: normalize_optional_text(payload.description),
        content: normalize_optional_text(payload.content),
        tech_stack: normalize_optional_text(payload.tech_stack),
        project_url: normalize_optional_text(payload.project_url),
        github_url: normalize_optional_text(payload.github_url),
        sort: payload.sort,
        status: normalize_status(payload.status),
    })
}

fn update_conflict_or_not_found(resource: &str, has_precondition: bool) -> AppError {
    if has_precondition {
        AppError::Conflict(format!(
            "{resource} was modified by another request; reload before saving"
        ))
    } else {
        AppError::not_found(format!("{resource} not found"))
    }
}

fn map_unique_violation(message: &'static str) -> impl Fn(sqlx::Error) -> AppError {
    move |error| {
        if is_unique_violation(&error) {
            AppError::Conflict(message.to_string())
        } else {
            AppError::internal(format!("Database operation failed: {error}"))
        }
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(
        error,
        sqlx::Error::Database(db_error) if db_error.code().as_deref() == Some("23505")
    )
}

async fn invalidate_cache_key(state: &AppState, key: &str) {
    state.runtime_cache.delete(key).await;
}

async fn fetch_daily_item_by_id(state: &AppState, daily_id: i64) -> AppResult<DailyItem> {
    sqlx::query_as::<_, DailyItem>(
        r#"
        SELECT
            d.id::bigint AS id, d.xmin::text AS version,
            d.title,
            d.content,
            d.create_time,
            d.weather,
            COALESCE(d.daily_type, 'note') AS daily_type,
            d.kuma_movie_id::bigint AS kuma_movie_id,
            km.title AS movie_title,
            km.cover AS movie_cover
        FROM daily d
        LEFT JOIN kuma_movie km ON km.id = d.kuma_movie_id
        WHERE d.id = $1 AND d.deleted_at IS NULL
        LIMIT 1
        "#,
    )
    .bind(daily_id)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to get daily: {error}")))?
    .ok_or_else(|| AppError::not_found("Daily not found"))
}

async fn fetch_album_item_by_id(state: &AppState, album_id: i64) -> AppResult<AlbumItem> {
    sqlx::query_as::<_, AlbumItem>(
        r#"
        SELECT
            id::bigint AS id, edit_revision::text AS version,
            title,
            cover,
            class AS class_name,
            like_count::bigint AS like_count,
            img_urls,
            create_time,
            update_time
        FROM album
        WHERE id = $1 AND deleted_at IS NULL
        LIMIT 1
        "#,
    )
    .bind(album_id)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to get album: {error}")))?
    .ok_or_else(|| AppError::not_found("Album not found"))
}

async fn fetch_project_item_by_id(state: &AppState, project_id: i64) -> AppResult<ProjectItem> {
    sqlx::query_as::<_, ProjectItem>(
        r#"
        SELECT
            id::bigint AS id, xmin::text AS version,
            title,
            cover,
            category,
            description,
            content,
            tech_stack,
            project_url,
            github_url,
            sort::bigint AS sort,
            status::bigint AS status,
            create_time,
            update_time
        FROM project
        WHERE id = $1 AND deleted_at IS NULL
        LIMIT 1
        "#,
    )
    .bind(project_id)
    .fetch_optional(&state.db_pool)
    .await
    .map_err(|error| AppError::internal(format!("Failed to get project: {error}")))?
    .ok_or_else(|| AppError::not_found("Project not found"))
}
