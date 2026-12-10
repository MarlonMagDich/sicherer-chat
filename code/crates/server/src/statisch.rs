//! The few static pages the server still serves itself (BA-17: the web client is off, D-25–D-28):
//! a German notice at `/`, imprint and privacy policy, one stylesheet. Everything else outside
//! `/api/*` is 404. The pages are compiled into the binary (`seiten/`), so no web build is needed.
//! Also the security headers on every response.
//! Deliberately no request/access logging (no IP logs, konzept.md).

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, HeaderName, HeaderValue, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};

/// No scripts at all; only the own stylesheet.
pub const CSP: &str = "default-src 'none'; style-src 'self'; img-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";

/// Path of the stylesheet; versioned file name (cache busting), served as immutable.
pub const STIL_PFAD: &str = "/seiten_1.css";

const START: &str = include_str!("../seiten/start.html");
const IMPRESSUM: &str = include_str!("../seiten/impressum.html");
const DATENSCHUTZ: &str = include_str!("../seiten/datenschutz.html");
const NUTZUNGSBEDINGUNGEN: &str = include_str!("../seiten/nutzungsbedingungen.html");
const STIL: &str = include_str!("../seiten/seiten_1.css");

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
        "camera=(), microphone=(), geolocation=(), payment=(), usb=(), interest-cohort=()",
    ),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    ),
];

/// WebSocket origin check (cross-site WebSocket hijacking; BA-17 T04): the clients are native
/// apps (BA-18–BA-25) that send no `Origin`. Any `Origin` header means a browser page – the own
/// site has no client any more and Capacitor shells are gone – and is refused. The API itself
/// sends no CORS headers, so browsers cannot read its answers cross-origin either.
pub fn herkunft_erlaubt(h: &HeaderMap) -> bool {
    !h.contains_key(header::ORIGIN)
}

fn html(seite: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], seite).into_response()
}

/// Router for the static pages; the old `.html` addresses (links from BA-14/BA-16) redirect.
/// No fallback: unknown paths (old `/assets/`, `/sw.js`, manifest, SPA routes) are 404.
pub fn router() -> Router {
    Router::new()
        .route("/", get(|| async { html(START) }))
        .route("/impressum", get(|| async { html(IMPRESSUM) }))
        .route("/datenschutz", get(|| async { html(DATENSCHUTZ) }))
        .route(
            "/nutzungsbedingungen",
            get(|| async { html(NUTZUNGSBEDINGUNGEN) }),
        )
        .route(
            "/impressum.html",
            get(|| async { Redirect::permanent("/impressum") }),
        )
        .route(
            "/datenschutz.html",
            get(|| async { Redirect::permanent("/datenschutz") }),
        )
        .route(
            STIL_PFAD,
            get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STIL) }),
        )
}

/// Middleware: security headers for every response; the versioned stylesheet is immutable,
/// pages must be revalidated, API answers are never stored. `no-transform` everywhere: the CDN in
/// front (Cloudflare, D-11) must not rewrite answers (e-mail obfuscation, script injection; BA-11).
pub async fn kopfzeilen(anfrage: Request, weiter: Next) -> Response {
    let pfad = anfrage.uri().path();
    let unveraenderlich = pfad == STIL_PFAD;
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
