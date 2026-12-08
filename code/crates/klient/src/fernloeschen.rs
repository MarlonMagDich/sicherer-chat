//! Remote wipe receiver (AE-09 3). Filled in T09.

use crate::Klient;
use crate::fehler::Ergebnis;
use crate::nachrichten::Lauf;

/// Checks a wipe command from the device inbox.
pub fn pruefen(_l: &mut Lauf<'_>, _nutzlast: &[u8]) -> Ergebnis<()> {
    Ok(())
}

/// Wipes this device.
pub async fn ausfuehren(_k: &Klient) {}
