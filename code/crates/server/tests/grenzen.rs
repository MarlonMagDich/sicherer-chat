//! Resource limits (BA-13 T08, findings PB-02 … PB-12 of the security review).

use std::net::IpAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use rusqlite::params;
use serde_json::{Value, json};
use server::begrenzung::{Begrenzer, ClientIp};
use server::relais::befehl;
use server::sitzung::{MAX_SITZUNGEN, Sitzung, sitzung_anlegen};
use server::{Konfig, TestUhr, Zustand, b64, zufall};
use tower::ServiceExt;

const START: u64 = 1_798_804_800;

fn ip(text: &str) -> ClientIp {
    ClientIp::Ip(Some(text.parse::<IpAddr>().unwrap()))
}

/// Server with accounts `alice` (1), `bob` (2), `carol` (3), one device each (same id).
struct Umgebung {
    z: Zustand,
    app: axum::Router,
    uhr: Arc<TestUhr>,
    _verzeichnis: tempfile::TempDir,
}

fn umgebung() -> Umgebung {
    umgebung_mit(|_| {})
}

fn umgebung_mit(anpassen: impl FnOnce(&mut Konfig)) -> Umgebung {
    let verzeichnis = tempfile::tempdir().unwrap();
    let mut konfig = Konfig {
        daten: verzeichnis.path().join("daten"),
        ..Konfig::default()
    };
    anpassen(&mut konfig);
    let uhr = Arc::new(TestUhr::neu(START));
    let z = Zustand::oeffnen(konfig.clone(), uhr.clone()).unwrap();
    {
        let db = z.db();
        for (id, name) in [(1i64, "alice"), (2, "bob"), (3, "carol")] {
            db.execute(
                "INSERT INTO konten (id, name, tag) VALUES (?1, ?2, 0)",
                params![id, name],
            )
            .unwrap();
            db.execute(
                "INSERT INTO geraete (id, konto, ed25519, mldsa, credential, tag)
                 VALUES (?1, ?1, ?2, x'00', x'00', 0)",
                params![id, vec![id as u8; 32]],
            )
            .unwrap();
            db.execute(
                "INSERT INTO geraete_postfaecher (token_hash, geraet) VALUES (?1, ?2)",
                params![vec![0x40 + id as u8; 32], id],
            )
            .unwrap();
            db.execute(
                "INSERT INTO anfrage_postfaecher (konto) VALUES (?1)",
                params![id],
            )
            .unwrap();
        }
    }
    let app = server::app(z.clone());
    Umgebung {
        z,
        app,
        uhr,
        _verzeichnis: verzeichnis,
    }
}

impl Umgebung {
    /// A new session (base64url token) for device `geraet`.
    fn sitzung(&self, geraet: i64) -> String {
        let token = zufall::<32>();
        sitzung_anlegen(&self.z.db(), &token, geraet, self.z.heute()).unwrap();
        b64(&token)
    }

    fn rufen(&self, sitzung: &str, b: Value) -> Value {
        befehl(&self.z, Some(sitzung), &b.to_string())
    }

