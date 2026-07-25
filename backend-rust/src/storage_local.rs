use std::{
    path::{Component, Path, PathBuf},
    time::Duration,
};

use aws_credential_types::Credentials;
use aws_sdk_s3::{
    Client as S3Client, config::Region, presigning::PresigningConfig, primitives::ByteStream,
};
use chrono::{Datelike, Timelike, Utc};
use rand::RngCore;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;

use crate::{
    error::{AppError, AppResult},
    settings_repository::{self, SettingKey, SettingsSnapshot, keys},
    state::AppState,
};

const DEFAULT_LOCAL_ROOT: &str = "storage";
const DEFAULT_LOCAL_PATH_RULE: &str = "/{year}-{month}/{day}/{random_name}.{file_type}";
const DEFAULT_LOCAL_URL_PREFIX: &str = "/storage";
const DEFAULT_OBJECT_PROXY_URL_PREFIX: &str = "/storage/object";
const MAX_IMAGE_SIZE_BYTES: usize = 20 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 80_000_000;
const MAX_MEDIA_SIZE_BYTES: usize = 200 * 1024 * 1024;
const DEFAULT_HI168_SIGNED_URL_EXPIRES_SECONDS: u64 = 3600;
const DIRECT_UPLOAD_EXPIRES_SECONDS: u64 = 900;

const BLOCKED_FILE_EXTENSIONS: &[&str] = &[
    "html", "htm", "js", "mjs", "cjs", "ts", "tsx", "jsx", "php", "py", "sh", "bash", "zsh", "bat",
    "cmd", "ps1", "exe", "dll", "msi", "apk", "jar", "war", "com", "scr",
];

const BLOCKED_CONTENT_TYPES: &[&str] = &[
    "text/html",
    "application/xhtml+xml",
    "application/javascript",
    "text/javascript",
    "application/x-javascript",
    "application/x-msdownload",
    "application/x-msdos-program",
    "application/x-sh",
    "application/x-php",
];

pub struct LocalUploadResult {
    pub provider: String,
    pub key: String,
    pub url: String,
    pub content_type: String,
    pub size_bytes: u64,
}

pub struct DirectUploadIntent {
    pub provider: String,
    pub key: String,
    pub upload_url: String,
    pub expires_seconds: u64,
}

pub struct DownloadedStorageObject {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub content_type: String,
}

impl Drop for DownloadedStorageObject {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

struct ValidatedUpload {
    content_type: String,
    extension: String,
}

struct SanitizedImageFile {
    path: PathBuf,
}

impl Drop for SanitizedImageFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ImageKind {
    Jpeg,
    Png,
    Webp,
    Gif,
    Bmp,
    Avif,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MediaKind {
    Mp4,
    Webm,
    Mp3,
    Wav,
    Ogg,
    Flac,
}

impl MediaKind {
    fn content_type(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::Webm => "video/webm",
            Self::Mp3 => "audio/mpeg",
            Self::Wav => "audio/wav",
            Self::Ogg => "audio/ogg",
            Self::Flac => "audio/flac",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Webm => "webm",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
        }
    }
}

impl ImageKind {
    fn content_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::Avif => "image/avif",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Avif => "avif",
        }
    }
}

#[derive(Clone, Copy)]
enum StorageProvider {
    Local,
    R2,
    S3,
    AliyunOss,
    Hi168S3,
}

#[derive(Clone)]
struct StorageConfig {
    enabled: bool,
    provider: StorageProvider,
    public_base_url: String,
    local_root: String,
    local_path_rule: String,
    r2_endpoint: String,
    r2_bucket: String,
    r2_access_key_id: String,
    r2_secret_access_key: String,
    r2_region: String,
    s3_endpoint: String,
    s3_bucket: String,
    s3_access_key_id: String,
    s3_secret_access_key: String,
    s3_region: String,
    hi168_s3_endpoint: String,
    hi168_s3_bucket: String,
    hi168_s3_access_key_id: String,
    hi168_s3_secret_access_key: String,
    hi168_s3_region: String,
    aliyun_oss_endpoint: String,
    aliyun_oss_bucket: String,
    aliyun_oss_access_key_id: String,
    aliyun_oss_secret_access_key: String,
    aliyun_oss_region: String,
}

#[derive(Clone)]
struct S3ProviderConfig {
    provider_name: &'static str,
    endpoint: String,
    bucket: String,
    access_key_id: String,
    secret_access_key: String,
    region: String,
}

pub async fn upload_file_from_path(
    state: &AppState,
    file_name: &str,
    content_type: &str,
    source_path: &Path,
    size_bytes: u64,
    image_only: bool,
) -> AppResult<LocalUploadResult> {
    let mut source = tokio::fs::File::open(source_path)
        .await
        .map_err(|error| AppError::internal(format!("Failed to open upload temp file: {error}")))?;
    let mut prefix = vec![0_u8; 4096.min(size_bytes as usize)];
    if !prefix.is_empty() {
        use tokio::io::AsyncReadExt;
        source.read_exact(&mut prefix).await.map_err(|error| {
            AppError::Unprocessable(format!("Failed to inspect upload content: {error}"))
        })?;
    }
    let validated = if image_only {
        validate_image_file_with_size(file_name, content_type, &prefix, size_bytes)?
    } else {
        validate_media_file_with_size(file_name, content_type, &prefix, size_bytes)?
    };

    let sanitized_image = if validated.content_type.starts_with("image/") {
        Some(reencode_image(source_path, &validated.extension).await?)
    } else {
        None
    };
    let upload_source_path = sanitized_image
        .as_ref()
        .map(|file| file.path.as_path())
        .unwrap_or(source_path);
    let stored_size_bytes = tokio::fs::metadata(upload_source_path)
        .await
        .map_err(|error| AppError::internal(format!("Failed to inspect upload file: {error}")))?
        .len();

    let config = load_storage_config(state).await?;
    if !config.enabled {
        return Err(AppError::Unprocessable(
            "Object storage is disabled".to_string(),
        ));
    }
    let key = build_object_key(&config.local_path_rule, &validated.extension);
    let (provider_name, url) = match config.provider {
        StorageProvider::Local => {
            let url =
                upload_local_path_to_filesystem(state, &config, &key, upload_source_path).await?;
            ("local".to_string(), url)
        }
        StorageProvider::R2 => {
            let provider = r2_provider(&config);
            upload_s3_compatible_path(
                &provider,
                &key,
                &validated.content_type,
                upload_source_path,
                true,
                false,
            )
            .await?;
            ("r2".to_string(), build_object_proxy_url("", &key))
        }
        StorageProvider::S3 => {
            let provider = s3_provider(&config);
            upload_s3_compatible_path(
                &provider,
                &key,
                &validated.content_type,
                upload_source_path,
                true,
                true,
            )
            .await?;
            ("s3".to_string(), build_object_proxy_url("", &key))
        }
        StorageProvider::AliyunOss => {
            let provider = aliyun_provider(&config);
            upload_s3_compatible_path(
                &provider,
                &key,
                &validated.content_type,
                upload_source_path,
                true,
                true,
            )
            .await?;
            ("aliyun_oss".to_string(), build_object_proxy_url("", &key))
        }
        StorageProvider::Hi168S3 => {
            let mut provider = hi168_provider(&config);
            if provider.region.trim().is_empty() || provider.region.eq_ignore_ascii_case("auto") {
                provider.region = "us-east-1".to_string();
            }
            upload_s3_compatible_path(
                &provider,
                &key,
                &validated.content_type,
                upload_source_path,
                false,
                true,
            )
            .await?;
            ("hi168_s3".to_string(), build_object_proxy_url("", &key))
        }
    };

    Ok(LocalUploadResult {
        provider: provider_name,
        key,
        url,
        content_type: validated.content_type,
        size_bytes: stored_size_bytes,
    })
}

