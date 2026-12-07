//! Static delivery of the web build (`web/dist`) and security headers on every response.
//! Deliberately no request/access logging (no IP logs, konzept.md).

use std::path::Path;

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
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

/// Origins of the native app shells (BA-14 Android, BA-15 iOS). Only these may call the API
/// cross-origin (CORS without credentials; sessions travel as bearer tokens) and open the relay
/// WebSocket besides the site itself.
pub const APP_HERKUENFTE: [&str; 2] = ["https://localhost", "capacitor://localhost"];

/// The request's `Origin` if it is an app shell.
fn app_herkunft(h: &HeaderMap) -> Option<HeaderValue> {
    let o = h.get(header::ORIGIN)?;
    APP_HERKUENFTE
        .iter()
        .any(|a| o.as_bytes() == a.as_bytes())
        .then(|| o.clone())
}

/// WebSocket origin check (cross-site WebSocket hijacking): allowed without `Origin`
/// (non-browser clients), from the site itself (`Origin` host equals `Host`) or an app shell.
pub fn herkunft_erlaubt(h: &HeaderMap) -> bool {
    let Some(o) = h.get(header::ORIGIN) else {
        return true;
    };
    if app_herkunft(h).is_some() {
        return true;
    }
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok());
    match (o.to_str().ok().and_then(|o| o.split_once("://")), host) {
        (Some((schema, rest)), Some(host)) => {
            matches!(schema, "https" | "http") && rest.eq_ignore_ascii_case(host)
        }
        _ => false,
    }
}

fn cors(h: &mut HeaderMap, herkunft: HeaderValue) {
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, herkunft);
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, PUT, DELETE"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization, content-type"),
    );
    h.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("600"),
    );
}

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
    let app = if api {
        app_herkunft(anfrage.headers())
    } else {
        None
    };
    let mut antwort = if app.is_some() && anfrage.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response() // CORS preflight of an app shell
    } else {
        weiter.run(anfrage).await
    };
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
    if api {
        h.insert(header::VARY, HeaderValue::from_static("origin"));
    }
    if let Some(o) = app {
        cors(h, o);
    }
    antwort
}

/// Applies [`kopfzeilen`] to a router.
pub fn mit_kopfzeilen(r: Router) -> Router {
    r.layer(middleware::from_fn(kopfzeilen))
}