    async fn http(
        &self,
        methode: &str,
        pfad: &str,
        sitzung: &str,
        body: Body,
    ) -> (StatusCode, Value) {
        let a = Request::builder()
            .method(methode)
            .uri(pfad)
            .header("authorization", format!("Bearer {sitzung}"))
            .header("content-type", "application/json")
            .body(body)
            .unwrap();
        let r = self.app.clone().oneshot(a).await.unwrap();
        let s = r.status();
        let b = r.into_body().collect().await.unwrap().to_bytes();
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    fn anzahl(&self, sql: &str) -> i64 {
        self.z.db().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

/// PB-02: limits count per device/account, not per session; sessions per device are capped;
/// one name's key packages cannot be drained by many callers.
#[tokio::test]
async fn grenzen_pro_geraet_nicht_pro_sitzung() {
    let u = umgebung();
    // Sessions: only the newest MAX_SITZUNGEN of a device stay valid.
    let sitzungen: Vec<String> = (0..MAX_SITZUNGEN + 3).map(|_| u.sitzung(1)).collect();
    assert_eq!(
        u.anzahl("SELECT COUNT(*) FROM sitzungen WHERE geraet = 1"),
        MAX_SITZUNGEN
    );
    assert!(Sitzung::pruefen(&u.z, &sitzungen[0]).is_err());
    assert!(Sitzung::pruefen(&u.z, sitzungen.last().unwrap()).is_ok());

    // Key-package lookups: 60 per account; a fresh session does not reset the budget.
    let a = u.sitzung(1);
    for i in 0..60 {
        let (s, _) = u
            .http(
                "GET",
                &format!("/api/schluesselpakete/nix{i}"),
                &a,
                Body::empty(),
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    let frisch = u.sitzung(1);
    let (s, v) = u
        .http(
            "GET",
            "/api/schluesselpakete/nixmehr",
            &frisch,
            Body::empty(),
        )
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::TOO_MANY_REQUESTS, Some("zu_viele_anfragen"))
    );

    // Contact-request deposits by name: 100 per sending account.
    let b = u.sitzung(2);
    let anfrage =
        |name: &str| json!({ "typ": "einwerfen", "ziel": "anfrage", "name": name, "daten": "AQ" });
    for i in 0..100 {
        assert_eq!(
            u.rufen(&b, anfrage(&format!("raten{i}")))["fehler"],
            "nicht_gefunden"
        );
    }
    assert_eq!(
        u.rufen(&u.sitzung(2), anfrage("raten"))["fehler"],
        "zu_viele_anfragen"
    );

    // Draining: one account gets carol's packages at most 30 times per hour; the limit is per
    // caller (PB2-02), so bob's lookups never block another account's.
    {
        let db = u.z.db();
        for _ in 0..50 {
            db.execute(
                "INSERT INTO schluesselpakete (geraet, paket, tag) VALUES (3, x'01', ?1)",
                [u.z.heute()],
            )
            .unwrap();
        }
    }
    let c = u.sitzung(3);
    let mut abgewiesen = 0;
    for _ in 0..40 {
        let (s, _) = u
            .http("GET", "/api/schluesselpakete/carol", &b, Body::empty())
            .await;
        if s == StatusCode::TOO_MANY_REQUESTS {
            abgewiesen += 1;
        }
    }
    assert_eq!(abgewiesen, 10);
    assert_eq!(
        u.anzahl("SELECT COUNT(*) FROM schluesselpakete WHERE geraet = 3"),
        50 - 30
    );
    // Another caller (carol herself) is not blocked by bob's exhausted budget.
    let (s, _) = u
        .http("GET", "/api/schluesselpakete/carol", &c, Body::empty())
        .await;
    assert_eq!(s, StatusCode::OK);
    // An hour later the budget is back.
    u.uhr.vorstellen(3600);
    let (s, _) = u
        .http("GET", "/api/schluesselpakete/carol", &b, Body::empty())
        .await;
    assert_eq!(s, StatusCode::OK);
}

/// PB-03: IPv6 clients are limited per /64, the counter map is bounded.
#[test]
fn ipv6_pro_64_und_begrenzte_tabelle() {
    let b = Begrenzer::default();
    // 10 addresses from one /64 share the limit of 3.
    let mut ergebnisse = Vec::new();
    for i in 0..10 {
        let a = ip(&format!("2001:db8:1:2::{i:x}"));
        ergebnisse.push(b.zaehlen(a.schluessel("anmeldung"), (3, 3600), 1000));
    }
    assert_eq!(ergebnisse.iter().filter(|e| e.is_ok()).count(), 3);
    // Another /64 has its own budget; IPv4-mapped IPv6 counts as the IPv4 address.
    b.zaehlen(
        ip("2001:db8:1:3::1").schluessel("anmeldung"),
        (3, 3600),
        1000,
    )
    .unwrap();
    assert_eq!(
        ip("::ffff:203.0.113.9").schluessel("x"),
        ip("203.0.113.9").schluessel("x")
    );

    // Full table: ended windows are dropped first; if it is still full, an eighth of the
    // counters is dropped and the new key counts (PB2-01: a flood never locks out everyone).
    let b = Begrenzer::mit_kapazitaet(100);
    for i in 0..100 {
        b.zaehlen(format!("alt{i}"), (5, 60), 0).unwrap();
    }
    b.zaehlen("neu".into(), (5, 60), 120).unwrap();
    assert_eq!(b.anzahl(), 1, "ended windows dropped on overflow");
    for i in 0..99 {
        b.zaehlen(format!("voll{i}"), (5, 3600), 120).unwrap();
    }
    for i in 0..1000 {
        b.zaehlen(format!("flut{i}"), (5, 3600), 120).unwrap();
        assert!(b.anzahl() <= 100, "memory stays bounded");
    }
    b.zaehlen("noch".into(), (5, 3600), 120).unwrap();
}

/// PB2-01: a full replay cache forgets the challenges that expire first instead of refusing
/// every login.
#[test]
fn volle_wiederholungssperre_sperrt_niemanden_aus() {
    use server::herausforderung::Herausforderungen;
    let h = Herausforderungen::mit_kapazitaet(16);
    for _ in 0..100 {
        assert!(h.verbrauchen(&h.ausstellen(START), START));
    }
    let frisch = h.ausstellen(START);
    assert!(h.verbrauchen(&frisch, START));
    assert!(
        !h.verbrauchen(&frisch, START),
        "a just used challenge is still single use"
    );
}

/// PB-04: challenges are stateless; issuing any number stores nothing, each verifies once.
#[tokio::test]
async fn herausforderungen_ohne_speicher() {
    use server::herausforderung::{HERAUSFORDERUNG_SEKUNDEN, Herausforderungen};
    let h = Herausforderungen::mit_kapazitaet(3);
    // Far more than the old global store (10 000) – nothing is kept until consumption.
    let werte: Vec<[u8; 32]> = (0..20_000).map(|_| h.ausstellen(START)).collect();
    assert!(h.verbrauchen(&werte[19_999], START + 10));
    assert!(!h.verbrauchen(&werte[19_999], START + 10), "single use");
    let mut falsch = werte[0];
    falsch[20] ^= 1;
    assert!(!h.verbrauchen(&falsch, START), "forged tag");
    let mut verlaengert = werte[0];
    verlaengert[15] ^= 0x80;
    assert!(
        !h.verbrauchen(&verlaengert, START),
        "expiry is authenticated"
    );
    assert!(
        !h.verbrauchen(&werte[1], START + HERAUSFORDERUNG_SEKUNDEN),
        "expired"
    );
    // Another server instance (restart) does not accept them.
    assert!(!Herausforderungen::default().verbrauchen(&werte[2], START));
    // Replay cache full: the entries expiring first are forgotten (PB2-01), no lockout.
    assert!(h.verbrauchen(&werte[3], START));
    assert!(h.verbrauchen(&werte[4], START));
    assert!(h.verbrauchen(&werte[5], START));
    let spaeter = h.ausstellen(START + HERAUSFORDERUNG_SEKUNDEN);
    assert!(h.verbrauchen(&spaeter, START + HERAUSFORDERUNG_SEKUNDEN));

    // Over HTTP: issued challenges verify with the server's state.
    let u = umgebung();
    let a = Request::post("/api/herausforderung")
        .body(Body::empty())
        .unwrap();
    let r = u.app.clone().oneshot(a).await.unwrap();
    let b = r.into_body().collect().await.unwrap().to_bytes();
    let v: Value = serde_json::from_slice(&b).unwrap();
    let wert: [u8; 32] = server::aus_b64_fest(v["herausforderung"].as_str().unwrap()).unwrap();
    assert!(u.z.herausforderungen.verbrauchen(&wert, u.z.jetzt()));
}

/// PB-05: linking packages are capped per account (2 channels) and in total (64 MiB).
#[tokio::test]
async fn kopplung_speicher_begrenzt() {
    use server::kopplung::{MAX_BYTES_GESAMT, MAX_PAKET};
    let u = umgebung();
    let a = u.sitzung(1);
    let paket = || Body::from(vec![7u8; MAX_PAKET]);
    let kanal = |i: u8| format!("/api/kopplung/{}", b64(&[i; 16]));
    for i in 0..2 {
        let (s, _) = u.http("PUT", &kanal(i), &a, paket()).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }
    let (s, v) = u.http("PUT", &kanal(2), &a, paket()).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::TOO_MANY_REQUESTS, Some("zu_viele_anfragen"))
    );
    // Fetching one frees the slot.
    let (s, _) = u.http("GET", &kanal(0), &a, Body::empty()).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = u.http("PUT", &kanal(2), &a, paket()).await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // Other accounts filled the budget up to just below 64 MiB: no room for another 2 MiB.
    {
        let mut offen = u.z.kopplungen.lock().unwrap();
        let belegt: usize = offen.values().map(|k| k.paket.len()).sum();
        let mut rest = MAX_BYTES_GESAMT - belegt - MAX_PAKET / 2;
        let mut i = 100u8;
        while rest > 0 {
            let n = rest.min(MAX_PAKET);
            offen.insert(
                [i; 16],
                server::Kopplungspaket {
                    ablauf: u64::MAX,
                    konto: 1000 + i as i64,
                    paket: vec![0; n],
                },
            );
            rest -= n;
            i += 1;
        }
    }
    let b = u.sitzung(2);
    let (s, _) = u.http("PUT", &kanal(50), &b, paket()).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    let (s, _) = u
        .http("PUT", &kanal(50), &b, Body::from(vec![1u8; 1024]))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "small packages still fit");
}