pub async fn create_presigned_direct_upload(
    state: &AppState,
    file_name: &str,
    content_type: &str,
    size_bytes: u64,
) -> AppResult<DirectUploadIntent> {
    validate_direct_upload_declaration(file_name, content_type, size_bytes)?;
    let config = load_storage_config(state).await?;
    if !config.enabled {
        return Err(AppError::Unprocessable(
            "Object storage is disabled".to_string(),
        ));
    }
    let (provider_name, provider) = active_external_provider(&config)?;
    let extension = file_extension(file_name);
    let extension = if extension.is_empty() {
        "bin".to_string()
    } else {
        extension
    };
    let key = format!(
        "direct-upload/{:04}{:02}{:02}/{}.{}",
        Utc::now().year(),
        Utc::now().month(),
        Utc::now().day(),
        random_name(16),
        extension
    );
    let upload_url = presign_s3_put_url(
        &provider,
        &key,
        content_type,
        size_bytes,
        DIRECT_UPLOAD_EXPIRES_SECONDS,
    )
    .await?;
    Ok(DirectUploadIntent {
        provider: provider_name,
        key,
        upload_url,
        expires_seconds: DIRECT_UPLOAD_EXPIRES_SECONDS,
    })
}

pub async fn download_direct_upload(
    state: &AppState,
    provider_name: &str,
    object_key: &str,
    expected_size_bytes: u64,
) -> AppResult<DownloadedStorageObject> {
    if expected_size_bytes == 0 || expected_size_bytes > MAX_MEDIA_SIZE_BYTES as u64 {
        return Err(AppError::Unprocessable(
            "Invalid direct upload size".to_string(),
        ));
    }
    let normalized_key = sanitize_relative_path(object_key)
        .filter(|key| key.starts_with("direct-upload/"))
        .ok_or_else(|| AppError::Unprocessable("Invalid direct upload key".to_string()))?;
    let config = load_storage_config(state).await?;
    let provider = provider_config_by_name(&config, provider_name)?;
    download_s3_object(&provider, &normalized_key, expected_size_bytes).await
}

async fn reencode_image(source_path: &Path, extension: &str) -> AppResult<SanitizedImageFile> {
    let source_path = source_path.to_path_buf();
    let extension = extension.to_string();
    tokio::task::spawn_blocking(move || {
        let format = match extension.as_str() {
            "jpg" => image::ImageFormat::Jpeg,
            "png" => image::ImageFormat::Png,
            "webp" => image::ImageFormat::WebP,
            "gif" => image::ImageFormat::Gif,
            "bmp" => image::ImageFormat::Bmp,
            "avif" => image::ImageFormat::Avif,
            _ => {
                return Err(AppError::Unprocessable(
                    "Unsupported image format".to_string(),
                ));
            }
        };
        let reader = image::ImageReader::open(&source_path)
            .map_err(|error| AppError::Unprocessable(format!("Failed to open image: {error}")))?
            .with_guessed_format()
            .map_err(|error| {
                AppError::Unprocessable(format!("Failed to identify image format: {error}"))
            })?;
        let (width, height) = reader.into_dimensions().map_err(|error| {
            AppError::Unprocessable(format!("Failed to read image dimensions: {error}"))
        })?;
        let pixels = u64::from(width).saturating_mul(u64::from(height));
        if width == 0 || height == 0 || pixels > MAX_IMAGE_PIXELS {
            return Err(AppError::Unprocessable(format!(
                "Image dimensions exceed the {MAX_IMAGE_PIXELS} pixel limit"
            )));
        }

        let image = image::ImageReader::open(&source_path)
            .map_err(|error| AppError::Unprocessable(format!("Failed to reopen image: {error}")))?
            .with_guessed_format()
            .map_err(|error| {
                AppError::Unprocessable(format!("Failed to identify image format: {error}"))
            })?
            .decode()
            .map_err(|error| {
                AppError::Unprocessable(format!("Failed to decode complete image: {error}"))
            })?;
        let path = std::env::temp_dir().join(format!(
            "nehex-sanitized-image-{}.{}",
            uuid::Uuid::new_v4(),
            extension
        ));
        if let Err(error) = image.save_with_format(&path, format) {
            let _ = std::fs::remove_file(&path);
            return Err(AppError::Unprocessable(format!(
                "Failed to sanitize image: {error}"
            )));
        }
        Ok(SanitizedImageFile { path })
    })
    .await
    .map_err(|error| AppError::internal(format!("Image sanitizer task failed: {error}")))?
}

pub async fn resolve_local_file(state: &AppState, file_path: &str) -> AppResult<Option<PathBuf>> {
    let config = load_storage_config(state).await?;
    let root = resolve_local_root(state, &config.local_root);
    let relative = sanitize_relative_path(file_path);
    let Some(relative) = relative else {
        return Ok(None);
    };

    let root = match tokio::fs::canonicalize(&root).await {
        Ok(path) => path,
        Err(_) => return Ok(None),
    };
    let target = root.join(relative);
    let target = match tokio::fs::canonicalize(&target).await {
        Ok(path) => path,
        Err(_) => return Ok(None),
    };
    if !is_path_within_root(&target, &root) {
        return Ok(None);
    }
    let metadata = tokio::fs::symlink_metadata(&target).await;
    if let Ok(metadata) = metadata
        && metadata.is_file()
        && !metadata.file_type().is_symlink()
    {
        return Ok(Some(target));
    }

    Ok(None)
}

pub async fn resolve_object_access_url(
    state: &AppState,
    provider_name: &str,
    object_key: &str,
) -> AppResult<String> {
    let normalized_key = sanitize_relative_path(object_key)
        .ok_or_else(|| AppError::not_found("Storage object not found"))?;
    let config = load_storage_config(state).await?;
    if !config.enabled {
        return Err(AppError::not_found("Storage object not found"));
    }

    let provider = provider_config_by_name(&config, provider_name)?;
    presign_s3_get_url(
        &provider,
        &normalized_key,
        DEFAULT_HI168_SIGNED_URL_EXPIRES_SECONDS,
    )
    .await
}

pub async fn delete_uploaded_object(
    state: &AppState,
    provider_name: &str,
    object_key: &str,
) -> AppResult<()> {
    let normalized_key = sanitize_relative_path(object_key)
        .ok_or_else(|| AppError::Unprocessable("Invalid storage object key".to_string()))?;
    let config = load_storage_config(state).await?;
    if provider_name.eq_ignore_ascii_case("local") {
        return delete_local_object(state, &config, Path::new(&normalized_key)).await;
    }
    let provider = provider_config_by_name(&config, provider_name)?;
    delete_s3_compatible_object(&provider, &normalized_key).await
}

pub fn build_object_proxy_path(object_key: &str) -> String {
    build_object_proxy_url("", object_key)
}

async fn upload_local_path_to_filesystem(
    state: &AppState,
    config: &StorageConfig,
    key: &str,
    source_path: &Path,
) -> AppResult<String> {
    let root = resolve_local_root(state, &config.local_root);
    tokio::fs::create_dir_all(&root)
        .await
        .map_err(|error| AppError::internal(format!("Failed to create storage root: {error}")))?;
    let relative_path = sanitize_relative_path(key)
        .ok_or_else(|| AppError::internal("Failed to normalize upload path".to_string()))?;
    let target = root.join(&relative_path);
    if !is_path_within_root(&target, &root) {
        return Err(AppError::internal(
            "Resolved upload path escapes storage root".to_string(),
        ));
    }
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|error| {
            AppError::internal(format!("Failed to create upload parent: {error}"))
        })?;
    }
    tokio::fs::copy(source_path, &target)
        .await
        .map_err(|error| AppError::internal(format!("Failed to save upload file: {error}")))?;
    Ok(build_local_public_url(
        &config.public_base_url,
        &relative_path,
    ))
}

fn r2_provider(config: &StorageConfig) -> S3ProviderConfig {
    S3ProviderConfig {
        provider_name: "Cloudflare R2",
        endpoint: config.r2_endpoint.clone(),
        bucket: config.r2_bucket.clone(),
        access_key_id: config.r2_access_key_id.clone(),
        secret_access_key: config.r2_secret_access_key.clone(),
        region: if config.r2_region.trim().is_empty() {
            "auto".to_string()
        } else {
            config.r2_region.clone()
        },
    }
}

