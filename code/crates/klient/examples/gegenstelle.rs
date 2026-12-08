//! Scripted chat partner for the app UI tests (BA-22/T10, CI only): registers the account
//! `gegenstelle` on a test server, writes a contact code to `<ausgabe>`, then loops: accepts
//! whoever redeemed the code, sends one one-time message „Geheim von der Gegenstelle“ to every
//! new chat, answers each received text with „Antwort: <text>“ and opens received one-time
//! messages (reply „Einmal gelesen“). Runs until killed.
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
        .registrieren("gegenstelle".into(), einladung.clone(), pass)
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

async fn runde(
    k: &Klient,
    begruesst: &mut HashSet<String>,
    erledigt: &mut HashSet<String>,
) -> Result<(), klient::KlientFehler> {
    k.eingang_abholen().await?;
    for c in k.chats().await? {
        k.abholen(c.gruppe.clone()).await?;
        if begruesst.insert(c.gruppe.clone()) {
            k.senden(c.gruppe.clone(), "Geheim von der Gegenstelle".into(), true)
                .await?;
        }
        for n in k.nachrichten(c.gruppe.clone()).await? {
            if n.eigen || !erledigt.insert(n.id.clone()) {
                continue;
            }
            if n.einmal {
                k.einmal_oeffnen(c.gruppe.clone(), n.id.clone()).await?;
                k.einmal_schliessen(c.gruppe.clone(), n.id.clone()).await?;
                k.senden(c.gruppe.clone(), "Einmal gelesen".into(), false)
                    .await?;
            } else {
                k.senden(c.gruppe.clone(), format!("Antwort: {}", n.text), false)
                    .await?;
            }
        }
        k.ansehen(c.gruppe.clone()).await?;
    }
    Ok(())
}