fn anfrage(name: &str, n: usize) -> Value {
    json!({ "typ": "einwerfen", "ziel": "anfrage", "name": name, "daten": b64(&vec![1u8; n]) })
}

fn an_geraet(adresse: &[u8; 32], n: usize) -> Value {
    json!({ "typ": "einwerfen", "ziel": "geraet", "postfach": b64(adresse), "daten": b64(&vec![1u8; n]) })
}

/// PB-06: smaller contact requests, per-target limits, daily byte quotas, free-space guard.
#[tokio::test]
async fn speicher_kontingente() {
    use server::relais::MAX_ANFRAGE;
    let u = umgebung_mit(|k| {
        k.quote_einwurf = 2 * 1024 * 1024;
        k.quote_dateien = 1024 * 1024;
    });
    let (a, c) = (u.sitzung(1), u.sitzung(3));
    assert_eq!(
        u.rufen(&a, anfrage("bob", MAX_ANFRAGE + 1))["fehler"],
        "zu_gross"
    );
    assert_eq!(u.rufen(&a, anfrage("bob", MAX_ANFRAGE))["ok"], true);

    // Contact requests into bob: 10 per hour per sender (PB2-02: never shared by all senders).
    for _ in 0..9 {
        assert_eq!(u.rufen(&a, anfrage("bob", 10))["ok"], true);
    }
    assert_eq!(
        u.rufen(&a, anfrage("bob", 10))["fehler"],
        "zu_viele_anfragen"
    );
    assert_eq!(
        u.rufen(&c, anfrage("bob", 10))["ok"],
        true,
        "another sender is not blocked by alice"
    );
    assert_eq!(
        u.rufen(&a, anfrage("alice", 10))["ok"],
        true,
        "other targets unaffected"
    );

    // Daily deposit quota per account (2 MiB here; alice used ~0.5 MiB above).
    let bob_inbox = [0x42u8; 32];
    for _ in 0..3 {
        assert_eq!(u.rufen(&a, an_geraet(&bob_inbox, 400 * 1024))["ok"], true);
    }
    assert_eq!(
        u.rufen(&a, an_geraet(&bob_inbox, 400 * 1024))["fehler"],
        "zu_viele_anfragen"
    );
    // Another session or device of the account does not help; the next day does.
    assert_eq!(
        u.rufen(&u.sitzung(1), an_geraet(&bob_inbox, 400 * 1024))["fehler"],
        "zu_viele_anfragen"
    );
    u.uhr.vorstellen(86_400);
    assert_eq!(u.rufen(&a, an_geraet(&bob_inbox, 400 * 1024))["ok"], true);

    // Daily blob quota (1 MiB here): the second upload is refused and leaves no file.
    let (s, _) = u
        .http(
            "POST",
            "/api/dateien?erwartet=1",
            &a,
            Body::from(vec![0u8; 600 * 1024]),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, v) = u
        .http(
            "POST",
            "/api/dateien?erwartet=1",
            &a,
            Body::from(vec![0u8; 600 * 1024]),
        )
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::TOO_MANY_REQUESTS, Some("zu_viele_anfragen"))
    );
    assert_eq!(std::fs::read_dir(u.z.konfig.dateien()).unwrap().count(), 1);

    // Free-space guard: nothing new is accepted while the disk is (configured as) too full.
    let voll = umgebung_mit(|k| k.min_frei = u64::MAX);
    let b = voll.sitzung(2);
    assert_eq!(
        voll.rufen(&b, an_geraet(&[0x41; 32], 10))["fehler"],
        "speicher_voll"
    );
    let (s, v) = voll
        .http(
            "POST",
            "/api/dateien?erwartet=1",
            &b,
            Body::from(vec![0u8; 10]),
        )
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::CONFLICT, Some("speicher_voll"))
    );
    assert_eq!(voll.anzahl("SELECT COUNT(*) FROM nachrichten"), 0);
}

