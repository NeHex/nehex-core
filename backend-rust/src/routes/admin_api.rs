use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, post, put},
};

use crate::audit_log;
use crate::routes::{
    admin_accounts, admin_ai, admin_auth, admin_backup, admin_comments, admin_content,
    admin_content_lifecycle, admin_dashboard, admin_developer, admin_friends, admin_mail,
    admin_media, admin_privacy, admin_settings, background_jobs,
};
use crate::state::AppState;

const IMAGE_UPLOAD_BODY_LIMIT_BYTES: usize = 25 * 1024 * 1024;
const BACKUP_UPLOAD_BODY_LIMIT_BYTES: usize = 550 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/install/status", get(admin_auth::admin_install_status))
        .route("/install", post(admin_auth::admin_install))
        .route("/auth/login", post(admin_auth::admin_login))
        .route("/auth/me", get(admin_auth::admin_me))
        .route("/auth/public-marker", get(admin_auth::admin_public_marker))
        .route("/auth/logout", post(admin_auth::admin_logout))
        .route("/dashboard", get(admin_dashboard::admin_dashboard_overview))
        .route(
            "/articles",
            get(admin_content::admin_list_articles).post(admin_content::admin_create_article),
        )
        .route(
            "/articles/{article_id}",
            get(admin_content::admin_get_article)
                .put(admin_content::admin_update_article)
                .delete(admin_content::admin_delete_article),
        )
        .route(
            "/dailies",
            get(admin_content::admin_list_dailies).post(admin_content::admin_create_daily),
        )
        .route(
            "/dailies/{daily_id}",
            get(admin_content::admin_get_daily)
                .put(admin_content::admin_update_daily)
                .delete(admin_content::admin_delete_daily),
        )
        .route(
            "/albums",
            get(admin_content::admin_list_albums).post(admin_content::admin_create_album),
        )
        .route(
            "/albums/{album_id}",
            get(admin_content::admin_get_album)
                .put(admin_content::admin_update_album)
                .delete(admin_content::admin_delete_album),
        )
        .route(
            "/pages",
            get(admin_content::admin_list_pages).post(admin_content::admin_create_page),
        )
        .route(
            "/pages/{page_id}",
            get(admin_content::admin_get_page)
                .put(admin_content::admin_update_page)
                .delete(admin_content::admin_delete_page),
        )
        .route(
            "/projects",
            get(admin_content::admin_list_projects).post(admin_content::admin_create_project),
        )
        .route(
            "/projects/{project_id}",
            get(admin_content::admin_get_project)
                .put(admin_content::admin_update_project)
                .delete(admin_content::admin_delete_project),
        )
        .route("/content/trash", get(admin_content_lifecycle::list_trash))
        .route(
            "/content/{resource}/{resource_id}/schedule",
            put(admin_content_lifecycle::update_schedule),
        )
        .route(
            "/content/{resource}/{resource_id}/restore",
            post(admin_content_lifecycle::restore_from_trash),
        )
        .route(
            "/content/{resource}/{resource_id}/purge",
            delete(admin_content_lifecycle::purge_content),
        )
        .route(
            "/content/{resource}/{resource_id}/versions",
            get(admin_content_lifecycle::list_versions),
        )
        .route(
            "/content/{resource}/{resource_id}/versions/{version_id}/restore",
            post(admin_content_lifecycle::restore_version),
        )
        .route(
            "/comments",
            get(admin_comments::admin_list_comments).post(admin_comments::admin_create_comment),
        )
        .route(
            "/comments/{comment_id}",
            put(admin_comments::admin_update_comment).delete(admin_comments::admin_delete_comment),
        )
        .route(
            "/friends",
            get(admin_friends::admin_list_friends).post(admin_friends::admin_create_friend),
        )
        .route(
            "/friends/{friend_id}",
            put(admin_friends::admin_update_friend).delete(admin_friends::admin_delete_friend),
        )
        .route(
            "/friend-applies",
            get(admin_friends::admin_list_friend_applies),
        )
        .route(
            "/friend-applies/{apply_id}/status",
            put(admin_friends::admin_update_friend_apply_status),
        )
        .route(
            "/friend-exchange-info",
            get(admin_friends::admin_get_friend_exchange_info)
                .put(admin_friends::admin_update_friend_exchange_info),
        )
        .route("/media/library", get(admin_media::admin_get_media_library))
        .route(
            "/media/folders",
            post(admin_media::admin_create_media_folder),
        )
        .route(
            "/media/folders/{folder_id}",
            put(admin_media::admin_rename_media_folder)
                .delete(admin_media::admin_delete_media_folder),
        )
        .route(
            "/media/folders/{folder_id}/images",
            get(admin_media::admin_get_media_folder_images),
        )
        .route(
            "/media/images/upload",
            post(admin_media::admin_upload_media_image)
                .layer(DefaultBodyLimit::max(IMAGE_UPLOAD_BODY_LIMIT_BYTES)),
        )
        .route(
            "/media/direct-upload",
            post(admin_media::admin_create_direct_upload),
        )
        .route(
            "/media/direct-upload/complete",
            post(admin_media::admin_complete_direct_upload),
        )
        .route(
            "/media/direct-upload/complete/jobs",
            post(admin_media::admin_complete_direct_upload_job),
        )
        .route(
            "/media/images/move",
            post(admin_media::admin_move_media_images),
        )
        .route(
            "/media/images/{image_id}",
            delete(admin_media::admin_delete_media_image),
        )
        .route(
            "/media/images/{image_id}/visibility",
            put(admin_media::admin_update_media_image_visibility),
        )
        .route(
            "/storage/upload",
            post(admin_media::admin_upload_storage_image)
                .layer(DefaultBodyLimit::max(IMAGE_UPLOAD_BODY_LIMIT_BYTES)),
        )
        .route(
            "/settings",
            get(admin_settings::admin_list_settings).put(admin_settings::admin_update_settings),
        )
        .route(
            "/settings/site-owner",
            get(admin_settings::admin_get_site_owner_profile),
        )
        .route(
            "/ai/article-summary",
            post(admin_ai::admin_generate_article_summary),
        )
        .route(
            "/ai/article-summary/jobs",
            post(admin_ai::admin_generate_article_summary_job),
        )
        .route(
            "/developer/cli/confirm",
            post(admin_developer::admin_confirm_developer_cli),
        )
        .route(
            "/developer/cli/execute",
            post(admin_developer::admin_execute_developer_cli),
        )
        .route(
            "/developer/logs",
            get(admin_developer::admin_list_developer_logs),
        )
        .route(
            "/settings/account",
            put(admin_settings::admin_update_account_settings),
        )
        .route(
            "/settings/kuma-api/test",
            post(admin_settings::admin_test_kuma_api_url),
        )
        .route(
            "/settings/kuma-api/{provider}/{movie_id}",
            get(admin_settings::admin_get_kuma_movie),
        )
        .route(
            "/kuma/movies",
            get(admin_settings::admin_list_kuma_movies)
                .post(admin_settings::admin_create_kuma_movie),
        )
        .route(
            "/kuma/movies/{id}",
            put(admin_settings::admin_update_kuma_movie)
                .delete(admin_settings::admin_delete_kuma_movie),
        )
        .route(
            "/backups",
            get(admin_backup::admin_list_backups).post(admin_backup::admin_create_backup),
        )
        .route("/backups/jobs", post(admin_backup::admin_create_backup_job))
        .route(
            "/backups/upload-restore",
            post(admin_backup::admin_upload_and_restore_backup)
                .layer(DefaultBodyLimit::max(BACKUP_UPLOAD_BODY_LIMIT_BYTES)),
        )
        .route(
            "/backups/restore-jobs",
            get(admin_backup::admin_list_backup_restore_jobs),
        )
        .route(
            "/backups/{filename}",
            delete(admin_backup::admin_delete_backup),
        )
        .route(
            "/backups/{filename}/download",
            get(admin_backup::admin_download_backup),
        )
        .route(
            "/backups/{filename}/restore",
            post(admin_backup::admin_restore_backup),
        )
        .route(
            "/settings/mail/test",
            post(admin_mail::admin_test_mail_smtp),
        )
        .route("/mail-logs", get(admin_mail::admin_list_mail_logs))
        .route("/audit-logs", get(audit_log::list))
        .route("/jobs", get(background_jobs::list_jobs))
        .route(
            "/jobs/{job_id}",
            get(background_jobs::get_job).delete(background_jobs::cancel_job),
        )
        .route("/privacy/export", get(admin_privacy::export_by_email))
        .route(
            "/privacy/anonymize",
            post(admin_privacy::anonymize_by_email),
        )
        .route("/privacy/retention", post(admin_privacy::apply_retention))
        .route(
            "/admin-accounts",
            get(admin_accounts::list).post(admin_accounts::create),
        )
        .route(
            "/admin-accounts/{account_id}",
            put(admin_accounts::update).delete(admin_accounts::delete_account),
        )
}
