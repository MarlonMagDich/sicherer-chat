<script lang="ts">
  // New group (R-06): name + contacts; this account becomes admin. Also used to add members to
  // an existing group (`gruppe` set): then only contacts not yet in it are offered.
  import type { Konto } from "../lib/konto";
  import Skelett from "../teile/Skelett.svelte";
  import type { Kontakt } from "../lib/kontakte";
  import { MAX_GRUPPENNAME, MAX_MITGLIEDER, type Gruppeneintrag } from "../lib/gruppen";

  interface Props {
    konto: Konto;
    /** Existing group: add members instead of creating one. */
    gruppe?: Gruppeneintrag;
    fertig: (gruppe: string) => void;
    zurueck: () => void;
  }
  let { konto, gruppe, fertig, zurueck }: Props = $props();

  let name = $state("");
  let suche = $state("");
  let kontakte: Kontakt[] = $state([]);
  let gewaehlt: string[] = $state([]);
  let fehler = $state("");
  let laeuft = $state(false);
  let geladen = $state(false);

  async function laden() {
    const alle = await konto.kontakte.alle();
    kontakte = alle.filter((k) => !gruppe?.mitglieder.some((m) => m.identitaet === k.identitaet));
    geladen = true;
  }
  void laden();

  const vorhanden = $derived(gruppe?.mitglieder.length ?? 1);
  const frei = $derived(MAX_MITGLIEDER - vorhanden);
  const sichtbar = $derived(
    kontakte.filter((k) => k.name.toLocaleLowerCase("de").includes(suche.trim().toLocaleLowerCase("de"))),
  );

  function umschalten(k: Kontakt) {
    gewaehlt = gewaehlt.includes(k.gruppe) ? gewaehlt.filter((g) => g !== k.gruppe) : [...gewaehlt, k.gruppe];
  }

  async function absenden() {
    fehler = "";
    const auswahl = kontakte.filter((k) => gewaehlt.includes(k.gruppe));
    if (!auswahl.length) {
      fehler = "Wähle mindestens einen Kontakt aus.";
      return;
    }
    if (auswahl.length > frei) {
      fehler = `Eine Gruppe hat höchstens ${MAX_MITGLIEDER} Mitglieder.`;
      return;
    }
    laeuft = true;
    try {
      if (gruppe) {
        await konto.nachrichten.mitgliederHinzufuegen(gruppe.gruppe, auswahl);
        fertig(gruppe.gruppe);
      } else {
        const e = await konto.nachrichten.gruppeAnlegen(name, auswahl);
        fertig(e.gruppe);
      }
    } catch (e) {
      fehler = e instanceof Error ? e.message : "Das hat nicht geklappt.";
    } finally {
      laeuft = false;
    }
  }
</script>

<section class="gruppeneu" aria-labelledby="gruppeneu-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="gruppeneu-titel">{gruppe ? "Mitglieder hinzufügen" : "Neue Gruppe"}</h1>
  <form class="karte formular" onsubmit={(e) => { e.preventDefault(); void absenden(); }}>
    {#if !gruppe}
      <div class="feld">
        <label for="gruppe-name">Gruppenname</label>
        <input id="gruppe-name" type="text" maxlength={MAX_GRUPPENNAME} autocomplete="off" bind:value={name} required />
      </div>
    {/if}
    <fieldset class="auswahl">
      <legend>Kontakte auswählen <span class="leise">({gewaehlt.length} gewählt, höchstens {frei})</span></legend>
      {#if kontakte.length > 6}
        <div class="feld">
          <label class="unsichtbar" for="gruppe-suche">Kontakte durchsuchen</label>
          <input id="gruppe-suche" type="search" placeholder="Kontakte durchsuchen" bind:value={suche} />
        </div>
      {/if}
      {#if !geladen}<Skelett text="Kontakte werden geladen" anzahl={3} />{/if}
      <ul class="liste" hidden={!geladen}>
        {#each sichtbar as k (k.gruppe)}
          <li>
            <label class="wahl">
              <input type="checkbox" checked={gewaehlt.includes(k.gruppe)} onchange={() => umschalten(k)} disabled={k.zustand === "schluessel_geaendert"} />
              <span class="name">{k.name}</span>
              {#if k.zustand === "schluessel_geaendert"}<span class="marke schluessel_geaendert">Schlüssel geändert</span>{/if}
            </label>
          </li>
        {:else}
          <li class="leer">{kontakte.length ? "Kein Kontakt passt zur Suche." : gruppe ? "Alle deine Kontakte sind schon in der Gruppe." : "Noch keine Kontakte. Füge zuerst unter „Kontakte“ jemanden hinzu."}</li>
        {/each}
      </ul>
    </fieldset>
    <p class="info">Alle Mitglieder sehen die Benutzernamen der anderen. Wer nicht in deinen Kontakten ist, erscheint dort als „Gruppenmitglied“.</p>
    <div class="zeile">
      <button class="knopf" type="submit" disabled={laeuft || !gewaehlt.length}>
        {laeuft ? "Bitte warten …" : gruppe ? "Hinzufügen" : "Gruppe erstellen"}
      </button>
    </div>
    {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
  </form>
</section>

<style>
  .gruppeneu { display: grid; gap: .75rem; max-width: 40rem; }
  .gruppeneu h1 { margin: 0; }
  .auswahl { border: 0; margin: 0; padding: 0; display: grid; gap: .5rem; min-width: 0; }
  .auswahl legend { font-weight: 600; margin-bottom: .5rem; padding: 0; }
  .leise { color: var(--leise); font-weight: 400; }
  .liste { list-style: none; margin: 0; padding: 0; display: grid; gap: .4rem; }
  .wahl {
    display: flex; align-items: center; gap: .75rem; min-height: 48px; padding: .5rem .75rem; cursor: pointer;
    border: 1px solid var(--rand); border-radius: var(--radius); background: var(--fl);
  }
  .wahl:hover { border-color: var(--rand-hover); }
  .wahl input { width: 1.2rem; height: 1.2rem; flex-shrink: 0; accent-color: var(--akzent); }
  .name { flex: 1; min-width: 0; font-weight: 600; overflow-wrap: anywhere; }
  .leer { color: var(--leise); }
  .unsichtbar {
    position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap;
  }
</style>
