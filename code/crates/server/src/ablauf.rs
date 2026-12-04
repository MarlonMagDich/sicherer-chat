//! Clock abstraction (injectable for tests); expiry task follows in T08.

use std::sync::atomic::{AtomicU64, Ordering};

/// Source of the current unix time in seconds.
pub trait Uhr: Send + Sync {
    fn jetzt(&self) -> u64;
}

/// Real system clock.
pub struct SystemUhr;

impl Uhr for SystemUhr {
    fn jetzt(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

/// Settable clock for tests.
pub struct TestUhr(AtomicU64);

impl TestUhr {
    pub fn neu(sekunden: u64) -> Self {
        Self(AtomicU64::new(sekunden))
    }

    pub fn vorstellen(&self, sekunden: u64) {
        self.0.fetch_add(sekunden, Ordering::SeqCst);
    }
}

impl Uhr for TestUhr {
    fn jetzt(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}