fn s3_provider(config: &StorageConfig) -> S3ProviderConfig {
    S3ProviderConfig {
        provider_name: "S3 object storage",
        endpoint: config.s3_endpoint.clone(),
        bucket: config.s3_bucket.clone(),
        access_key_id: config.s3_access_key_id.clone(),
        secret_access_key: config.s3_secret_access_key.clone(),
        region: config.s3_region.clone(),
    }
}

async fn presign_s3_get_url(
    provider: &S3ProviderConfig,
    object_key: &str,
    expires_seconds: u64,
) -> AppResult<String> {
    validate_s3_provider(provider)?;

    let credentials = Credentials::new(
        provider.access_key_id.clone(),
        provider.secret_access_key.clone(),
        None,
        None,
        "object-storage",
    );
    let region_candidates = build_region_candidates(&provider.region, &provider.endpoint, true);

    let mut last_error = String::new();
    for region_text in region_candidates {
        for force_path_style in [true, false] {
            let conf = aws_sdk_s3::config::Builder::new()
                .region(Region::new(region_text.clone()))
                .credentials_provider(credentials.clone())
                .endpoint_url(provider.endpoint.clone())
                .force_path_style(force_path_style)
                .build();
            let client = S3Client::from_conf(conf);

            let presign_config = PresigningConfig::expires_in(Duration::from_secs(expires_seconds))
                .map_err(|error| {
                    AppError::internal(format!("Failed to build object presign config: {error}"))
                })?;

            match client
                .get_object()
                .bucket(provider.bucket.clone())
                .key(object_key.to_string())
                .presigned(presign_config)
                .await
            {
                Ok(request) => return Ok(request.uri().to_string()),
                Err(error) => {
                    last_error = format!(
                        "region={region_text}, path_style={force_path_style}, error={error}"
                    );
                }
            }
        }
    }

    Err(AppError::Unprocessable(if last_error.is_empty() {
        format!("Failed to presign {} object url", provider.provider_name)
    } else {
        format!(
            "Failed to presign {} object url: {last_error}",
            provider.provider_name
        )
    }))
}

async fn presign_s3_put_url(
    provider: &S3ProviderConfig,
    object_key: &str,
    content_type: &str,
    size_bytes: u64,
    expires_seconds: u64,
) -> AppResult<String> {
    validate_s3_provider(provider)?;
    let credentials = Credentials::new(
        provider.access_key_id.clone(),
        provider.secret_access_key.clone(),
        None,
        None,
        "object-storage",
    );
    let mut last_error = String::new();
    for region_text in build_region_candidates(&provider.region, &provider.endpoint, true) {
        for force_path_style in [true, false] {
            let conf = aws_sdk_s3::config::Builder::new()
                .region(Region::new(region_text.clone()))
                .credentials_provider(credentials.clone())
                .endpoint_url(provider.endpoint.clone())
                .force_path_style(force_path_style)
                .build();
            let client = S3Client::from_conf(conf);
            let presign_config = PresigningConfig::expires_in(Duration::from_secs(expires_seconds))
                .map_err(|error| {
                    AppError::internal(format!("Failed to build upload presign config: {error}"))
                })?;
            match client
                .put_object()
                .bucket(provider.bucket.clone())
                .key(object_key.to_string())
                .content_type(content_type.to_string())
                .content_length(size_bytes.min(i64::MAX as u64) as i64)
                .presigned(presign_config)
                .await
            {
                Ok(request) => return Ok(request.uri().to_string()),
                Err(error) => {
                    last_error = format!(
                        "region={region_text}, path_style={force_path_style}, error={error}"
                    );
                }
            }
        }
    }
    Err(AppError::Unprocessable(format!(
        "Failed to presign {} direct upload: {last_error}",
        provider.provider_name
    )))
}

fn aliyun_provider(config: &StorageConfig) -> S3ProviderConfig {
    S3ProviderConfig {
        provider_name: "Aliyun OSS",
        endpoint: config.aliyun_oss_endpoint.clone(),
        bucket: config.aliyun_oss_bucket.clone(),
        access_key_id: config.aliyun_oss_access_key_id.clone(),
        secret_access_key: config.aliyun_oss_secret_access_key.clone(),
        region: config.aliyun_oss_region.clone(),
    }
}

fn hi168_provider(config: &StorageConfig) -> S3ProviderConfig {
    S3ProviderConfig {
        provider_name: "HI168 S3",
        endpoint: config.hi168_s3_endpoint.clone(),
        bucket: config.hi168_s3_bucket.clone(),
        access_key_id: config.hi168_s3_access_key_id.clone(),
        secret_access_key: config.hi168_s3_secret_access_key.clone(),
        region: config.hi168_s3_region.clone(),
    }
}

async fn upload_s3_compatible_path(
    provider: &S3ProviderConfig,
    object_key: &str,
    content_type: &str,
    source_path: &Path,
    allow_virtual_host_retry: bool,
    include_us_east_fallback: bool,
) -> AppResult<()> {
    validate_s3_provider(provider)?;
    let region_candidates = build_region_candidates(
        &provider.region,
        &provider.endpoint,
        include_us_east_fallback,
    );
    let credentials = Credentials::new(
        provider.access_key_id.clone(),
        provider.secret_access_key.clone(),
        None,
        None,
        "object-storage",
    );
    let attempts = if allow_virtual_host_retry {
        vec![true, false]
    } else {
        vec![true]
    };
    let mut last_error = String::new();
    for region_text in region_candidates {
        for force_path_style in attempts.iter().copied() {
            let body = ByteStream::from_path(source_path).await.map_err(|error| {
                AppError::internal(format!("Failed to stream upload temp file: {error}"))
            })?;
            let conf = aws_sdk_s3::config::Builder::new()
                .region(Region::new(region_text.clone()))
                .credentials_provider(credentials.clone())
                .endpoint_url(provider.endpoint.clone())
                .force_path_style(force_path_style)
                .build();
            let client = S3Client::from_conf(conf);
            let mut request = client
                .put_object()
                .bucket(provider.bucket.clone())
                .key(object_key.to_string())
                .body(body);
            if !content_type.trim().is_empty() {
                request = request.content_type(content_type.trim().to_string());
            }
            match request.send().await {
                Ok(_) => return Ok(()),
                Err(error) => {
                    last_error = format!(
                        "region={region_text}, path_style={force_path_style}, error={error}"
                    );
                }
            }
        }
    }
    Err(AppError::Unprocessable(format!(
        "{} upload failed: {}",
        provider.provider_name,
        if last_error.is_empty() {
            "unknown error"
        } else {
            &last_error
        }
    )))
}

fn validate_s3_provider(provider: &S3ProviderConfig) -> AppResult<()> {
    if provider.endpoint.trim().is_empty()
        || provider.bucket.trim().is_empty()
        || provider.access_key_id.trim().is_empty()
        || provider.secret_access_key.trim().is_empty()
    {
        return Err(AppError::Unprocessable(format!(
            "{} config is incomplete",
            provider.provider_name
        )));
    }
    Ok(())
}

fn provider_config_by_name(
    config: &StorageConfig,
    provider_name: &str,
) -> AppResult<S3ProviderConfig> {
    match provider_name.trim().to_ascii_lowercase().as_str() {
        "r2" => Ok(r2_provider(config)),
        "s3" => Ok(s3_provider(config)),
        "aliyun_oss" | "oss" => Ok(aliyun_provider(config)),
        "hi168_s3" => Ok(hi168_provider(config)),
        _ => Err(AppError::not_found("Storage object provider not found")),
    }
}

