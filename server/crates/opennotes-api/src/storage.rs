//! Object storage abstraction supporting local filesystem (`STORAGE_DRIVER=fs`)
//! and S3-compatible buckets (`STORAGE_DRIVER=s3`) via `rusty-s3` + `reqwest`.

use axum::{body::Body, http::StatusCode};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use reqwest::header;
use rusty_s3::{
    Bucket, Credentials, S3Action, UrlStyle,
    actions::{
        AbortMultipartUpload, CompleteMultipartUpload, CreateMultipartUpload, UploadPart,
    },
};
use std::{
    fmt,
    io::SeekFrom,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;
use url::Url;

const PRESIGN_TTL: Duration = Duration::from_secs(60 * 60);
const PART_SIZE: usize = 8 * 1024 * 1024;

#[derive(Debug)]
pub enum StoreError {
    NotFound,
    Other(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "object not found"),
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for StoreError {}

pub struct ObjectBytes {
    pub bytes: Vec<u8>,
    pub last_modified: DateTime<Utc>,
}

enum Backend {
    Fs {
        dir: PathBuf,
    },
    S3 {
        bucket: Box<Bucket>,
        creds: Credentials,
        http: reqwest::Client,
    },
}

pub struct Store {
    backend: Backend,
}

impl Store {
    /// Build a `Store` from environment variables.
    ///
    /// `STORAGE_DRIVER=s3` uses `AWS_BUCKET` / `S3_BUCKET` / `STORAGE_BUCKET`,
    /// `AWS_ACCESS_KEY_ID` / `S3_ACCESS_KEY_ID` / `STORAGE_KEY_ID`,
    /// `AWS_SECRET_ACCESS_KEY` / `S3_SECRET_ACCESS_KEY` / `STORAGE_SECRET`,
    /// `AWS_REGION` / `S3_REGION` / `STORAGE_REGION`, and
    /// `AWS_ENDPOINT` / `AWS_ENDPOINT_URL` / `S3_ENDPOINT` / `STORAGE_ENDPOINT`.
    /// Otherwise files live on disk under `FILES_DIR` (default `data/files`).
    pub fn from_env(env: fn(&str) -> Option<String>, http: reqwest::Client) -> Self {
        match env("STORAGE_DRIVER").as_deref() {
            Some("s3") => Self::s3_from_env(env, http),
            None | Some("fs") => {
                let dir = env("FILES_DIR").unwrap_or_else(|| "data/files".into());
                std::fs::create_dir_all(&dir).expect("cannot create FILES_DIR");
                tracing::info!(dir = %dir, "configured filesystem object storage");
                Self {
                    backend: Backend::Fs {
                        dir: PathBuf::from(dir),
                    },
                }
            }
            Some(other) => panic!("unknown STORAGE_DRIVER {other:?}: use fs or s3"),
        }
    }

    /// Construct a filesystem-backed store directly (useful in tests).
    #[cfg(test)]
    pub fn fs(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).expect("cannot create fs store dir");
        Self {
            backend: Backend::Fs { dir },
        }
    }

    fn s3_from_env(env: fn(&str) -> Option<String>, http: reqwest::Client) -> Self {
        let bucket_name = first_env(env, &["AWS_BUCKET", "S3_BUCKET", "STORAGE_BUCKET"])
            .expect("STORAGE_DRIVER=s3 requires AWS_BUCKET (or S3_BUCKET / STORAGE_BUCKET)");
        let key_id = first_env(
            env,
            &["AWS_ACCESS_KEY_ID", "S3_ACCESS_KEY_ID", "STORAGE_KEY_ID"],
        )
        .expect("STORAGE_DRIVER=s3 requires AWS_ACCESS_KEY_ID");
        let secret = first_env(
            env,
            &[
                "AWS_SECRET_ACCESS_KEY",
                "S3_SECRET_ACCESS_KEY",
                "STORAGE_SECRET",
            ],
        )
        .expect("STORAGE_DRIVER=s3 requires AWS_SECRET_ACCESS_KEY");

        let endpoint_raw = first_env(
            env,
            &[
                "AWS_ENDPOINT",
                "AWS_ENDPOINT_URL",
                "AWS_ENDPOINT_URL_S3",
                "S3_ENDPOINT",
                "STORAGE_ENDPOINT",
            ],
        );

        let region = first_env(
            env,
            &["AWS_REGION", "AWS_DEFAULT_REGION", "S3_REGION", "STORAGE_REGION"],
        )
        .unwrap_or_else(|| {
            if endpoint_raw.is_some() {
                "auto".to_string()
            } else {
                panic!("STORAGE_DRIVER=s3 requires AWS_REGION when no custom endpoint is set");
            }
        });

        let endpoint = resolve_endpoint(endpoint_raw.as_deref(), &region)
            .expect("invalid S3 endpoint configuration");

        let url_style = if env("AWS_VIRTUAL_HOSTED_STYLE_REQUEST")
            .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
            || env("S3_URL_STYLE").is_some_and(|v| v.eq_ignore_ascii_case("virtual"))
        {
            UrlStyle::VirtualHost
        } else {
            UrlStyle::Path
        };

        let bucket = Bucket::new(endpoint.clone(), url_style, bucket_name.clone(), region.clone())
            .expect("invalid S3 bucket configuration");
        let creds = Credentials::new(key_id, secret);

        tracing::info!(
            bucket = %bucket_name,
            region = %region,
            endpoint = %endpoint,
            url_style = ?url_style,
            "configured S3 object storage"
        );

        Self {
            backend: Backend::S3 {
                bucket: Box::new(bucket),
                creds,
                http,
            },
        }
    }

    fn fs_path(dir: &Path, key: &str) -> PathBuf {
        let mut path = dir.to_path_buf();
        for seg in key.split('/').filter(|s| !s.is_empty() && *s != "." && *s != "..") {
            path.push(seg);
        }
        path
    }

    pub async fn put(&self, key: &str, data: Bytes) -> Result<(), StoreError> {
        match &self.backend {
            Backend::Fs { dir } => {
                let path = Self::fs_path(dir, key);
                if let Some(parent) = path.parent() {
                    tokio::fs::create_dir_all(parent)
                        .await
                        .map_err(|e| StoreError::Other(e.to_string()))?;
                }
                tokio::fs::write(&path, &data)
                    .await
                    .map_err(|e| StoreError::Other(e.to_string()))?;
                Ok(())
            }
            Backend::S3 {
                bucket,
                creds,
                http,
            } => {
                let url = bucket.put_object(Some(creds), key).sign(PRESIGN_TTL);
                let resp = http
                    .put(url)
                    .header(header::CONTENT_LENGTH, data.len())
                    .body(data)
                    .send()
                    .await
                    .map_err(|e| StoreError::Other(format!("S3 PUT request failed: {e}")))?;
                if !resp.status().is_success() {
                    return Err(s3_status_err("PUT", key, resp).await);
                }
                Ok(())
            }
        }
    }

    pub async fn get_bytes(&self, key: &str) -> Result<ObjectBytes, StoreError> {
        match &self.backend {
            Backend::Fs { dir } => {
                let path = Self::fs_path(dir, key);
                let meta = tokio::fs::metadata(&path).await.map_err(map_fs_err)?;
                let modified = meta
                    .modified()
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(|_| Utc::now());
                let bytes = tokio::fs::read(&path).await.map_err(map_fs_err)?;
                Ok(ObjectBytes {
                    bytes,
                    last_modified: modified,
                })
            }
            Backend::S3 {
                bucket,
                creds,
                http,
            } => {
                let url = bucket.get_object(Some(creds), key).sign(PRESIGN_TTL);
                let resp = http
                    .get(url)
                    .send()
                    .await
                    .map_err(|e| StoreError::Other(format!("S3 GET request failed: {e}")))?;
                if resp.status() == StatusCode::NOT_FOUND {
                    return Err(StoreError::NotFound);
                }
                if !resp.status().is_success() {
                    return Err(s3_status_err("GET", key, resp).await);
                }
                let last_modified = resp
                    .headers()
                    .get(header::LAST_MODIFIED)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| httpdate::parse_http_date(s).ok())
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(Utc::now);
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| StoreError::Other(format!("S3 GET body failed: {e}")))?;
                Ok(ObjectBytes {
                    bytes: bytes.to_vec(),
                    last_modified,
                })
            }
        }
    }

    pub async fn get_stream(
        &self,
        key: &str,
        range: Option<(u64, u64)>,
    ) -> Result<Body, StoreError> {
        match &self.backend {
            Backend::Fs { dir } => {
                let path = Self::fs_path(dir, key);
                let mut file = tokio::fs::File::open(&path).await.map_err(map_fs_err)?;
                if let Some((start, end)) = range {
                    file.seek(SeekFrom::Start(start))
                        .await
                        .map_err(|e| StoreError::Other(e.to_string()))?;
                    let len = end.saturating_sub(start).saturating_add(1);
                    Ok(Body::from_stream(ReaderStream::new(file.take(len))))
                } else {
                    Ok(Body::from_stream(ReaderStream::new(file)))
                }
            }
            Backend::S3 {
                bucket,
                creds,
                http,
            } => {
                let url = bucket.get_object(Some(creds), key).sign(PRESIGN_TTL);
                let mut req = http.get(url);
                if let Some((start, end)) = range {
                    req = req.header(header::RANGE, format!("bytes={start}-{end}"));
                }
                let resp = req
                    .send()
                    .await
                    .map_err(|e| StoreError::Other(format!("S3 GET stream failed: {e}")))?;
                if resp.status() == StatusCode::NOT_FOUND {
                    return Err(StoreError::NotFound);
                }
                if !resp.status().is_success() {
                    return Err(s3_status_err("GET", key, resp).await);
                }
                Ok(Body::from_stream(resp.bytes_stream()))
            }
        }
    }

    pub async fn delete(&self, key: &str) -> Result<(), StoreError> {
        match &self.backend {
            Backend::Fs { dir } => {
                let path = Self::fs_path(dir, key);
                match tokio::fs::remove_file(&path).await {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(StoreError::Other(e.to_string())),
                }
            }
            Backend::S3 {
                bucket,
                creds,
                http,
            } => {
                let url = bucket.delete_object(Some(creds), key).sign(PRESIGN_TTL);
                let resp = http
                    .delete(url)
                    .send()
                    .await
                    .map_err(|e| StoreError::Other(format!("S3 DELETE request failed: {e}")))?;
                if resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND {
                    Ok(())
                } else {
                    Err(s3_status_err("DELETE", key, resp).await)
                }
            }
        }
    }

    pub async fn begin_upload(&self, key: &str) -> Result<UploadSink<'_>, StoreError> {
        match &self.backend {
            Backend::Fs { dir } => {
                let path = Self::fs_path(dir, key);
                if let Some(parent) = path.parent() {
                    tokio::fs::create_dir_all(parent)
                        .await
                        .map_err(|e| StoreError::Other(e.to_string()))?;
                }
                let file = tokio::fs::File::create(&path)
                    .await
                    .map_err(|e| StoreError::Other(e.to_string()))?;
                Ok(UploadSink::Fs { path, file })
            }
            Backend::S3 {
                bucket,
                creds,
                http,
            } => Ok(UploadSink::S3 {
                store: self,
                bucket,
                creds,
                http,
                key: key.to_string(),
                buf: Vec::new(),
                upload_id: None,
                etags: Vec::new(),
            }),
        }
    }
}

