<script lang="ts">
  // Add by exact username (R-03): sends a contact request; there is no search or listing.
  import type { Konto } from "../lib/konto";

  interface Props {
    konto: Konto;
    zurueck: () => void;
  }
  let { konto, zurueck }: Props = $props();

  let name = $state("");
  let laeuft = $state(false);
  let fehler = $state("");
  let gesendet = $state("");

  async function senden(e: SubmitEvent) {
    e.preventDefault();
    const n = name.trim().toLowerCase();
    if (!n) return;
    laeuft = true;
    fehler = "";
    gesendet = "";
    try {
      await konto.beziehungen.aufbauen(n, "name");
      gesendet = n;
      name = "";
      konto.ereignisse.dispatchEvent(new Event("kontakte"));
    } catch (f) {
      fehler = f instanceof Error && f.name !== "Error" ? f.message : "Die Anfrage konnte nicht gesendet werden.";
    } finally {
      laeuft = false;
    }
  }
</script>

<section class="kontakt-name" aria-labelledby="name-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="name-titel">Per Benutzername</h1>
  <p class="leise">Gib den genauen Benutzernamen ein. Es gibt keine Suche – dein Kontakt bekommt eine Anfrage und kann sie annehmen oder ablehnen.</p>
  <div class="karte">
    <form class="formular" onsubmit={senden}>
      <div class="feld">
        <label for="kontakt-name">Benutzername</label>
        <input id="kontakt-name" bind:value={name} autocomplete="off" autocapitalize="none" spellcheck="false"
          maxlength="32" required aria-invalid={fehler ? "true" : undefined} />
      </div>
      <div class="zeile">
        <button class="knopf" type="submit" disabled={laeuft || !name.trim()}>{laeuft ? "Wird gesendet …" : "Anfrage senden"}</button>
      </div>
    </form>
    {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
    {#if gesendet}
      <p class="info gut" role="status">Anfrage an {gesendet} gesendet. {gesendet} steht schon in deinen Kontakten (unverifiziert).</p>
    {/if}
  </div>
</section>

<style>
  .kontakt-name { display: grid; gap: .75rem; max-width: 40rem; }
  .kontakt-name h1 { margin: .25rem 0 0; }
  .leise { color: var(--leise); margin: 0; }
</style>