// ---------------------------------------------------------------- WebSocket (PB-07)

use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

impl Umgebung {
    async fn starten(&self) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = listener.local_addr().unwrap();
        let app = self
            .app
            .clone()
            .into_make_service_with_connect_info::<std::net::SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        adresse
    }
}

async fn verbinden(adresse: std::net::SocketAddr) -> Ws {
    tokio_tungstenite::connect_async(format!("ws://{adresse}/api/ws"))
        .await
        .unwrap()
        .0
}

async fn senden(ws: &mut Ws, v: Value) -> Value {
    ws.send(Message::text(v.to_string())).await.unwrap();
    loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .unwrap()
        {
            Some(Ok(Message::Text(t))) => return serde_json::from_str(&t).unwrap(),
            Some(Ok(_)) => continue,
            anderes => panic!("no reply: {anderes:?}"),
        }
    }
}

/// True once the server closed the connection (reads until close, at most 5 s).
async fn geschlossen(ws: &mut Ws) -> bool {
    let ende = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        match tokio::time::timeout_at(ende, ws.next()).await {
            Err(_) => return false,
            Ok(Some(Ok(Message::Close(_))) | None | Some(Err(_))) => return true,
            Ok(Some(Ok(_))) => continue,
        }
    }
}

/// PB-07: login deadline, small frames before login, idle timeout, connection caps.
#[tokio::test]
async fn websocket_grenzen() {
    use server::relais::{MAX_VOR_ANMELDUNG, MAX_WS_GERAET, MAX_WS_PRAEFIX};
    let u = umgebung_mit(|k| {
        k.ws_anmeldefrist = Duration::from_millis(300);
        k.ws_ping = Duration::from_millis(200);
    });
    let adresse = u.starten().await;

    // No login within the deadline → closed.
    let mut ws = verbinden(adresse).await;
    assert!(geschlossen(&mut ws).await, "login deadline");
    // Large frame before login → closed at once (no reply).
    let mut ws = verbinden(adresse).await;
    let gross = json!({ "typ": "anmelden", "sitzung": "x".repeat(MAX_VOR_ANMELDUNG) });
    ws.send(Message::text(gross.to_string())).await.unwrap();
    assert!(geschlossen(&mut ws).await, "large frame before login");

    // Logged in and reading (pongs answered by the client) → stays open past the idle time.
    let a = u.sitzung(1);
    let mut ws = verbinden(adresse).await;
    assert_eq!(
        senden(&mut ws, json!({ "typ": "anmelden", "sitzung": a })).await["ok"],
        true
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(1200), geschlossen(&mut ws))
            .await
            .is_err(),
        "an active client stays connected"
    );
    let r = senden(
        &mut ws,
        json!({ "typ": "abholen", "ziel": "anfrage", "id": 1 }),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    // A client that stops answering pings is dropped.
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(geschlossen(&mut ws).await, "idle timeout");

    // Per device: at most MAX_WS_GERAET logged-in connections.
    let mut offen = Vec::new();
    for _ in 0..MAX_WS_GERAET {
        let mut ws = verbinden(adresse).await;
        assert_eq!(
            senden(&mut ws, json!({ "typ": "anmelden", "sitzung": a })).await["ok"],
            true
        );
        offen.push(ws);
    }
    let mut ws = verbinden(adresse).await;
    let r = senden(&mut ws, json!({ "typ": "anmelden", "sitzung": a })).await;
    assert_eq!(r["fehler"], "zu_viele_anfragen");
    drop(offen);
    drop(ws);

    // Per address block: the connection after MAX_WS_PRAEFIX is refused before the upgrade.
    let u = umgebung();
    let adresse = u.starten().await;
    let mut offen = Vec::new();
    for _ in 0..MAX_WS_PRAEFIX {
        offen.push(verbinden(adresse).await);
    }
    let fehler = tokio_tungstenite::connect_async(format!("ws://{adresse}/api/ws"))
        .await
        .unwrap_err();
    assert!(fehler.to_string().contains("429"), "{fehler}");
    drop(offen.pop());
    tokio::time::sleep(Duration::from_millis(100)).await;
    verbinden(adresse).await;
}