/// Streaming upload sink: writes directly to disk for `fs`, and uses a single
/// `PutObject` for objects <= 8 MB or S3 multipart upload for larger objects.
pub enum UploadSink<'a> {
    Fs {
        path: PathBuf,
        file: tokio::fs::File,
    },
    S3 {
        store: &'a Store,
        bucket: &'a Bucket,
        creds: &'a Credentials,
        http: &'a reqwest::Client,
        key: String,
        buf: Vec<u8>,
        upload_id: Option<String>,
        etags: Vec<String>,
    },
}

impl<'a> UploadSink<'a> {
    pub async fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), StoreError> {
        match self {
            Self::Fs { file, .. } => file
                .write_all(chunk)
                .await
                .map_err(|e| StoreError::Other(e.to_string())),
            Self::S3 {
                bucket,
                creds,
                http,
                key,
                buf,
                upload_id,
                etags,
                ..
            } => {
                buf.extend_from_slice(chunk);
                while buf.len() >= PART_SIZE {
                    if upload_id.is_none() {
                        let action = CreateMultipartUpload::new(bucket, Some(creds), key);
                        let resp = http
                            .post(action.sign(PRESIGN_TTL))
                            .send()
                            .await
                            .map_err(|e| {
                                StoreError::Other(format!("S3 CreateMultipartUpload failed: {e}"))
                            })?;
                        if !resp.status().is_success() {
                            return Err(s3_status_err("CreateMultipartUpload", key, resp).await);
                        }
                        let body = resp.bytes().await.map_err(|e| {
                            StoreError::Other(format!("S3 CreateMultipartUpload body failed: {e}"))
                        })?;
                        let parsed = CreateMultipartUpload::parse_response(&body).map_err(|e| {
                            StoreError::Other(format!("S3 CreateMultipartUpload XML error: {e}"))
                        })?;
                        *upload_id = Some(parsed.upload_id().to_string());
                    }
                    let part: Vec<u8> = buf.drain(..PART_SIZE).collect();
                    let part_num = u16::try_from(etags.len() + 1)
                        .map_err(|_| StoreError::Other("too many S3 multipart parts".into()))?;
                    let uid = upload_id.as_deref().unwrap();
                    let etag =
                        upload_part(bucket, creds, http, key, part_num, uid, Bytes::from(part))
                            .await?;
                    etags.push(etag);
                }
                Ok(())
            }
        }
    }

    pub async fn finish(self) -> Result<(), StoreError> {
        match self {
            Self::Fs { mut file, .. } => {
                file.flush()
                    .await
                    .map_err(|e| StoreError::Other(e.to_string()))?;
                Ok(())
            }
            Self::S3 {
                store,
                bucket,
                creds,
                http,
                key,
                buf,
                upload_id,
                mut etags,
            } => match upload_id {
                None => store.put(&key, Bytes::from(buf)).await,
                Some(uid) => {
                    if !buf.is_empty() {
                        let part_num = u16::try_from(etags.len() + 1)
                            .map_err(|_| StoreError::Other("too many S3 multipart parts".into()))?;
                        let etag =
                            upload_part(bucket, creds, http, &key, part_num, &uid, Bytes::from(buf))
                                .await?;
                        etags.push(etag);
                    }
                    let action = CompleteMultipartUpload::new(
                        bucket,
                        Some(creds),
                        &key,
                        &uid,
                        etags.iter().map(String::as_str),
                    );
                    let url = action.sign(PRESIGN_TTL);
                    let xml = action.body();
                    let resp = http
                        .post(url)
                        .header(header::CONTENT_TYPE, "application/xml")
                        .body(xml)
                        .send()
                        .await
                        .map_err(|e| {
                            StoreError::Other(format!("S3 CompleteMultipartUpload failed: {e}"))
                        })?;
                    if !resp.status().is_success() {
                        return Err(s3_status_err("CompleteMultipartUpload", &key, resp).await);
                    }
                    Ok(())
                }
            },
        }
    }

    pub async fn abort(self) {
        match self {
            Self::Fs { path, file } => {
                drop(file);
                let _ = tokio::fs::remove_file(path).await;
            }
            Self::S3 {
                bucket,
                creds,
                http,
                key,
                upload_id: Some(uid),
                ..
            } => {
                let action = AbortMultipartUpload::new(bucket, Some(creds), &key, &uid);
                let _ = http.delete(action.sign(PRESIGN_TTL)).send().await;
            }
            Self::S3 { .. } => {}
        }
    }
}

