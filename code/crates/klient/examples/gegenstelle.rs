//! Scripted chat partner for the app UI tests (BA-22/T10, CI only): registers the account
//! `gegenstelle` on a test server, writes a contact code to `<ausgabe>`, then loops: accepts
//! whoever redeemed the code, sends one one-time message „Geheim von der Gegenstelle“ to every
//! new chat, answers each received text with „Antwort: <text>“ and opens received one-time
//! messages (reply „Einmal gelesen“). Runs until killed.
//!
//! Demo mode for the App Store screenshots (BA-23/T09): `GEGENSTELLE_NAME=lena` and
//! `GEGENSTELLE_VORFUEHRUNG=1` – the partner sends natural German messages instead of test texts.
//! `GEGENSTELLE_OHNE_SCHUTZ=1`: reports screenshot protection off (peer warning, BA-29).
//!
//! Usage: cargo run -p klient --example gegenstelle --release -- <server> <einladung> <ausgabe>

use std::collections::HashSet;
use std::time::Duration;

use klient::Klient;

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let [_, server, einladung, ausgabe] = a.as_slice() else {
        eprintln!("usage: gegenstelle <server> <einladung> <ausgabe>");
        std::process::exit(2);
    };
    let ordner = tempfile::tempdir().expect("tempdir");
    let k = Klient::neu(
        server.clone(),
        None,
        ordner.path().to_string_lossy().into_owned(),
        None,
        None,
        None,
    )
    .expect("klient");
    let pass = klient::passphrase::passphrase_erzeugen().text;
    k.clone()
        .registrieren(texte().name, einladung.clone(), pass)
        .await
        .expect("registrieren");
    let code = k.kontaktcode_erstellen().await.expect("kontaktcode");
    std::fs::write(ausgabe, &code).expect("ausgabe");
    eprintln!("gegenstelle: bereit");

    let mut begruesst: HashSet<String> = HashSet::new();
    let mut erledigt: HashSet<String> = HashSet::new();
    loop {
        if let Err(e) = runde(&k, &mut begruesst, &mut erledigt).await {
            eprintln!("gegenstelle: {e:?}");
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
}

/// Texts of the partner: test texts (UI test assertions) or the demo for the screenshots.
struct Texte {
    name: String,
    gruss: Vec<&'static str>,
    einmal: &'static str,
    antwort: Option<&'static str>,
}

fn texte() -> Texte {
    let name = std::env::var("GEGENSTELLE_NAME").unwrap_or_else(|_| "gegenstelle".into());
    if std::env::var("GEGENSTELLE_VORFUEHRUNG").as_deref() == Ok("1") {
        Texte {
            name,
            gruss: vec![
                "Hey! Bist du am Samstag beim Grillen dabei?",
                "Ich bring Salat mit, du die Getränke? 🙂",
            ],
            einmal: "Der Code für das Gartentor ist 4711",
            antwort: Some("Super, dann bis Samstag! 👋"),
        }
    } else {
        Texte {
            name,
            gruss: vec![],
            einmal: "Geheim von der Gegenstelle",
            antwort: None,
        }
    }
}

async fn runde(
    k: &Klient,
    begruesst: &mut HashSet<String>,
    erledigt: &mut HashSet<String>,
) -> Result<(), klient::KlientFehler> {
    k.eingang_abholen().await?;
    for c in k.chats().await? {
        k.abholen(c.gruppe.clone()).await?;
        if begruesst.insert(c.gruppe.clone()) {
            // BA-29: peer warning „keinen Screenshot-Schutz“ in the app's screen tests.
            if std::env::var("GEGENSTELLE_OHNE_SCHUTZ").as_deref() == Ok("1") {
                k.schutzstatus_setzen(false).await?;
            }
            let t = texte();
            for g in t.gruss {
                k.senden(c.gruppe.clone(), g.into(), false).await?;
            }
            k.senden(c.gruppe.clone(), t.einmal.into(), true).await?;
        }
        for n in k.nachrichten(c.gruppe.clone()).await? {
            if n.eigen || n.system || !erledigt.insert(n.id.clone()) {
                continue;
            }
            if n.einmal {
                k.einmal_oeffnen(c.gruppe.clone(), n.id.clone()).await?;
                k.einmal_schliessen(c.gruppe.clone(), n.id.clone()).await?;
                k.senden(c.gruppe.clone(), "Einmal gelesen".into(), false)
                    .await?;
            } else {
                let antwort = texte()
                    .antwort
                    .map_or_else(|| format!("Antwort: {}", n.text), str::to_owned);
                k.senden(c.gruppe.clone(), antwort, false).await?;
            }
        }
        k.ansehen(c.gruppe.clone()).await?;
    }
    Ok(())
}