fn gruppe_anlegen(u: &Umgebung, sitzung: &str) -> (Value, [u8; 32], [u8; 32]) {
    let (p, t) = (zufall::<32>(), zufall::<32>());
    let r = u.rufen(
        sitzung,
        json!({ "typ": "gruppe_anlegen", "postfach": b64(&p), "token": b64(&t), "epoche": 0 }),
    );
    (r, p, t)
}

/// PB-08: group mailbox creation is rate-limited; idle empty mailboxes expire after 60 days.
#[tokio::test]
async fn gruppen_postfaecher_begrenzt_und_ablaufend() {
    use server::ablauf::aufraeumen;
    let u = umgebung();
    let a = u.sitzung(1);
    let mut gruppen = Vec::new();
    for _ in 0..100 {
        let (r, p, t) = gruppe_anlegen(&u, &a);
        assert_eq!(r["ok"], true, "{r}");
        gruppen.push((p, t));
    }
    assert_eq!(
        gruppe_anlegen(&u, &u.sitzung(1)).0["fehler"],
        "zu_viele_anfragen"
    );
    assert_eq!(
        gruppe_anlegen(&u, &u.sitzung(2)).0["ok"],
        true,
        "per account"
    );

    let abholen = |s: &str, (p, t): &([u8; 32], [u8; 32])| {
        u.rufen(
            s,
            json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(p), "token": b64(t),
                    "leser": b64(&[9u8; 16]) }),
        )
    };
    // Group 0 gets a deposit today, group 1 is fetched after 30 days, the rest stays idle.
    let (p0, t0) = gruppen[0];
    let r = u.rufen(
        &a,
        json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p0), "token": b64(&t0),
                "epoche": 0, "erwartet": 2, "daten": "AQ" }),
    );
    assert_eq!(r["ok"], true, "{r}");
    u.uhr.vorstellen(30 * 86_400);
    assert_eq!(abholen(&a, &gruppen[1])["ok"], true);
    u.uhr.vorstellen(31 * 86_400);
    let b = aufraeumen(&u.z).await.unwrap();
    // 99 idle ones (incl. group 0: its item expired after 4 days) + bob's, group 1 stays.
    assert_eq!(b.gruppen, 100);
    let a = u.sitzung(1);
    assert_eq!(abholen(&a, &gruppen[1])["ok"], true);
    assert_eq!(abholen(&a, &gruppen[0])["fehler"], "nicht_gefunden");
    assert_eq!(u.anzahl("SELECT COUNT(*) FROM gruppen_token"), 1);
    assert_eq!(u.anzahl("SELECT COUNT(*) FROM lesemarken WHERE art = 1"), 0);
}

