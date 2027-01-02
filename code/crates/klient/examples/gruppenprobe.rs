//! Scripted group for the iPhone UI test `testGruppeEndeZuEnde` (BA-41, CI only): registers
//! `anna` and `ben` on a test server and writes a contact code of anna to `<ausgabe>`. Whoever
//! redeems it is added to the group „Runde“ of anna and ben and gets „Hallo aus der Runde“ from
//! ben; then anna and ben each send the group line they see about it („anna liest: …“), which the
//! test compares. ben accepts a contact request after a pause (the app shows „Angefragt“ meanwhile) and
//! reacts in the group: to „1“ with typing and then „Fertig getippt“, to „2“ with
//! typing that ends without a message, to „3“ and „4“ with typing that ends, after which anna writes
//! „anna sah ben tippen“ plus the digit if the signal reached her (digits: the keyboard does not correct them). Runs until killed.
//!
//! Usage: cargo run -p klient --example gruppenprobe --release -- <server> <einladung> <einladung> <ausgabe>

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use klient::mitgliedsstand::Mitgliedsstand;
use klient::{Klient, KlientFehler};

/// How long ben types, and how long a request stays open.
const PAUSE: Duration = Duration::from_secs(8);

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let [_, server, einladung_anna, einladung_ben, ausgabe] = a.as_slice() else {
        eprintln!("usage: gruppenprobe <server> <einladung> <einladung> <ausgabe>");
        std::process::exit(2);
    };
    let ordner = tempfile::tempdir().expect("tempdir");
    let anna = konto(server, ordner.path().join("anna"), "anna", einladung_anna).await;
    let ben = konto(server, ordner.path().join("ben"), "ben", einladung_ben).await;
    let code = anna.kontaktcode_erstellen().await.expect("kontaktcode");
    ben.kontaktcode_einloesen(code).await.expect("einloesen");
    let code = anna.kontaktcode_erstellen().await.expect("kontaktcode");
    std::fs::write(ausgabe, &code).expect("ausgabe");
    eprintln!("gruppenprobe: bereit");

    let mut gruppe: Option<String> = None;
    let mut dabei: HashSet<String> = HashSet::new();
    let mut erledigt: HashSet<String> = HashSet::new();
    loop {
        if let Err(e) = runde(&anna, &ben, &mut gruppe, &mut dabei, &mut erledigt).await {
            eprintln!("gruppenprobe: {e:?}");
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
}

async fn konto(
    server: &str,
    ordner: std::path::PathBuf,
    name: &str,
    einladung: &str,
) -> Arc<Klient> {
    std::fs::create_dir_all(&ordner).expect("ordner");
    let k = Klient::neu(
        server.to_owned(),
        None,
        ordner.to_string_lossy().into_owned(),
        None,
        None,
        None,
    )
    .expect("klient");
    let pass = klient::passphrase::passphrase_erzeugen().text;
    k.clone()
        .registrieren(name.to_owned(), einladung.to_owned(), pass)
        .await
        .expect("registrieren");
    k
}

async fn runde(
    anna: &Klient,
    ben: &Klient,
    gruppe: &mut Option<String>,
    dabei: &mut HashSet<String>,
    erledigt: &mut HashSet<String>,
) -> Result<(), KlientFehler> {
    for k in [anna, ben] {
        k.eingang_abholen().await?;
        k.synchronisieren().await?;
    }
    let kontakte = anna.kontakte().await?;
    let Some(g) = gruppe.clone() else {
        // The group exists before the app joins, so its entry is „anna hat dich hinzugefügt“.
        if let Some(b) = kontakte.iter().find(|c| c.name == "ben") {
            let neu = anna.gruppe_anlegen("Runde".into(), vec![b.gruppe.clone()]);
            *gruppe = Some(neu.await?.gruppe);
        }
        return Ok(());
    };
    if !ben.gruppen().await?.iter().any(|x| x.gruppe == g) {
        return Ok(());
    }
    for c in kontakte.iter().filter(|c| c.name != "ben") {
        if !dabei.contains(&c.gruppe) {
            anna.gruppe_mitglieder_hinzufuegen(g.clone(), vec![c.gruppe.clone()])
                .await?;
            dabei.insert(c.gruppe.clone());
            ben.synchronisieren().await?;
            ben.senden(g.clone(), "Hallo aus der Runde".into(), false)
                .await?;
        }
        for (k, ich) in [(anna, "anna"), (ben, "ben")] {
            let gemeldet = format!("{ich}/{}", c.gruppe);
            if dabei.contains(&gemeldet) {
                continue;
            }
            let zeile =
                k.nachrichten(g.clone()).await?.into_iter().find(|n| {
                    n.system && n.text.ends_with(" hinzugefügt") && n.text.contains(&c.name)
                });
            if let Some(n) = zeile {
                k.senden(g.clone(), format!("{ich} liest: {}", n.text), false)
                    .await?;
                dabei.insert(gemeldet);
            }
        }
    }
    for m in ben.gruppe(g.clone()).await?.mitglieder {
        if let Mitgliedsstand::FragtAn { anfrage } = m.stand {
            tokio::time::sleep(PAUSE).await;
            ben.anfrage_annehmen(anfrage).await?;
        }
    }
    for n in ben.nachrichten(g.clone()).await? {
        if n.eigen || n.system || !erledigt.insert(n.id.clone()) {
            continue;
        }
        if n.text == "3" || n.text == "4" {
            // Time for the app to leave the chat.
            tokio::time::sleep(PAUSE).await;
            ben.tippen(g.clone(), true).await?;
            let mut gesehen = false;
            for _ in 0..(PAUSE.as_millis() / 100) {
                tokio::time::sleep(Duration::from_millis(100)).await;
                gesehen |= anna.tippt_gerade(g.clone()).iter().any(|x| x == "ben");
            }
            ben.tippen(g.clone(), false).await?;
            let text = if gesehen {
                "anna sah ben tippen"
            } else {
                "anna sah nichts"
            };
            anna.senden(g.clone(), format!("{text} {}", n.text), false)
                .await?;
        }
        if n.text == "1" || n.text == "2" {
            ben.tippen(g.clone(), true).await?;
            tokio::time::sleep(PAUSE).await;
            if n.text == "1" {
                ben.senden(g.clone(), "Fertig getippt".into(), false)
                    .await?;
            } else {
                ben.tippen(g.clone(), false).await?;
            }
        }
    }
    Ok(())
}
