//! Static delivery of the web build (`web/dist`) and security headers on every response.
//! Deliberately no request/access logging (no IP logs, konzept.md).

use std::path::Path;

use axum::{
    Router,
    extract::Request,
    http::{HeaderName, HeaderValue, header},
    middleware::{self, Next},
    response::Response,
};
use tower_http::services::{ServeDir, ServeFile};

pub const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
connect-src 'self'; img-src 'self' blob:; object-src 'none'; base-uri 'none'; \
frame-ancestors 'none'";

/// Cache-Control for content-hashed assets, API answers and everything else.
pub const CACHE_UNVERAENDERLICH: &str = "public, max-age=31536000, immutable, no-transform";
pub const CACHE_API: &str = "no-store, no-transform";
pub const CACHE_SONST: &str = "no-cache, no-transform";

const KOPFZEILEN: [(HeaderName, &str); 6] = [
    (header::CONTENT_SECURITY_POLICY, CSP),
    (
        header::STRICT_TRANSPORT_SECURITY,
        "max-age=63072000; includeSubDomains",
    ),
    (header::REFERRER_POLICY, "no-referrer"),
    (
        HeaderName::from_static("permissions-policy"),
        "camera=(self), microphone=(), geolocation=(), payment=(), usb=(), interest-cohort=()",
    ),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    ),
];

/// Router for the web build: files from `dist`, unknown paths fall back to `index.html`.
pub fn router(dist: &Path) -> Router {
    let dateien = ServeDir::new(dist).fallback(ServeFile::new(dist.join("index.html")));
    Router::new().fallback_service(dateien)
}

/// Middleware: security headers for every response; content-hashed assets are immutable,
/// everything else (index.html, manifest, service worker) must be revalidated, API answers are
/// never stored. `no-transform` everywhere: the CDN in front (Cloudflare, D-11) must not rewrite
/// the signed files (Rocket Loader, e-mail obfuscation, script injection; BA-11).
pub async fn kopfzeilen(anfrage: Request, weiter: Next) -> Response {
    let pfad = anfrage.uri().path();
    let unveraenderlich = pfad.starts_with("/assets/");
    let api = pfad == "/api" || pfad.starts_with("/api/");
    let mut antwort = weiter.run(anfrage).await;
    let unveraenderlich = unveraenderlich && antwort.status().is_success();
    let h = antwort.headers_mut();
    for (name, wert) in KOPFZEILEN {
        h.insert(name, HeaderValue::from_static(wert));
    }
    let cache = if unveraenderlich {
        CACHE_UNVERAENDERLICH
    } else if api {
        CACHE_API
    } else {
        CACHE_SONST
    };
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    antwort
}

/// Applies [`kopfzeilen`] to a router.
pub fn mit_kopfzeilen(r: Router) -> Router {
    r.layer(middleware::from_fn(kopfzeilen))
}