async fn upload_part(
    bucket: &Bucket,
    creds: &Credentials,
    http: &reqwest::Client,
    key: &str,
    part_num: u16,
    upload_id: &str,
    data: Bytes,
) -> Result<String, StoreError> {
    let action = UploadPart::new(bucket, Some(creds), key, part_num, upload_id);
    let resp = http
        .put(action.sign(PRESIGN_TTL))
        .header(header::CONTENT_LENGTH, data.len())
        .body(data)
        .send()
        .await
        .map_err(|e| StoreError::Other(format!("S3 UploadPart {part_num} failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(s3_status_err("UploadPart", key, resp).await);
    }
    let etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| StoreError::Other(format!("S3 UploadPart {part_num} missing ETag")))?;
    Ok(etag.to_string())
}

async fn s3_status_err(op: &str, key: &str, resp: reqwest::Response) -> StoreError {
    let status = resp.status();
    let final_host = resp.url().host_str().unwrap_or("").to_string();
    let final_path = resp.url().path().to_string();
    let body = resp.text().await.unwrap_or_default();
    let snippet: String = body.chars().take(500).collect();
    StoreError::Other(format!(
        "S3 {op} {key} (host={final_host}, path={final_path}) returned {status}: {snippet}"
    ))
}

fn map_fs_err(e: std::io::Error) -> StoreError {
    if e.kind() == std::io::ErrorKind::NotFound {
        StoreError::NotFound
    } else {
        StoreError::Other(e.to_string())
    }
}

fn first_env(env: fn(&str) -> Option<String>, names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| env(name))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn resolve_endpoint(raw: Option<&str>, region: &str) -> Result<Url, String> {
    match raw {
        Some(ep) => {
            let trimmed = ep.trim().trim_end_matches('/');
            let with_scheme = if trimmed.contains("://") {
                trimmed.to_string()
            } else {
                format!("https://{trimmed}")
            };
            Url::parse(&with_scheme).map_err(|e| format!("invalid endpoint {ep:?}: {e}"))
        }
        None => {
            if region == "auto" {
                return Err(
                    "STORAGE_DRIVER=s3 with AWS_REGION=auto requires AWS_ENDPOINT or AWS_ENDPOINT_URL"
                        .into(),
                );
            }
            let url = format!("https://s3.{region}.amazonaws.com");
            Url::parse(&url).map_err(|e| format!("invalid region {region:?}: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_endpoints() {
        assert_eq!(
            resolve_endpoint(Some("https://r2.example.com/"), "auto")
                .unwrap()
                .as_str(),
            "https://r2.example.com/"
        );
        assert_eq!(
            resolve_endpoint(Some("s3.custom.local:9000"), "us-east-1")
                .unwrap()
                .as_str(),
            "https://s3.custom.local:9000/"
        );
        assert_eq!(
            resolve_endpoint(Some("http://minio:9000"), "us-east-1")
                .unwrap()
                .as_str(),
            "http://minio:9000/"
        );
        assert_eq!(
            resolve_endpoint(None, "eu-central-1").unwrap().as_str(),
            "https://s3.eu-central-1.amazonaws.com/"
        );
        assert!(resolve_endpoint(None, "auto").is_err());
    }

    #[test]
    fn s3_bucket_url_styles() {
        let ep = resolve_endpoint(Some("https://acct.r2.cloudflarestorage.com"), "auto").unwrap();
        let path_bucket = Bucket::new(ep.clone(), UrlStyle::Path, "my-bucket", "auto").unwrap();
        let creds = Credentials::new("key", "secret");
        let url = path_bucket.get_object(Some(&creds), "abc").sign(PRESIGN_TTL);
        assert_eq!(url.host_str(), Some("acct.r2.cloudflarestorage.com"));
        assert_eq!(url.path(), "/my-bucket/abc");

        let vhost_bucket = Bucket::new(ep, UrlStyle::VirtualHost, "my-bucket", "auto").unwrap();
        let vurl = vhost_bucket.get_object(Some(&creds), "abc").sign(PRESIGN_TTL);
        assert_eq!(vurl.host_str(), Some("my-bucket.acct.r2.cloudflarestorage.com"));
        assert_eq!(vurl.path(), "/abc");
    }

    #[tokio::test]
    async fn fs_store_roundtrip_range_and_abort() {
        let dir = std::env::temp_dir().join(format!("opennotes-store-test-{}", uuid::Uuid::new_v4()));
        let store = Store::fs(&dir);

        // put + get_bytes (including nested key)
        store.put("thumbnails/doc.svg", Bytes::from_static(b"<svg>hi</svg>")).await.unwrap();
        let got = store.get_bytes("thumbnails/doc.svg").await.unwrap();
        assert_eq!(got.bytes, b"<svg>hi</svg>");

        // get_stream full & range
        let body = store.get_stream("thumbnails/doc.svg", Some((5, 6))).await.unwrap();
        let collected = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        assert_eq!(&collected[..], b"hi");

        // begin_upload + finish
        let mut sink = store.begin_upload("file-1").await.unwrap();
        sink.write_chunk(b"hello ").await.unwrap();
        sink.write_chunk(b"world").await.unwrap();
        sink.finish().await.unwrap();
        assert_eq!(store.get_bytes("file-1").await.unwrap().bytes, b"hello world");

        // begin_upload + abort removes partial file
        let mut sink2 = store.begin_upload("file-2").await.unwrap();
        sink2.write_chunk(b"partial").await.unwrap();
        sink2.abort().await;
        assert!(matches!(store.get_bytes("file-2").await, Err(StoreError::NotFound)));

        // delete
        store.delete("file-1").await.unwrap();
        assert!(matches!(store.get_bytes("file-1").await, Err(StoreError::NotFound)));
        store.delete("file-1").await.unwrap(); // idempotent

        let _ = std::fs::remove_dir_all(&dir);
    }
}
