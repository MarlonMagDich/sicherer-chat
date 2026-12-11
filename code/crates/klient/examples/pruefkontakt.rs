//! App Review test contact (BA-23/T07, D-30): account `pruefkontakt` that accepts every contact
//! request, greets each new chat once and answers every text with „Antwort: <text>“; one-time
//! messages are opened and answered „Einmal gelesen“. Runs on LXC 114 during App Review
//! (`scripts/pruefkontakt.sh`), registered once with `server einladung pruefkontakt` (no
//! attestation, shown as „Gerät mit Warnung“).
//!
//! Environment: `PRUEFKONTAKT_SERVER` (e.g. http://127.0.0.1:8080), `PRUEFKONTAKT_DATEN` (store
//! directory, kept across restarts), `PRUEFKONTAKT_PASSPHRASE` (from the vault entry
//! `pruefkontakt`), `PRUEFKONTAKT_EINLADUNG` (only for the first start). Never logs content.
//!
//! Usage: cargo run -p klient --example pruefkontakt --release

use std::collections::HashSet;
use std::time::Duration;

use klient::Klient;

const NAME: &str = "pruefkontakt";
const GRUSS: &str =
    "Hallo! Ich bin der Testkontakt für die App-Prüfung. Ich antworte auf jede Nachricht.";

fn umgebung(n: &str) -> String {
    std::env::var(n).unwrap_or_else(|_| {
        eprintln!("pruefkontakt: {n} fehlt");
        std::process::exit(2)
    })
}

#[tokio::main]
async fn main() {
    let server = umgebung("PRUEFKONTAKT_SERVER");
    let daten = umgebung("PRUEFKONTAKT_DATEN");
    let passphrase = umgebung("PRUEFKONTAKT_PASSPHRASE");
    std::fs::create_dir_all(&daten).expect("daten");
    let k = Klient::neu(server, None, daten, None, None, None).expect("klient");
    if k.eingerichtet() {
        k.clone()
            .entsperren_mit_passphrase(passphrase)
            .await
            .expect("entsperren");
    } else {
        let einladung = umgebung("PRUEFKONTAKT_EINLADUNG");
        k.clone()
            .registrieren(NAME.into(), einladung, passphrase)
            .await
            .expect("registrieren");
    }
    eprintln!("pruefkontakt: bereit");

    // Everything already there is old: no second greeting or answer after a restart.
    let mut begruesst: HashSet<String> = HashSet::new();
    let mut erledigt: HashSet<String> = HashSet::new();
    if let Ok(chats) = k.chats().await {
        for c in chats {
            begruesst.insert(c.gruppe.clone());
            for n in k.nachrichten(c.gruppe.clone()).await.unwrap_or_default() {
                erledigt.insert(n.id);
            }
        }
    }
    loop {
        if let Err(e) = runde(&k, &mut begruesst, &mut erledigt).await {
            eprintln!("pruefkontakt: Fehler {:?}: {e:?}", e.code());
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

async fn runde(
    k: &Klient,
    begruesst: &mut HashSet<String>,
    erledigt: &mut HashSet<String>,
) -> Result<(), klient::KlientFehler> {
    k.eingang_abholen().await?;
    for a in k.anfragen().await? {
        k.anfrage_annehmen(a.gruppe).await?;
    }
    for c in k.chats().await? {
        k.abholen(c.gruppe.clone()).await?;
        if begruesst.insert(c.gruppe.clone()) {
            k.senden(c.gruppe.clone(), GRUSS.into(), false).await?;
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
            } else if n.datei.is_some() {
                k.senden(c.gruppe.clone(), "Datei erhalten".into(), false)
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
