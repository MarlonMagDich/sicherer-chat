//! Client core of Sicherer Chat (D-25): store, unlock, account, contacts, pairing over
//! `kern`. Swift and Kotlin call it only through UniFFI (`docs/protokoll.md`, UniFFI boundary);
//! no key, MLS state or raw server response crosses that boundary.

uniffi::setup_scaffolding!();

pub mod api;
pub mod entsperren;
pub mod fehler;
pub mod konto;
pub mod netz;
pub mod relais;
pub mod sitzung;
pub mod sperre;
pub mod tresor;

pub use fehler::{Ergebnis, KlientFehler};

/// Version of the client core (shown under „Über“).
#[uniffi::export]
pub fn kern_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Async round trip through the tokio runtime (smoke test for the bindings).
#[uniffi::export(async_runtime = "tokio")]
pub async fn bereit() -> bool {
    tokio::task::yield_now().await;
    true
}
