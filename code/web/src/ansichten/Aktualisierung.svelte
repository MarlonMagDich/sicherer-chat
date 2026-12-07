<script lang="ts">
  // Update notice (BA-10): the service worker verifies and stages a new version; it is only
  // activated when the user confirms here. A refused update (bad signature, file hashes, older
  // version) is shown as a warning; the pinned version keeps running.
  import { onMount } from "svelte";
  import { aktivieren, pruefen, stand, swAktiv, type Pruefung } from "../lib/aktualisierung";

  const ABSTAND_MS = 30 * 60 * 1000;

  let pruefung = $state<Pruefung | undefined>();
  let aktiv = $state<string | undefined>();
  let ungeprueft = $state(false);
  let spaeter = $state(false);
  let laeuft = $state(false);

  const WARNUNG: Record<string, string> = {
    signatur: "Der Server bietet eine Version an, deren Signatur nicht stimmt.",
    hash: "Der Server bietet Dateien an, die nicht zur signierten Version passen.",
    format: "Der Server bietet eine ungültige Versionsbeschreibung an.",
    rueckschritt: "Der Server bietet eine ältere Version an.",
  };

  async function holen() {
    try {
      const s = await stand();
      aktiv = s.aktiv;
      ungeprueft = !s.aktiv;
      const p = await pruefen();
      // Nothing pinned yet (first check failed): the worker pins now if it can (PC-06). This page
      // itself came unchecked from the network, so the warning stays until the next load.
      if (!s.aktiv) return;
      if (p.stand !== "bereit" || pruefung?.stand !== "bereit" || p.version !== pruefung.version) {
        spaeter = false;
      }
      pruefung = p;
    } catch {
      // No service worker reachable: nothing to show.
    }
  }

  async function jetzt() {
    laeuft = true;
    try {
      if (!(await aktivieren())) await holen();
    } finally {
      laeuft = false;
    }
  }

  onMount(() => {
    if (!swAktiv()) return;
    void holen();
    const takt = setInterval(() => void holen(), ABSTAND_MS);
    const sichtbar = () => {
      if (document.visibilityState === "visible") void holen();
    };
    document.addEventListener("visibilitychange", sichtbar);
    return () => {
      clearInterval(takt);
      document.removeEventListener("visibilitychange", sichtbar);
    };
  });
</script>

<div class="rahmen">
{#if pruefung?.stand === "bereit" && !spaeter}
  <section class="aktualisierung karte" aria-live="polite" aria-labelledby="aktualisierung-titel">
    <h2 id="aktualisierung-titel">Neue Version {pruefung.version} verfügbar – Signatur geprüft</h2>
    {#if pruefung.notizen.length}
      <ul class="notizen">
        {#each pruefung.notizen as notiz (notiz)}<li>{notiz}</li>{/each}
      </ul>
    {/if}
    <div class="aktionen">
      <button class="knopf" type="button" disabled={laeuft} onclick={jetzt}>Jetzt aktualisieren</button>
      <button class="knopf zweit" type="button" onclick={() => (spaeter = true)}>Später</button>
    </div>
  </section>
{:else if pruefung?.stand === "abgelehnt"}
  <section class="aktualisierung karte warnung" role="alert">
    <h2>Aktualisierung abgelehnt</h2>
    <p>
      {WARNUNG[pruefung.grund]} Sie wird nicht installiert{aktiv ? `; du nutzt weiter die geprüfte Version ${aktiv}` : ""}.
    </p>
  </section>
{:else if ungeprueft}
  <section class="aktualisierung karte warnung" role="alert">
    <h2>App-Version nicht geprüft</h2>
    <p>Die Signatur dieser App-Version konnte nicht geprüft werden. Lade die Seite neu; bleibt der Hinweis, nutze die App vorerst nicht.</p>
  </section>
{/if}
</div>

<style>
  /* Same column as the page content (App.svelte .inhalt/.start). */
  .rahmen {
    width: 100%; max-width: var(--breite); margin: 0 auto;
    padding-left: max(1rem, env(safe-area-inset-left));
    padding-right: max(1rem, env(safe-area-inset-right));
  }
  .rahmen:empty { display: none; }
  .aktualisierung { margin-top: 1rem; }
  h2 {
    margin: 0; font-size: 1.1rem; font-weight: 700; letter-spacing: -.01em;
    text-transform: none; color: var(--text);
  }
  .notizen { margin: .5rem 0 0; padding-left: 1.2rem; color: var(--leise); }
  .aktionen { display: flex; flex-wrap: wrap; gap: .5rem; margin-top: .9rem; }
  .warnung { border-color: var(--gefahr); }
  .warnung h2 { color: var(--gefahr); }
  @media (min-width: 64rem) {
    .rahmen { max-width: var(--breite-weit); }
  }
</style>