fn active_external_provider(config: &StorageConfig) -> AppResult<(String, S3ProviderConfig)> {
    match config.provider {
        StorageProvider::R2 => Ok(("r2".to_string(), r2_provider(config))),
        StorageProvider::S3 => Ok(("s3".to_string(), s3_provider(config))),
        StorageProvider::AliyunOss => Ok(("aliyun_oss".to_string(), aliyun_provider(config))),
        StorageProvider::Hi168S3 => Ok(("hi168_s3".to_string(), hi168_provider(config))),
        StorageProvider::Local => Err(AppError::Unprocessable(
            "Direct upload requires an external object storage provider".to_string(),
        )),
    }
}

async fn download_s3_object(
    provider: &S3ProviderConfig,
    object_key: &str,
    expected_size_bytes: u64,
) -> AppResult<DownloadedStorageObject> {
    validate_s3_provider(provider)?;
    let credentials = Credentials::new(
        provider.access_key_id.clone(),
        provider.secret_access_key.clone(),
        None,
        None,
        "object-storage",
    );
    let mut last_error = String::new();
    for region_text in build_region_candidates(&provider.region, &provider.endpoint, true) {
        for force_path_style in [true, false] {
            let conf = aws_sdk_s3::config::Builder::new()
                .region(Region::new(region_text.clone()))
                .credentials_provider(credentials.clone())
                .endpoint_url(provider.endpoint.clone())
                .force_path_style(force_path_style)
                .build();
            let client = S3Client::from_conf(conf);
            let response = match client
                .get_object()
                .bucket(provider.bucket.clone())
                .key(object_key.to_string())
                .send()
                .await
            {
                Ok(response) => response,
                Err(error) => {
                    last_error = format!(
                        "region={region_text}, path_style={force_path_style}, error={error}"
                    );
                    continue;
                }
            };
            let declared_length = response.content_length.unwrap_or_default().max(0) as u64;
            if declared_length != expected_size_bytes {
                return Err(AppError::Unprocessable(
                    "Direct upload object size does not match the signed request".to_string(),
                ));
            }
            let content_type = response
                .content_type
                .unwrap_or_else(|| "application/octet-stream".to_string());
            let path =
                std::env::temp_dir().join(format!("nehex-direct-upload-{}", uuid::Uuid::new_v4()));
            let mut output = tokio::fs::File::create(&path).await.map_err(|error| {
                AppError::internal(format!("Failed to create direct upload temp file: {error}"))
            })?;
            let mut body = response.body.into_async_read();
            let mut buffer = vec![0_u8; 64 * 1024];
            let mut received = 0_u64;
            loop {
                let count = body.read(&mut buffer).await.map_err(|error| {
                    AppError::Unprocessable(format!("Failed to read direct upload object: {error}"))
                })?;
                if count == 0 {
                    break;
                }
                received = received.saturating_add(count as u64);
                if received > expected_size_bytes {
                    let _ = tokio::fs::remove_file(&path).await;
                    return Err(AppError::Unprocessable(
                        "Direct upload object exceeded the signed size".to_string(),
                    ));
                }
                output.write_all(&buffer[..count]).await.map_err(|error| {
                    AppError::internal(format!("Failed to write direct upload temp file: {error}"))
                })?;
            }
            output.flush().await.map_err(|error| {
                AppError::internal(format!("Failed to flush direct upload temp file: {error}"))
            })?;
            if received != expected_size_bytes {
                let _ = tokio::fs::remove_file(&path).await;
                return Err(AppError::Unprocessable(
                    "Direct upload object was incomplete".to_string(),
                ));
            }
            return Ok(DownloadedStorageObject {
                path,
                size_bytes: received,
                content_type,
            });
        }
    }
    Err(AppError::Unprocessable(format!(
        "Failed to download {} direct upload: {last_error}",
        provider.provider_name
    )))
}

async fn delete_s3_compatible_object(
    provider: &S3ProviderConfig,
    object_key: &str,
) -> AppResult<()> {
    validate_s3_provider(provider)?;
    let credentials = Credentials::new(
        provider.access_key_id.clone(),
        provider.secret_access_key.clone(),
        None,
        None,
        "object-storage",
    );
    let mut last_error = String::new();
    for region_text in build_region_candidates(&provider.region, &provider.endpoint, true) {
        for force_path_style in [true, false] {
            let conf = aws_sdk_s3::config::Builder::new()
                .region(Region::new(region_text.clone()))
                .credentials_provider(credentials.clone())
                .endpoint_url(provider.endpoint.clone())
                .force_path_style(force_path_style)
                .build();
            let client = S3Client::from_conf(conf);
            match client
                .delete_object()
                .bucket(provider.bucket.clone())
                .key(object_key.to_string())
                .send()
                .await
            {
                Ok(_) => return Ok(()),
                Err(error) => {
                    last_error = format!(
                        "region={region_text}, path_style={force_path_style}, error={error}"
                    );
                }
            }
        }
    }
    Err(AppError::Unprocessable(format!(
        "{} delete failed: {last_error}",
        provider.provider_name
    )))
}

async fn delete_local_object(
    state: &AppState,
    config: &StorageConfig,
    object_key: &Path,
) -> AppResult<()> {
    let root = resolve_local_root(state, &config.local_root);
    let canonical_root = match tokio::fs::canonicalize(&root).await {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AppError::internal(format!(
                "Failed to resolve storage root: {error}"
            )));
        }
    };
    let target = canonical_root.join(object_key);
    let canonical_target = match tokio::fs::canonicalize(&target).await {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AppError::internal(format!(
                "Failed to resolve storage object: {error}"
            )));
        }
    };
    if !is_path_within_root(&canonical_target, &canonical_root) {
        return Err(AppError::Unprocessable(
            "Storage object escapes configured root".to_string(),
        ));
    }
    let metadata = tokio::fs::symlink_metadata(&canonical_target)
        .await
        .map_err(|error| {
            AppError::internal(format!("Failed to inspect storage object: {error}"))
        })?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(AppError::Unprocessable(
            "Storage object is not a regular file".to_string(),
        ));
    }
    tokio::fs::remove_file(canonical_target)
        .await
        .map_err(|error| AppError::internal(format!("Failed to delete storage object: {error}")))
}

fn build_region_candidates(
    configured_region: &str,
    endpoint: &str,
    include_us_east_fallback: bool,
) -> Vec<String> {
    let mut values = Vec::<String>::new();

    let configured = configured_region.trim();
    if !configured.is_empty() && !configured.eq_ignore_ascii_case("auto") {
        values.push(configured.to_string());
    }

    let inferred = infer_region_from_endpoint(endpoint, "");
    if !inferred.is_empty() {
        values.push(inferred);
    }

    if include_us_east_fallback {
        values.push("us-east-1".to_string());
    }

    if values.is_empty() {
        values.push("us-east-1".to_string());
    }

    let mut deduped = Vec::<String>::new();
    for value in values {
        if deduped.iter().any(|item| item.eq_ignore_ascii_case(&value)) {
            continue;
        }
        deduped.push(value);
    }
    deduped
}

fn infer_region_from_endpoint(endpoint: &str, fallback: &str) -> String {
    let host = if let Ok(parsed) = Url::parse(endpoint) {
        parsed.host_str().unwrap_or_default().to_lowercase()
    } else {
        endpoint.to_lowercase()
    };

    if let Some(index) = host.find("oss-") {
        let candidate = &host[index + 4..];
        if let Some(end) = candidate.find('.') {
            let value = &candidate[..end];
            if value.contains('-') {
                return value.to_string();
            }
        }
    }

    if let Some(index) = host.find("s3.") {
        let candidate = &host[index + 3..];
        if let Some(end) = candidate.find('.') {
            let value = &candidate[..end];
            if value.contains('-') {
                return value.to_string();
            }
        }
    }

    if let Some(index) = host.find("s3-") {
        let candidate = &host[index + 3..];
        if let Some(end) = candidate.find('.') {
            let value = &candidate[..end];
            if value.contains('-') {
                return value.to_string();
            }
        }
    }

    fallback.to_string()
}

fn resolve_local_root(state: &AppState, local_root: &str) -> PathBuf {
    let candidate = PathBuf::from(local_root.trim());
    if candidate.is_absolute() {
        candidate
    } else {
        state.paths.project_root.join(candidate)
    }
}

