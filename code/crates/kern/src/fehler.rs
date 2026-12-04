//! Error type of the crypto core. Messages are English and technical; the UI maps the
//! variants to German texts.

use core::fmt;

/// Errors of the crypto core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fehler {
    /// Malformed or truncated encoding.
    Format(&'static str),
    /// Unknown protocol or payload version.
    Version(u8),
    /// A signature, co-signature or AEAD tag did not verify.
    Signatur(&'static str),
    /// Input violates a policy (suite, lifetime, size, key mismatch …).
    Regel(&'static str),
    /// Error reported by OpenMLS or libcrux.
    Krypto(String),
}

impl fmt::Display for Fehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fehler::Format(w) => write!(f, "format: {w}"),
            Fehler::Version(v) => write!(f, "unknown version {v}"),
            Fehler::Signatur(w) => write!(f, "signature: {w}"),
            Fehler::Regel(w) => write!(f, "policy: {w}"),
            Fehler::Krypto(w) => write!(f, "crypto: {w}"),
        }
    }
}

impl std::error::Error for Fehler {}

/// Result alias of the crypto core.
pub type Ergebnis<T> = Result<T, Fehler>;

/// Maps a library error to [`Fehler::Krypto`] with a short context label.
pub(crate) fn krypto<E: fmt::Debug>(was: &'static str) -> impl FnOnce(E) -> Fehler {
    move |e| Fehler::Krypto(format!("{was}: {e:?}"))
}

impl From<tls_codec::Error> for Fehler {
    fn from(_: tls_codec::Error) -> Self {
        Fehler::Format("tls codec")
    }
}
