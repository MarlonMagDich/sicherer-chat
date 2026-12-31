//! The few static pages the server still serves itself (BA-17: the web client is off, D-25–D-28):
//! a German notice at `/`, imprint and privacy policy, one stylesheet. Everything else outside
//! `/api/*` is 404. FE-15: invitation page with one own script, and the two files that let the
//! apps open invite links (`/.well-known/`).
//! The pages are compiled into the binary (`seiten/`), so no web build is needed.
//! Also the security headers on every response.
//! Deliberately no request/access logging (no IP logs, konzept.md).

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};

/// Default: no scripts at all; only the own stylesheet.
pub const CSP: &str = "default-src 'none'; style-src 'self'; img-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";

/// Pages that read the invite code from the fragment: additionally the one own script (FE-15).
pub const CSP_SKRIPT: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const SEITEN_MIT_SKRIPT: [&str; 2] = ["/", "/einladung"];

/// Path of the stylesheet; versioned file name (cache busting), served as immutable.
pub const STIL_PFAD: &str = "/seiten_2.css";

/// Script of the invitation page; versioned like the stylesheet.
pub const SKRIPT_PFAD: &str = "/einladung_3.js";

/// Android App Links: SHA-256 of the Play **app signing** certificate (Play API
/// `generatedApks`, docs/stores.md), not the upload key.
const ASSETLINKS: &str = r#"[{"relation":["delegate_permission/common.handle_all_urls"],"target":{"namespace":"android_app","package_name":"de.marlonmagdich.chat","sha256_cert_fingerprints":["61:DA:0E:07:9D:C8:B5:FD:CF:D9:BF:51:72:D7:E4:6B:7D:8C:B9:0A:FB:60:2A:64:C9:2E:2F:7D:3F:C8:FD:D7"]}}]"#;

/// Universal Links of the iOS app: the invitation page, and the start page only with a code in
/// the fragment (links sent before FE-15).
fn apple_zuordnung(apps: &[String]) -> String {
    serde_json::json!({ "applinks": { "details": [{
        "appIDs": apps,
        "components": [
            { "/": "/einladung" },
            { "/": "/", "#": "kontakt=*" },
            { "/": "/", "#": "einladung=*" },
        ],
    }] } })
    .to_string()
}

fn json(text: String) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], text).into_response()
}

const START: &str = include_str!("../seiten/start.html");
const IMPRESSUM: &str = include_str!("../seiten/impressum.html");
const DATENSCHUTZ: &str = include_str!("../seiten/datenschutz.html");
const NUTZUNGSBEDINGUNGEN: &str = include_str!("../seiten/nutzungsbedingungen.html");
const EINLADUNG: &str = include_str!("../seiten/einladung.html");
const SKRIPT: &str = include_str!("../seiten/einladung_3.js");
const STIL: &str = include_str!("../seiten/seiten_2.css");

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
/// `apple_apps`: app ids `TEAMID.bundle` for the Universal Links; empty = that file is 404.
pub fn router(apple_apps: &[String]) -> Router {
    let mut r = Router::new();
    if !apple_apps.is_empty() {
        let text = apple_zuordnung(apple_apps);
        r = r.route(
            "/.well-known/apple-app-site-association",
            get(move || async move { json(text) }),
        );
    }
    r.route("/", get(|| async { html(START) }))
        .route("/einladung", get(|| async { html(EINLADUNG) }))
        .route(
            "/.well-known/assetlinks.json",
            get(|| async { json(ASSETLINKS.to_owned()) }),
        )
        .route(
            SKRIPT_PFAD,
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    SKRIPT,
                )
            }),
        )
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

/// Middleware: security headers for every response; the versioned stylesheet and script are immutable,
/// pages must be revalidated, API answers are never stored. `no-transform` everywhere: the CDN in
/// front (Cloudflare, D-11) must not rewrite answers (e-mail obfuscation, script injection; BA-11).
pub async fn kopfzeilen(anfrage: Request, weiter: Next) -> Response {
    let pfad = anfrage.uri().path();
    let unveraenderlich = pfad == STIL_PFAD || pfad == SKRIPT_PFAD;
    let mit_skript = SEITEN_MIT_SKRIPT.contains(&pfad);
    let api = pfad == "/api" || pfad.starts_with("/api/");
    let mut antwort = weiter.run(anfrage).await;
    let unveraenderlich = unveraenderlich && antwort.status().is_success();
    let h = antwort.headers_mut();
    for (name, wert) in KOPFZEILEN {
        h.insert(name, HeaderValue::from_static(wert));
    }
    if mit_skript {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP_SKRIPT),
        );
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
    r.layer(middleware::from_fn(uebergabe))
        .layer(middleware::from_fn(kopfzeilen))
}

/// Second host for „In der App öffnen“ on the iPhone (FE-15): Safari opens the app for a Universal
/// Link only from another site. It serves nothing but Apple's association file; without the app
/// the browser ends on the invitation page again and keeps the code in the fragment.
pub const UEBERGABE_HOST: &str = "chat-app.marlonmagdich.de";
const UEBERGABE_ZURUECK: &str = "https://chat.marlonmagdich.de/einladung?app=fehlt";

async fn uebergabe(anfrage: Request, weiter: Next) -> Response {
    let host = anfrage.headers().get(header::HOST);
    if host.is_none_or(|h| h.as_bytes() != UEBERGABE_HOST.as_bytes()) {
        return weiter.run(anfrage).await;
    }
    match anfrage.uri().path() {
        "/.well-known/apple-app-site-association" => weiter.run(anfrage).await,
        "/einladung" => Redirect::temporary(UEBERGABE_ZURUECK).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
