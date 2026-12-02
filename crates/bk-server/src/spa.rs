use std::path::{Component, Path, PathBuf};

use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;
use crate::state::AppState;

fn sanitize_rel_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim_start_matches('/');
    let mut clean = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(clean)
}

fn content_type_for_path(path_hint: &str) -> String {
    let lower = path_hint.to_ascii_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        return "text/html; charset=utf-8".to_owned();
    }
    if lower.ends_with(".js") || lower.ends_with(".mjs") {
        return "application/javascript; charset=utf-8".to_owned();
    }
    if lower.ends_with(".css") {
        return "text/css; charset=utf-8".to_owned();
    }
    if lower.ends_with(".svg") {
        return "image/svg+xml".to_owned();
    }
    if lower.ends_with(".woff2") {
        return "font/woff2".to_owned();
    }
    mime_guess::from_path(path_hint)
        .first_or_octet_stream()
        .to_string()
}

fn build_asset_response(bytes: Vec<u8>, path_hint: &str, is_immutable_asset: bool) -> Response {
    let mime = content_type_for_path(path_hint);
    let mut resp = (StatusCode::OK, bytes).into_response();
    if let Ok(ct) = HeaderValue::from_str(&mime) {
        resp.headers_mut().insert(CONTENT_TYPE, ct);
    }
    let cache = if is_immutable_asset {
        HeaderValue::from_static("public, max-age=31536000, immutable")
    } else {
        HeaderValue::from_static("no-store")
    };
    resp.headers_mut().insert(CACHE_CONTROL, cache);
    resp
}

async fn try_serve_from_dir(dir: &Path, req_path: &str) -> Option<Response> {
    let canonical_root = tokio::fs::canonicalize(dir).await.ok()?;
    let rel = sanitize_rel_path(req_path)?;
    let is_root = rel.as_os_str().is_empty();
    let candidate = if is_root {
        canonical_root.join("index.html")
    } else {
        canonical_root.join(&rel)
    };

    if let Ok(canon_file) = tokio::fs::canonicalize(&candidate).await
        && canon_file.starts_with(&canonical_root)
        && canon_file.is_file()
        && let Ok(bytes) = tokio::fs::read(&canon_file).await
    {
        let path_str = if is_root {
            "index.html".to_owned()
        } else {
            rel.to_string_lossy().into_owned()
        };
        let is_immutable = path_str.starts_with("assets/")
            || path_str.starts_with("assets\\")
            || path_str.starts_with("fonts/")
            || path_str.starts_with("fonts\\");
        return Some(build_asset_response(bytes, &path_str, is_immutable));
    }

    // SPA client-side route fallback (skip missing file extensions like .js/.css/.map)
    let is_asset_like = req_path
        .rsplit('/')
        .next()
        .is_some_and(|seg| seg.contains('.'));
    if !is_asset_like {
        let index = canonical_root.join("index.html");
        if let Ok(bytes) = tokio::fs::read(&index).await {
            return Some(build_asset_response(bytes, "index.html", false));
        }
    }
    None
}

pub async fn spa_fallback_handler(State(state): State<AppState>, uri: Uri) -> Response {
    let path = uri.path();

    // Never return HTML for unknown `/api/*` endpoints; always return JSON 404.
    if path.starts_with("/api/") {
        return ApiError::not_found(format!("Không tìm thấy API endpoint '{path}'"))
            .into_response();
    }

    if let Some(resp) = try_serve_from_dir(&state.config.web_dist_dir, path).await {
        return resp;
    }

    let fallback_html = "<!doctype html><html lang=\"vi\"><head><meta charset=\"utf-8\"><title>Online University Facilities Management</title></head><body><h1>Online University Facilities Management Server</h1><p>Frontend bundle not built yet at <code>BKSPACE_WEB_DIST</code>. Run <code>npm run build</code> in <code>web/</code> or connect Vite dev server to <code>/api/v1/*</code>.</p></body></html>";
    let mut resp = (StatusCode::OK, fallback_html).into_response();
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn root_path_serves_index_html_with_text_html_content_type() {
        let dir = std::env::temp_dir().join(format!("bkspace_spa_test_{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.expect("mkdir");
        tokio::fs::write(dir.join("index.html"), b"<!doctype html><html></html>")
            .await
            .expect("write index");
        tokio::fs::write(dir.join("maplibre-worker.js"), b"console.log(1);")
            .await
            .expect("write js");

        let root_resp = try_serve_from_dir(&dir, "/").await.expect("root served");
        assert_eq!(root_resp.status(), StatusCode::OK);
        assert_eq!(
            root_resp
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8")
        );

        let js_resp = try_serve_from_dir(&dir, "/maplibre-worker.js")
            .await
            .expect("js served");
        assert_eq!(
            js_resp
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/javascript; charset=utf-8")
        );

        let spa_route = try_serve_from_dir(&dir, "/campus/map")
            .await
            .expect("spa route fallback");
        assert_eq!(
            spa_route
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8")
        );

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
