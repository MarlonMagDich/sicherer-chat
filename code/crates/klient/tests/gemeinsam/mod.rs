//! In-process chat server for the klient integration tests (real HTTP and WebSocket on
//! 127.0.0.1, in-memory database).
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use server::{Konfig, SystemUhr, Zustand};

pub struct Testserver {
    pub basis: String,
    pub z: Zustand,
    _verzeichnis: tempfile::TempDir,
}

impl Testserver {
    pub async fn starten() -> Self {
        let verzeichnis = tempfile::tempdir().unwrap();
        let konfig = Konfig {
            daten: verzeichnis.path().join("daten"),
            ..Konfig::default()
        };
        let z = Zustand::oeffnen(konfig, Arc::new(SystemUhr)).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = server::app(z.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self {
            basis: format!("http://127.0.0.1:{port}"),
            z,
            _verzeichnis: verzeichnis,
        }
    }

    /// Operator invite (as `server einladung anlegen`).
    pub fn einladung(&self) -> String {
        server::einladungen::einladung_anlegen(&self.z.db(), None, self.z.jetzt()).unwrap()
    }
}