async fn load_storage_config(state: &AppState) -> AppResult<StorageConfig> {
    let settings = settings_repository::load(
        &state.db_pool,
        &[
            keys::OBJECT_STORAGE_PROVIDER,
            keys::OBJECT_STORAGE_ENABLED,
            keys::OBJECT_STORAGE_PUBLIC_BASE_URL,
            keys::OBJECT_STORAGE_LOCAL_ROOT,
            keys::OBJECT_STORAGE_LOCAL_PATH_RULE,
            keys::OBJECT_STORAGE_R2_ENDPOINT,
            keys::OBJECT_STORAGE_R2_BUCKET,
            keys::OBJECT_STORAGE_R2_ACCESS_KEY_ID,
            keys::OBJECT_STORAGE_R2_SECRET_ACCESS_KEY,
            keys::OBJECT_STORAGE_R2_REGION,
            keys::OBJECT_STORAGE_S3_ENDPOINT,
            keys::OBJECT_STORAGE_S3_BUCKET,
            keys::OBJECT_STORAGE_S3_ACCESS_KEY_ID,
            keys::OBJECT_STORAGE_S3_SECRET_ACCESS_KEY,
            keys::OBJECT_STORAGE_S3_REGION,
            keys::OBJECT_STORAGE_HI168_S3_ENDPOINT,
            keys::OBJECT_STORAGE_HI168_S3_BUCKET,
            keys::OBJECT_STORAGE_HI168_S3_ACCESS_KEY_ID,
            keys::OBJECT_STORAGE_HI168_S3_SECRET_ACCESS_KEY,
            keys::OBJECT_STORAGE_HI168_S3_REGION,
            keys::OBJECT_STORAGE_ALIYUN_OSS_ENDPOINT,
            keys::OBJECT_STORAGE_ALIYUN_OSS_BUCKET,
            keys::OBJECT_STORAGE_ALIYUN_OSS_ACCESS_KEY_ID,
            keys::OBJECT_STORAGE_ALIYUN_OSS_SECRET_ACCESS_KEY,
            keys::OBJECT_STORAGE_ALIYUN_OSS_REGION,
            keys::LEGACY_OBJECT_STORAGE_OSS_ENDPOINT,
            keys::LEGACY_OBJECT_STORAGE_OSS_BUCKET,
            keys::LEGACY_OBJECT_STORAGE_OSS_ACCESS_KEY_ID,
            keys::LEGACY_OBJECT_STORAGE_OSS_SECRET_ACCESS_KEY,
        ],
    )
    .await?;

    let provider_value = settings.optional_string(keys::OBJECT_STORAGE_PROVIDER);
    let provider = normalize_provider(provider_value.as_deref());
    let enabled = settings.boolean(keys::OBJECT_STORAGE_ENABLED, true);

    let hi168_endpoint_raw = settings.string(keys::OBJECT_STORAGE_HI168_S3_ENDPOINT, "");
    let (hi168_s3_endpoint, hi168_bucket_from_endpoint) =
        normalize_endpoint_with_bucket_fallback(&hi168_endpoint_raw);
    let hi168_s3_bucket = settings
        .optional_string(keys::OBJECT_STORAGE_HI168_S3_BUCKET)
        .or(hi168_bucket_from_endpoint)
        .unwrap_or_default();

    Ok(StorageConfig {
        provider,
        enabled,
        public_base_url: normalize_base_url(
            &settings.string(keys::OBJECT_STORAGE_PUBLIC_BASE_URL, ""),
        ),
        local_root: settings.string(keys::OBJECT_STORAGE_LOCAL_ROOT, DEFAULT_LOCAL_ROOT),
        local_path_rule: settings.string(
            keys::OBJECT_STORAGE_LOCAL_PATH_RULE,
            DEFAULT_LOCAL_PATH_RULE,
        ),
        r2_endpoint: normalize_endpoint(&settings.string(keys::OBJECT_STORAGE_R2_ENDPOINT, "")),
        r2_bucket: settings.string(keys::OBJECT_STORAGE_R2_BUCKET, ""),
        r2_access_key_id: settings.string(keys::OBJECT_STORAGE_R2_ACCESS_KEY_ID, ""),
        r2_secret_access_key: settings.string(keys::OBJECT_STORAGE_R2_SECRET_ACCESS_KEY, ""),
        r2_region: settings.string(keys::OBJECT_STORAGE_R2_REGION, "auto"),
        s3_endpoint: normalize_endpoint(
            read_setting_with_fallback(
                &settings,
                keys::OBJECT_STORAGE_S3_ENDPOINT,
                &[keys::LEGACY_OBJECT_STORAGE_OSS_ENDPOINT],
            )
            .as_deref()
            .unwrap_or(""),
        ),
        s3_bucket: read_setting_with_fallback(
            &settings,
            keys::OBJECT_STORAGE_S3_BUCKET,
            &[keys::LEGACY_OBJECT_STORAGE_OSS_BUCKET],
        )
        .unwrap_or_default(),
        s3_access_key_id: read_setting_with_fallback(
            &settings,
            keys::OBJECT_STORAGE_S3_ACCESS_KEY_ID,
            &[keys::LEGACY_OBJECT_STORAGE_OSS_ACCESS_KEY_ID],
        )
        .unwrap_or_default(),
        s3_secret_access_key: read_setting_with_fallback(
            &settings,
            keys::OBJECT_STORAGE_S3_SECRET_ACCESS_KEY,
            &[keys::LEGACY_OBJECT_STORAGE_OSS_SECRET_ACCESS_KEY],
        )
        .unwrap_or_default(),
        s3_region: settings.string(keys::OBJECT_STORAGE_S3_REGION, ""),
        hi168_s3_endpoint,
        hi168_s3_bucket,
        hi168_s3_access_key_id: settings.string(keys::OBJECT_STORAGE_HI168_S3_ACCESS_KEY_ID, ""),
        hi168_s3_secret_access_key: settings
            .string(keys::OBJECT_STORAGE_HI168_S3_SECRET_ACCESS_KEY, ""),
        hi168_s3_region: settings.string(keys::OBJECT_STORAGE_HI168_S3_REGION, ""),
        aliyun_oss_endpoint: normalize_endpoint(
            &settings.string(keys::OBJECT_STORAGE_ALIYUN_OSS_ENDPOINT, ""),
        ),
        aliyun_oss_bucket: settings.string(keys::OBJECT_STORAGE_ALIYUN_OSS_BUCKET, ""),
        aliyun_oss_access_key_id: settings
            .string(keys::OBJECT_STORAGE_ALIYUN_OSS_ACCESS_KEY_ID, ""),
        aliyun_oss_secret_access_key: settings
            .string(keys::OBJECT_STORAGE_ALIYUN_OSS_SECRET_ACCESS_KEY, ""),
        aliyun_oss_region: settings.string(keys::OBJECT_STORAGE_ALIYUN_OSS_REGION, ""),
    })
}

fn normalize_provider(value: Option<&str>) -> StorageProvider {
    let text = value.unwrap_or_default().trim().to_lowercase();
    match text.as_str() {
        "r2" => StorageProvider::R2,
        "s3" => StorageProvider::S3,
        "aliyun_oss" => StorageProvider::AliyunOss,
        "hi168_s3" => StorageProvider::Hi168S3,
        "oss" => StorageProvider::S3,
        _ => StorageProvider::Local,
    }
}

fn normalize_endpoint(value: &str) -> String {
    normalize_endpoint_with_bucket_fallback(value).0
}

fn normalize_endpoint_with_bucket_fallback(value: &str) -> (String, Option<String>) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }

    let endpoint = if trimmed.contains("://") {
        trimmed.trim_end_matches('/').to_string()
    } else {
        format!("https://{}", trimmed.trim_end_matches('/'))
    };

    let Ok(parsed) = Url::parse(&endpoint) else {
        return (endpoint, None);
    };
    let Some(host) = parsed.host_str() else {
        return (endpoint, None);
    };

    let port = parsed
        .port()
        .map(|value| format!(":{value}"))
        .unwrap_or_default();
    let normalized_endpoint = format!("{}://{host}{port}", parsed.scheme());

    let bucket_from_path = parsed
        .path_segments()
        .and_then(|segments| {
            segments
                .filter(|segment| !segment.trim().is_empty())
                .map(|segment| segment.trim().to_string())
                .next()
        })
        .filter(|bucket| !bucket.is_empty());

    (normalized_endpoint, bucket_from_path)
}

