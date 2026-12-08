//! Real groups (R-06): creation with name and admins, renaming, leaving.

use super::Sitzung;
use crate::fehler::{Ergebnis, Fehler};
use crate::gruppe::{Ausgang, Gruppe};
use crate::gruppeninfo::{self, Gruppeninfo};

impl Sitzung {
    /// Creates a real group named `name` with this account as the only admin.
    pub fn gruppe_erstellen_mit_name(&mut self, name: &str) -> Ergebnis<Vec<u8>> {
        let a = &self.anbieter;
        let info = Gruppeninfo {
            name: name.into(),
            admins: vec![gruppeninfo::konto_hash(
                a,
                &self.geraet.nachweis().inhalt.konto,
            )?],
        };
        let g = Gruppe::erstellen_mit_info(a, &self.geraet, &info)?;
        let id = g.id().to_vec();
        self.gruppen.insert(id.clone(), g);
        Ok(id)
    }

    /// Name of a real group; `None` for a 1:1 chat.
    pub fn gruppenname(&mut self, id: &[u8]) -> Ergebnis<Option<String>> {
        Ok(self.gruppe(id)?.info()?.map(|i| i.name))
    }

    /// Sets name and admin accounts (given as leaf indices of their devices). Pending.
    pub fn info_setzen(
        &mut self,
        id: &[u8],
        name: &str,
        admin_leaves: &[u32],
    ) -> Ergebnis<Ausgang> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        let mut admins = Vec::new();
        for (i, n) in gr.mitglieder()? {
            if admin_leaves.contains(&i) {
                let h = gruppeninfo::konto_hash(a, &n.inhalt.konto)?;
                if !admins.contains(&h) {
                    admins.push(h);
                }
            }
        }
        gr.info_setzen(
            a,
            g,
            &Gruppeninfo {
                name: name.into(),
                admins,
            },
        )
    }

    pub fn verlassen(&mut self, id: &[u8]) -> Ergebnis<Vec<Vec<u8>>> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.verlassen(a, g)
    }

    pub fn geraet_verlassen(&mut self, id: &[u8]) -> Ergebnis<Vec<u8>> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.geraet_verlassen(a, g)
    }

    pub fn vorschlaege_festschreiben(&mut self, id: &[u8]) -> Ergebnis<Option<Ausgang>> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.vorschlaege_festschreiben(a, g)
    }
}
