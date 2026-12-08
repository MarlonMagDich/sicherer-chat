//! Protocol core of Sicherer Chat: OpenMLS (suite 0x004E) plus hybrid identities,
//! padding, sender-less envelopes and safety numbers. Own code only composes (D-15, D-19).

pub mod anbieter;
pub mod fehler;
pub mod geraetebestaetigung;
pub mod gruppe;
pub mod gruppeninfo;
pub mod identitaet;
pub mod kopplung;
pub mod loeschbefehl;
pub mod nachricht;
pub mod passwort;
pub mod polster;
pub mod postfach;
pub mod release;
pub mod schluesselpakete;
pub mod sicherheitsnummer;
pub mod sitzung;
pub mod umschlag;

pub use anbieter::{Anbieter, SUITE, VERSION};
pub use fehler::{Ergebnis, Fehler};

#[cfg(target_arch = "wasm32")]
mod wasm;