/// PB-09: migration to AUTOINCREMENT keeps the data; deleted ids are not handed out again.
#[test]
fn migration_ids_nicht_wiederverwendet() {
    let d = tempfile::tempdir().unwrap();
    let pfad = d.path().join("chat.db");
    {
        let c = rusqlite::Connection::open(&pfad).unwrap();
        server::db::migrieren_bis(&c, 3).unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys = ON;
             INSERT INTO konten (id, name, tag) VALUES (1, 'alice', 0), (2, 'bob', 0);
             INSERT INTO geraete (id, konto, ed25519, mldsa, credential, tag)
                 VALUES (1, 1, x'01', x'00', x'00', 0), (2, 2, x'02', x'00', x'00', 0);
             INSERT INTO sitzungen (token_hash, geraet, ablauf_tag) VALUES (x'aa', 1, 99), (x'bb', 2, 99);
             INSERT INTO geraete_postfaecher (token_hash, geraet) VALUES (x'a1', 1), (x'b2', 2);
             INSERT INTO anfrage_postfaecher (konto) VALUES (1), (2);
             INSERT INTO schluesselpakete (geraet, paket, tag) VALUES (2, x'01', 0);",
        )
        .unwrap();
    }
    let c = server::db::oeffnen(&pfad).unwrap();
    let zahl = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(zahl("SELECT COUNT(*) FROM sitzungen"), 2, "data kept");
    assert_eq!(zahl("SELECT COUNT(*) FROM schluesselpakete"), 1);
    assert_eq!(zahl("SELECT COUNT(*) FROM pragma_foreign_key_check"), 0);
    assert_eq!(zahl("SELECT foreign_keys FROM pragma_foreign_keys"), 1);
    // Cascades still work against the rebuilt tables.
    c.execute("DELETE FROM konten WHERE id = 2", []).unwrap();
    assert_eq!(zahl("SELECT COUNT(*) FROM geraete"), 1);
    assert_eq!(zahl("SELECT COUNT(*) FROM sitzungen"), 1);
    assert_eq!(zahl("SELECT COUNT(*) FROM schluesselpakete"), 0);
    // The highest ids were deleted; new rows get fresh ones.
    c.execute("INSERT INTO konten (name, tag) VALUES ('neu', 0)", [])
        .unwrap();
    assert_eq!(c.last_insert_rowid(), 3);
    c.execute("DELETE FROM geraete WHERE id = 1", []).unwrap();
    c.execute(
        "INSERT INTO geraete (konto, ed25519, mldsa, credential, tag) VALUES (3, x'03', x'00', x'00', 0)",
        [],
    )
    .unwrap();
    assert_eq!(c.last_insert_rowid(), 3);
}