fn normalize_base_url(value: &str) -> String {
    let text = value.trim();
    if text.is_empty() {
        return String::new();
    }
    if let Ok(parsed) = Url::parse(text) {
        let scheme = parsed.scheme().to_lowercase();
        if scheme == "http" || scheme == "https" {
            return text.trim_end_matches('/').to_string();
        }
    }
    String::new()
}

fn read_setting_with_fallback(
    settings: &SettingsSnapshot,
    primary: SettingKey,
    fallback_keys: &[SettingKey],
) -> Option<String> {
    if let Some(value) = settings.optional_string(primary) {
        return Some(value);
    }
    for key in fallback_keys {
        if let Some(value) = settings.optional_string(*key) {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
fn validate_image_file(
    file_name: &str,
    content_type: &str,
    content: &[u8],
) -> AppResult<ValidatedUpload> {
    validate_image_file_with_size(file_name, content_type, content, content.len() as u64)
}

fn validate_image_file_with_size(
    file_name: &str,
    content_type: &str,
    content_prefix: &[u8],
    size_bytes: u64,
) -> AppResult<ValidatedUpload> {
    if size_bytes == 0 {
        return Err(AppError::Unprocessable("Upload file is empty".to_string()));
    }
    if size_bytes > MAX_IMAGE_SIZE_BYTES as u64 {
        return Err(AppError::Unprocessable(
            "Image size cannot exceed 20MB".to_string(),
        ));
    }

    reject_active_content(file_name, content_type, content_prefix)?;
    let Some(kind) = detect_image_kind(content_prefix) else {
        return Err(AppError::Unprocessable(
            "Upload content is not a supported image".to_string(),
        ));
    };

    let normalized_content_type = normalize_content_type(content_type);
    if normalized_content_type.starts_with("image/")
        && normalized_content_type != kind.content_type()
        && normalized_content_type != "application/octet-stream"
    {
        return Err(AppError::Unprocessable(
            "Image content does not match content_type".to_string(),
        ));
    }

    let extension = normalize_extension(
        &Path::new(file_name)
            .extension()
            .map(|value| value.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
    );
    if is_image_extension(&extension) && extension != kind.extension() {
        return Err(AppError::Unprocessable(
            "Image content does not match file extension".to_string(),
        ));
    }

    Ok(ValidatedUpload {
        content_type: kind.content_type().to_string(),
        extension: kind.extension().to_string(),
    })
}

#[cfg(test)]
fn validate_media_file(
    file_name: &str,
    content_type: &str,
    content: &[u8],
) -> AppResult<ValidatedUpload> {
    validate_media_file_with_size(file_name, content_type, content, content.len() as u64)
}

fn validate_media_file_with_size(
    file_name: &str,
    content_type: &str,
    content_prefix: &[u8],
    size_bytes: u64,
) -> AppResult<ValidatedUpload> {
    if size_bytes == 0 {
        return Err(AppError::Unprocessable("Upload file is empty".to_string()));
    }
    if size_bytes > MAX_MEDIA_SIZE_BYTES as u64 {
        return Err(AppError::Unprocessable(
            "Upload file exceeds 200 MB".to_string(),
        ));
    }

    reject_active_content(file_name, content_type, content_prefix)?;
    if detect_image_kind(content_prefix).is_some()
        || normalize_content_type(content_type).starts_with("image/")
        || is_image_extension(&file_extension(file_name))
    {
        return validate_image_file_with_size(file_name, content_type, content_prefix, size_bytes);
    }

    let normalized_content_type = normalize_content_type(content_type);
    if BLOCKED_CONTENT_TYPES.contains(&normalized_content_type.as_str()) {
        return Err(AppError::Unprocessable(
            "Unsupported upload content_type".to_string(),
        ));
    }

    let normalized_ext = file_extension(file_name);
    if BLOCKED_FILE_EXTENSIONS.contains(&normalized_ext.as_str()) {
        return Err(AppError::Unprocessable(
            "Unsupported upload file extension".to_string(),
        ));
    }

    if normalized_content_type.starts_with("audio/")
        || normalized_content_type.starts_with("video/")
        || matches!(
            normalized_ext.as_str(),
            "mp4" | "webm" | "mp3" | "wav" | "ogg" | "flac"
        )
    {
        let Some(kind) = detect_media_kind(content_prefix) else {
            return Err(AppError::Unprocessable(
                "Upload content is not a supported audio or video file".to_string(),
            ));
        };
        if normalized_content_type != "application/octet-stream"
            && !normalized_content_type.is_empty()
            && normalized_content_type != kind.content_type()
        {
            return Err(AppError::Unprocessable(
                "Media content does not match content_type".to_string(),
            ));
        }
        if !normalized_ext.is_empty() && normalized_ext != kind.extension() {
            return Err(AppError::Unprocessable(
                "Media content does not match file extension".to_string(),
            ));
        }
        return Ok(ValidatedUpload {
            extension: kind.extension().to_string(),
            content_type: kind.content_type().to_string(),
        });
    }

    Ok(ValidatedUpload {
        extension: guess_file_extension(file_name, &normalized_content_type),
        content_type: if normalized_content_type.is_empty() {
            "application/octet-stream".to_string()
        } else {
            normalized_content_type
        },
    })
}

fn validate_direct_upload_declaration(
    file_name: &str,
    content_type: &str,
    size_bytes: u64,
) -> AppResult<()> {
    if file_name.trim().is_empty() || file_name.chars().count() > 255 {
        return Err(AppError::Unprocessable(
            "Direct upload file name must contain 1-255 characters".to_string(),
        ));
    }
    if size_bytes == 0 || size_bytes > MAX_MEDIA_SIZE_BYTES as u64 {
        return Err(AppError::Unprocessable(
            "Direct upload size must be between 1 byte and 200 MB".to_string(),
        ));
    }
    let normalized_type = normalize_content_type(content_type);
    let extension = file_extension(file_name);
    if BLOCKED_CONTENT_TYPES.contains(&normalized_type.as_str())
        || BLOCKED_FILE_EXTENSIONS.contains(&extension.as_str())
        || extension.is_empty()
    {
        return Err(AppError::Unprocessable(
            "Unsupported direct upload file type".to_string(),
        ));
    }
    if normalized_type.is_empty() || normalized_type == "application/octet-stream" {
        return Err(AppError::Unprocessable(
            "A specific content_type is required for direct upload".to_string(),
        ));
    }
    Ok(())
}

fn normalize_content_type(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

fn file_extension(file_name: &str) -> String {
    normalize_extension(
        &Path::new(file_name)
            .extension()
            .map(|value| value.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
    )
}

fn is_image_extension(extension: &str) -> bool {
    matches!(
        extension,
        "jpeg" | "jpg" | "png" | "webp" | "gif" | "svg" | "bmp" | "avif"
    )
}

fn reject_active_content(file_name: &str, content_type: &str, content: &[u8]) -> AppResult<()> {
    let normalized_content_type = normalize_content_type(content_type);
    let extension = file_extension(file_name);
    let has_blocked_extension = file_name
        .split('.')
        .skip(1)
        .map(normalize_extension)
        .any(|part| BLOCKED_FILE_EXTENSIONS.contains(&part.as_str()) || part == "svg");
    if BLOCKED_CONTENT_TYPES.contains(&normalized_content_type.as_str())
        || BLOCKED_FILE_EXTENSIONS.contains(&extension.as_str())
        || has_blocked_extension
        || extension == "svg"
        || normalized_content_type == "image/svg+xml"
        || looks_like_active_text(content)
    {
        return Err(AppError::Unprocessable(
            "Active or executable upload content is not allowed".to_string(),
        ));
    }
    Ok(())
}

fn looks_like_active_text(content: &[u8]) -> bool {
    let prefix = &content[..content.len().min(1024)];
    let normalized = String::from_utf8_lossy(prefix)
        .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
        .to_lowercase();
    normalized.starts_with("<!doctype html")
        || normalized.starts_with("<html")
        || normalized.starts_with("<script")
        || normalized.starts_with("<?php")
        || normalized.starts_with("#!/")
        || normalized.starts_with("<svg")
        || normalized.contains("<svg ")
}

fn detect_image_kind(content: &[u8]) -> Option<ImageKind> {
    if content.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(ImageKind::Jpeg);
    }
    if content.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageKind::Png);
    }
    if content.starts_with(b"GIF87a") || content.starts_with(b"GIF89a") {
        return Some(ImageKind::Gif);
    }
    if content.len() >= 12 && &content[..4] == b"RIFF" && &content[8..12] == b"WEBP" {
        return Some(ImageKind::Webp);
    }
    if content.starts_with(b"BM") {
        return Some(ImageKind::Bmp);
    }
    if content.len() >= 12 && &content[4..8] == b"ftyp" {
        let brand = &content[8..12];
        if brand == b"avif" || brand == b"avis" {
            return Some(ImageKind::Avif);
        }
    }
    None
}

fn detect_media_kind(content: &[u8]) -> Option<MediaKind> {
    if content.len() >= 12 && &content[4..8] == b"ftyp" {
        return Some(MediaKind::Mp4);
    }
    if content.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Some(MediaKind::Webm);
    }
    if content.starts_with(b"ID3")
        || (content.len() >= 2 && content[0] == 0xff && content[1] & 0xe0 == 0xe0)
    {
        return Some(MediaKind::Mp3);
    }
    if content.len() >= 12 && &content[..4] == b"RIFF" && &content[8..12] == b"WAVE" {
        return Some(MediaKind::Wav);
    }
    if content.starts_with(b"OggS") {
        return Some(MediaKind::Ogg);
    }
    if content.starts_with(b"fLaC") {
        return Some(MediaKind::Flac);
    }
    None
}

fn build_local_public_url(public_base_url: &str, key: &str) -> String {
    let base = build_local_public_base_url(public_base_url);
    join_public_url(&base, key)
}

fn build_object_proxy_url(public_base_url: &str, key: &str) -> String {
    let base = build_object_proxy_base_url(public_base_url);
    join_public_url(&base, key)
}

fn build_local_public_base_url(public_base_url: &str) -> String {
    let normalized = normalize_base_url(public_base_url);
    if normalized.is_empty() {
        return DEFAULT_LOCAL_URL_PREFIX.to_string();
    }

    if let Ok(parsed) = Url::parse(&normalized) {
        let path = parsed.path().trim_end_matches('/').to_string();
        if path.ends_with(DEFAULT_LOCAL_URL_PREFIX) {
            return normalized;
        }
    }

    format!("{normalized}{DEFAULT_LOCAL_URL_PREFIX}")
}

fn build_object_proxy_base_url(public_base_url: &str) -> String {
    let normalized = normalize_base_url(public_base_url);
    if normalized.is_empty() {
        return DEFAULT_OBJECT_PROXY_URL_PREFIX.to_string();
    }
    format!("{normalized}{DEFAULT_OBJECT_PROXY_URL_PREFIX}")
}

fn join_public_url(base_url: &str, key: &str) -> String {
    let encoded_key = encode_storage_key(key);
    format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        encoded_key.trim_start_matches('/')
    )
}

fn encode_storage_key(key: &str) -> String {
    key.split('/')
        .map(encode_path_segment)
        .collect::<Vec<_>>()
        .join("/")
}

fn encode_path_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        let ch = byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            encoded.push(ch);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn sanitize_relative_path(value: &str) -> Option<String> {
    let normalized = value.replace('\\', "/").trim().to_string();
    if normalized.is_empty() {
        return None;
    }

    let without_prefix = normalized.trim_start_matches('/').to_string();
    let path = Path::new(&without_prefix);
    let mut safe = PathBuf::new();

    for component in path.components() {
        match component {
            Component::Normal(part) => safe.push(part),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => return None,
        }
    }

    if safe.as_os_str().is_empty() {
        None
    } else {
        Some(safe.to_string_lossy().replace('\\', "/"))
    }
}

fn is_path_within_root(target: &Path, root: &Path) -> bool {
    target.starts_with(root)
}

fn random_name(bytes: usize) -> String {
    let mut raw = vec![0_u8; bytes.max(8)];
    rand::thread_rng().fill_bytes(&mut raw);
    hex::encode(raw)
}

fn build_object_key(path_rule: &str, extension: &str) -> String {
    let now = Utc::now();
    let random = random_name(8);
    let fallback = format!(
        "{:04}{:02}{:02}/{}.{}",
        now.year(),
        now.month(),
        now.day(),
        random,
        extension
    );

    let mut template = path_rule.trim().to_string();
    if template.is_empty() {
        template = DEFAULT_LOCAL_PATH_RULE.to_string();
    }
    if !template.starts_with('/') {
        template.insert(0, '/');
    }

    let timestamp = now.timestamp().to_string();
    let pairs = [
        ("{year}", format!("{:04}", now.year())),
        ("{month}", format!("{:02}", now.month())),
        ("{day}", format!("{:02}", now.day())),
        ("{hour}", format!("{:02}", now.hour())),
        ("{minute}", format!("{:02}", now.minute())),
        ("{second}", format!("{:02}", now.second())),
        ("{timestamp}", timestamp),
        ("{random_name}", random),
        ("{file_type}", extension.to_string()),
    ];

    let mut rendered = template;
    for (key, value) in pairs {
        rendered = rendered.replace(key, &value);
    }

    let object_key = sanitize_relative_path(&rendered).unwrap_or(fallback);
    let file_name = Path::new(&object_key)
        .file_name()
        .map(|v| v.to_string_lossy().to_string())
        .unwrap_or_default();
    if file_name.contains('.') {
        object_key
    } else {
        format!("{object_key}.{extension}")
    }
}

fn guess_file_extension(file_name: &str, content_type: &str) -> String {
    let ext = Path::new(file_name)
        .extension()
        .map(|value| value.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let normalized = normalize_extension(&ext);
    if !normalized.is_empty() {
        return normalized;
    }

    let mapped = match content_type.trim().to_lowercase().as_str() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "image/bmp" => "bmp",
        "image/avif" => "avif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/ogg" => "ogv",
        "video/quicktime" => "mov",
        "video/x-matroska" => "mkv",
        "audio/mpeg" => "mp3",
        "audio/wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        "audio/aac" => "aac",
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        "text/markdown" => "md",
        "text/csv" => "csv",
        "application/json" => "json",
        "application/zip" | "application/x-zip-compressed" => "zip",
        "application/x-rar-compressed" | "application/vnd.rar" => "rar",
        "application/x-7z-compressed" => "7z",
        "application/msword" => "doc",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.ms-excel" => "xls",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.ms-powerpoint" => "ppt",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        _ => "bin",
    };

    mapped.to_string()
}

fn normalize_extension(ext: &str) -> String {
    let normalized = ext.trim().trim_start_matches('.').to_lowercase();
    if normalized.is_empty() {
        return String::new();
    }
    if normalized.len() > 16 || !normalized.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return String::new();
    }
    if normalized == "jpeg" {
        "jpg".to_string()
    } else {
        normalized
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_LOCAL_URL_PREFIX, StorageProvider, build_local_public_base_url, build_object_key,
        build_object_proxy_url, build_region_candidates, infer_region_from_endpoint,
        join_public_url, normalize_endpoint_with_bucket_fallback, normalize_provider,
        read_setting_with_fallback, reencode_image, sanitize_relative_path, validate_image_file,
        validate_media_file,
    };
    use crate::{
        error::AppError,
        settings_repository::{SettingsSnapshot, keys},
    };

    #[test]
    fn provider_normalization_supports_legacy_oss() {
        assert!(matches!(
            normalize_provider(Some("oss")),
            StorageProvider::S3
        ));
        assert!(matches!(
            normalize_provider(Some("aliyun_oss")),
            StorageProvider::AliyunOss
        ));
        assert!(matches!(
            normalize_provider(Some("unknown")),
            StorageProvider::Local
        ));
    }

    #[test]
    fn setting_fallback_prefers_primary_then_legacy() {
        let legacy_only = SettingsSnapshot::from_strings(&[(
            keys::LEGACY_OBJECT_STORAGE_OSS_ENDPOINT,
            "legacy-value",
        )]);
        assert_eq!(
            read_setting_with_fallback(
                &legacy_only,
                keys::OBJECT_STORAGE_S3_ENDPOINT,
                &[keys::LEGACY_OBJECT_STORAGE_OSS_ENDPOINT],
            ),
            Some("legacy-value".to_string())
        );

        let primary_and_legacy = SettingsSnapshot::from_strings(&[
            (keys::OBJECT_STORAGE_S3_ENDPOINT, "primary-value"),
            (keys::LEGACY_OBJECT_STORAGE_OSS_ENDPOINT, "legacy-value"),
        ]);
        assert_eq!(
            read_setting_with_fallback(
                &primary_and_legacy,
                keys::OBJECT_STORAGE_S3_ENDPOINT,
                &[keys::LEGACY_OBJECT_STORAGE_OSS_ENDPOINT],
            ),
            Some("primary-value".to_string())
        );
    }

    #[test]
    fn local_public_base_url_behavior_matches_python() {
        assert_eq!(
            build_local_public_base_url(""),
            DEFAULT_LOCAL_URL_PREFIX.to_string()
        );
        assert_eq!(
            build_local_public_base_url("https://cdn.example.com"),
            "https://cdn.example.com/storage".to_string()
        );
        assert_eq!(
            build_local_public_base_url("https://cdn.example.com/storage"),
            "https://cdn.example.com/storage".to_string()
        );
    }

    #[test]
    fn join_public_url_encodes_object_key_segments() {
        let url = join_public_url("https://cdn.example.com/storage", "2026/04/my image.png");
        assert_eq!(
            url,
            "https://cdn.example.com/storage/2026/04/my%20image.png"
        );
    }

    #[test]
    fn object_proxy_url_keeps_objects_behind_application_access_control() {
        assert_eq!(
            build_object_proxy_url("https://cdn.example.com", "private/my image.png"),
            "https://cdn.example.com/storage/object/private/my%20image.png"
        );
    }

    #[test]
    fn object_key_appends_extension_when_missing() {
        let key = build_object_key("/{year}/{month}/{random_name}", "jpg");
        assert!(key.ends_with(".jpg"));
    }

    #[test]
    fn sanitize_path_blocks_traversal() {
        assert!(sanitize_relative_path("../passwd").is_none());
        assert!(sanitize_relative_path("a/../../b").is_none());
        assert_eq!(
            sanitize_relative_path("/safe/path/file.txt"),
            Some("safe/path/file.txt".to_string())
        );
    }

    #[test]
    fn media_validation_blocks_dangerous_types() {
        let blocked_by_content_type =
            validate_media_file("a.txt", "text/html", b"<html>evil</html>");
        assert!(matches!(
            blocked_by_content_type,
            Err(AppError::Unprocessable(_))
        ));

        let blocked_by_extension = validate_media_file("shell.sh", "text/plain", b"echo test");
        assert!(matches!(
            blocked_by_extension,
            Err(AppError::Unprocessable(_))
        ));

        let allowed = validate_media_file("doc.pdf", "application/pdf", b"pdf-content");
        assert!(allowed.is_ok());
    }

    #[test]
    fn image_validation_uses_content_signature() {
        let png = b"\x89PNG\r\n\x1a\nrest";
        let validated = validate_image_file("photo.png", "image/png", png).unwrap();
        assert_eq!(validated.content_type, "image/png");
        assert_eq!(validated.extension, "png");

        assert!(matches!(
            validate_image_file("photo.png", "image/png", b"<script>alert(1)</script>"),
            Err(AppError::Unprocessable(_))
        ));
        assert!(matches!(
            validate_image_file("photo.jpg", "image/jpeg", png),
            Err(AppError::Unprocessable(_))
        ));
    }

    #[test]
    fn upload_validation_rejects_svg_and_dangerous_double_extensions() {
        assert!(matches!(
            validate_media_file("image.svg", "image/svg+xml", b"<svg></svg>"),
            Err(AppError::Unprocessable(_))
        ));
        assert!(matches!(
            validate_media_file("payload.php.png", "image/png", b"\x89PNG\r\n\x1a\nrest"),
            Err(AppError::Unprocessable(_))
        ));
    }

    #[test]
    fn region_inference_from_common_endpoints() {
        assert_eq!(
            infer_region_from_endpoint("https://oss-cn-hangzhou.aliyuncs.com", "us-east-1"),
            "cn-hangzhou".to_string()
        );
        assert_eq!(
            infer_region_from_endpoint("https://s3.ap-shanghai.myqcloud.com", "us-east-1"),
            "ap-shanghai".to_string()
        );
    }

    #[test]
    fn region_candidates_dedup_and_fallback() {
        let values =
            build_region_candidates("ap-shanghai", "https://s3.ap-shanghai.myqcloud.com", true);
        assert_eq!(
            values,
            vec!["ap-shanghai".to_string(), "us-east-1".to_string()]
        );

        let values = build_region_candidates("", "https://custom-endpoint.local", false);
        assert_eq!(values, vec!["us-east-1".to_string()]);
    }

    #[test]
    fn endpoint_normalization_extracts_bucket_from_path() {
        let (endpoint, bucket) =
            normalize_endpoint_with_bucket_fallback("https://s3.hi168.com/hi168-demo-bucket");
        assert_eq!(endpoint, "https://s3.hi168.com".to_string());
        assert_eq!(bucket, Some("hi168-demo-bucket".to_string()));
    }

    #[test]
    fn endpoint_normalization_keeps_host_when_no_path_bucket() {
        let (endpoint, bucket) = normalize_endpoint_with_bucket_fallback("s3.hi168.com");
        assert_eq!(endpoint, "https://s3.hi168.com".to_string());
        assert_eq!(bucket, None);
    }

    #[test]
    fn audio_and_video_validation_requires_matching_signatures() {
        let mp4 = b"\0\0\0\x18ftypisom\0\0\0\0isom";
        let validated = validate_media_file("clip.mp4", "video/mp4", mp4).unwrap();
        assert_eq!(validated.content_type, "video/mp4");
        assert!(validate_media_file("clip.mp4", "video/mp4", b"not-a-video").is_err());

        let mp3 = b"ID3\x04\0\0\0\0\0\0";
        let validated = validate_media_file("sound.mp3", "audio/mpeg", mp3).unwrap();
        assert_eq!(validated.content_type, "audio/mpeg");
        assert!(validate_media_file("sound.wav", "audio/wav", mp3).is_err());
    }

    #[tokio::test]
    async fn image_reencode_removes_trailing_payload() {
        let source = std::env::temp_dir().join(format!(
            "nehex-image-sanitize-test-{}.png",
            uuid::Uuid::new_v4()
        ));
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([12, 34, 56, 255]));
        image.save(&source).unwrap();
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&source)
            .unwrap();
        file.write_all(b"<script>alert(1)</script>").unwrap();
        drop(file);

        let sanitized = reencode_image(&source, "png").await.unwrap();
        let output = std::fs::read(&sanitized.path).unwrap();
        assert!(
            !output
                .windows(b"<script>".len())
                .any(|window| window == b"<script>")
        );
        assert!(image::load_from_memory_with_format(&output, image::ImageFormat::Png).is_ok());
        let _ = std::fs::remove_file(source);
    }
}