/// PB-09: deleting an account or device removes its inbox and contact-request items.
#[tokio::test]
async fn loeschen_entfernt_postfaecher() {
    let u = umgebung();
    let (a, c) = (u.sitzung(1), u.sitzung(3));
    // A second device of alice (4) with its own inbox.
    u.z.db()
        .execute_batch(
            "INSERT INTO geraete (id, konto, ed25519, mldsa, credential, tag)
                 VALUES (4, 1, x'04', x'00', x'00', 0);
             INSERT INTO geraete_postfaecher (token_hash, geraet) VALUES (randomblob(32), 4);",
        )
        .unwrap();
    let inbox4: Vec<u8> =
        u.z.db()
            .query_row(
                "SELECT token_hash FROM geraete_postfaecher WHERE geraet = 4",
                [],
                |r| r.get(0),
            )
            .unwrap();
    let inbox4: [u8; 32] = inbox4.try_into().unwrap();
    for ziel in [
        an_geraet(&inbox4, 10),
        an_geraet(&[0x41; 32], 10),
        anfrage("alice", 10),
    ] {
        assert_eq!(u.rufen(&c, ziel)["ok"], true);
    }
    // Alice's device 1 acknowledges the request item (read mark in the request mailbox).
    let r = u.rufen(
        &a,
        json!({ "typ": "quittieren", "ziel": "anfrage", "bis": 0 }),
    );
    assert_eq!(r["ok"], true, "{r}");
    let r = u.rufen(
        &u.sitzung(4),
        json!({ "typ": "quittieren", "ziel": "anfrage", "bis": 0 }),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(u.anzahl("SELECT COUNT(*) FROM nachrichten"), 3);
    assert_eq!(u.anzahl("SELECT COUNT(*) FROM lesemarken WHERE art = 3"), 2);

    // Removed by itself (removing it from device 1 needs a signed command, BA-21 T06).
    let (s, _) = u
        .http("DELETE", "/api/geraete/4", &u.sitzung(4), Body::empty())
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        u.anzahl("SELECT COUNT(*) FROM nachrichten"),
        2,
        "device 4 inbox emptied"
    );
    assert_eq!(u.anzahl("SELECT COUNT(*) FROM lesemarken WHERE art = 3"), 1);

    let (s, _) = u.http("DELETE", "/api/konto", &a, Body::empty()).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        u.anzahl("SELECT COUNT(*) FROM nachrichten"),
        0,
        "inbox and requests gone"
    );
    assert_eq!(u.anzahl("SELECT COUNT(*) FROM lesemarken"), 0);
    // A new account does not get alice's id.
    u.z.db()
        .execute("INSERT INTO konten (name, tag) VALUES ('dora', 0)", [])
        .unwrap();
    assert_eq!(u.z.db().last_insert_rowid(), 4);
}

/// PB-10: the hourly cleanup leaves an empty WAL file.
#[tokio::test]
async fn wal_nach_aufraeumen_leer() {
    let u = umgebung();
    let a = u.sitzung(1);
    for _ in 0..20 {
        assert_eq!(u.rufen(&a, an_geraet(&[0x42; 32], 64 * 1024))["ok"], true);
    }
    let wal = u.z.konfig.datenbank().with_extension("db-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 0);
    server::ablauf::aufraeumen(&u.z).await.unwrap();
    assert_eq!(std::fs::metadata(&wal).unwrap().len(), 0);
}

/// PB-11: malformed query, path and JSON give the uniform `{"fehler":"ungueltig"}`.
#[tokio::test]
async fn einheitliche_fehler_der_extraktoren() {
    let u = umgebung();
    let a = u.sitzung(1);
    let datei = b64(&[1u8; 32]);
    for (methode, pfad, body) in [
        ("POST", "/api/dateien?erwartet=viele".to_string(), ""),
        ("POST", "/api/dateien".to_string(), ""),
        ("GET", format!("/api/dateien/{datei}"), ""),
        ("POST", format!("/api/dateien/{datei}/quittung"), "{kaputt"),
        ("PUT", "/api/push".to_string(), r#"{"art":1}"#),
        ("DELETE", "/api/geraete/abc".to_string(), ""),
        ("POST", "/api/schluesselpakete".to_string(), "[]"),
    ] {
        let (s, v) = u.http(methode, &pfad, &a, Body::from(body)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{methode} {pfad}");
        assert_eq!(v["fehler"], "ungueltig", "{methode} {pfad}: {v}");
    }
}

/// POST `pfad` with JSON `body` through `app`; only the status matters.
async fn posten(app: &axum::Router, pfad: &str, body: &Value, cf_ip: Option<&str>) -> StatusCode {
    let mut a = Request::builder()
        .method("POST")
        .uri(pfad)
        .header("content-type", "application/json");
    if let Some(i) = cf_ip {
        a = a.header("cf-connecting-ip", i);
    }
    let a = a.body(Body::from(body.to_string())).unwrap();
    app.clone().oneshot(a).await.unwrap().status()
}

/// BA-20 T03: on the onion path all users share no IP; limits key on the named device (login)
/// with a shared onion bucket of `ONION_FAKTOR` × the IP limit; a spoofed CF header is ignored.
#[tokio::test]
async fn onion_grenzen_pro_geraet() {
    use server::begrenzung::{ONION_FAKTOR, Onion, grenze};
    let u = umgebung();
    let onion = server::app(u.z.clone()).layer(axum::Extension(Onion));
    let anmeldung = |geraet: u8| {
        json!({
            "ed25519": b64(&[geraet; 32]),
            "herausforderung": b64(&[0u8; 32]),
            "signatur_ed25519": b64(&[0u8; 64]),
            "signatur_mldsa": b64(&[0u8; 8]),
        })
    };
    let (max, _) = grenze::ANMELDUNG;
    // Device 1: refused (bad signature) up to its own limit, then 429.
    for _ in 0..max {
        let s = posten(&onion, "/api/anmeldung", &anmeldung(1), None).await;
        assert_ne!(s, StatusCode::TOO_MANY_REQUESTS);
    }
    let s = posten(&onion, "/api/anmeldung", &anmeldung(1), Some("203.0.113.7")).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    // Another device over the same onion path is not locked out by device 1.
    let s = posten(&onion, "/api/anmeldung", &anmeldung(2), None).await;
    assert_ne!(s, StatusCode::TOO_MANY_REQUESTS);
    // Clearnet counters are separate: device 1 from an IP is still allowed.
    let s = posten(&u.app, "/api/anmeldung", &anmeldung(1), None).await;
    assert_ne!(s, StatusCode::TOO_MANY_REQUESTS);
    // Challenges name nothing: shared onion bucket, far above the per-IP limit.
    let (max, _) = grenze::HERAUSFORDERUNG;
    for _ in 0..max * 2 {
        let s = posten(&onion, "/api/herausforderung", &json!({}), None).await;
        assert_eq!(s, StatusCode::OK);
    }
    // ... but it is bounded: devices together stay under ONION_FAKTOR × limit.
    let (max, _) = grenze::ANMELDUNG;
    let mut zugelassen = max as u64 + 1; // device 1 (incl. the refused one) and device 2
    for g in 3..=255u8 {
        for _ in 0..max {
            if posten(&onion, "/api/anmeldung", &anmeldung(g), None).await
                == StatusCode::TOO_MANY_REQUESTS
            {
                break;
            }
            zugelassen += 1;
        }
    }
    assert_eq!(zugelassen, (max * ONION_FAKTOR) as u64);
}
