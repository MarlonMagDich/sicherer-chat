<script lang="ts">
  import { onMount } from "svelte";
  import type { Konto } from "../lib/konto";

  interface Props {
    konto: Konto;
    entsperrt: () => void;
    zurueckgesetzt: () => void;
    /** App start: ask for the passkey right away (not after locking, that would undo it). */
    sofort?: boolean;
  }
  let { konto, entsperrt, zurueckgesetzt, sofort = false }: Props = $props();

  let passphrase = $state("");
  let laeuft = $state(false);
  let fehler = $state("");
  let zuruecksetzen = $state(false);
  let feld: HTMLInputElement | undefined = $state();

  $effect(() => feld?.focus());

  // ---- passkey (AE-23)
  let passkey = $state(false);
  let passkeyLaeuft = $state(false);
  let abbruch: AbortController | undefined;
  onMount(() => {
    void konto.tresor.passkeyEingerichtet().then((da) => {
      passkey = da;
      if (da && sofort) void mitPasskey(true);
    }, () => undefined);
    return () => abbruch?.abort();
  });

  async function mitPasskey(vonSelbst = false) {
    if (passkeyLaeuft || laeuft) return;
    const a = (abbruch = new AbortController());
    passkeyLaeuft = true;
    fehler = "";
    try {
      if (await konto.entsperrenMitPasskey(a.signal)) entsperrt();
      else if (!a.signal.aborted) fehler = "Der Passkey passt nicht zu diesem Gerät. Bitte nutze deine Passphrase.";
    } catch (e) {
      // Cancelled, or the browser wants a tap first: the button and the passphrase remain.
      const abgelehnt = e instanceof DOMException && (e.name === "NotAllowedError" || e.name === "AbortError");
      if (!a.signal.aborted && !(vonSelbst && abgelehnt)) {
        fehler = abgelehnt ? "Abgebrochen. Du kannst auch deine Passphrase eingeben." : "Entsperren nicht möglich. Bitte erneut versuchen.";
      }
    } finally {
      passkeyLaeuft = false;
    }
  }

  async function absenden(e: SubmitEvent) {
    e.preventDefault();
    if (!passphrase || laeuft) return;
    abbruch?.abort();
    laeuft = true;
    fehler = "";
    try {
      if (await konto.entsperren(passphrase)) {
        passphrase = "";
        entsperrt();
      } else {
        fehler = "Falsche Passphrase.";
        feld?.select();
      }
    } catch {
      fehler = "Entsperren nicht möglich. Bitte erneut versuchen.";
    } finally {
      laeuft = false;
    }
  }

  async function lokalLoeschen() {
    laeuft = true;
    try {
      await konto.tresor.loeschen();
      zurueckgesetzt();
    } finally {
      laeuft = false;
    }
  }
</script>

<section class="entsperren" aria-labelledby="ent-titel">
  <h1 id="ent-titel">Gesperrt</h1>
  <p class="einleitung">Deine Chats sind auf diesem Gerät verschlüsselt. {passkey ? "Öffne sie mit deinem Passkey oder deiner Passphrase." : "Gib deine Passphrase ein, um sie zu öffnen."}</p>

  {#if passkey}
    <div class="zeile passkey">
      <button class="knopf" type="button" onclick={() => mitPasskey()} disabled={passkeyLaeuft || laeuft}>
        {passkeyLaeuft ? "Warte auf Passkey …" : "Mit Passkey entsperren"}
      </button>
    </div>
  {/if}

  <form class="formular" onsubmit={absenden}>
    <div class="feld">
      <label for="ent-pass">Passphrase</label>
      <input id="ent-pass" type="password" bind:this={feld} bind:value={passphrase} autocomplete="current-password"
        aria-invalid={fehler !== ""} aria-describedby="ent-fehler" />
      <p id="ent-fehler" class="fehlertext" role="alert">{fehler}</p>
    </div>
    <div class="zeile">
      <button class="knopf" class:zweit={passkey} type="submit" disabled={!passphrase || laeuft}>
        {laeuft ? "Wird entsperrt …" : "Entsperren"}
      </button>
    </div>
  </form>

  <div class="vergessen">
    {#if !zuruecksetzen}
      <button class="link" type="button" onclick={() => (zuruecksetzen = true)}>Passphrase vergessen?</button>
    {:else}
      <div class="warnung" role="alertdialog" aria-labelledby="zr-titel">
        <p id="zr-titel"><strong>Ohne Passphrase lässt sich nichts wiederherstellen.</strong></p>
        <p>Du kannst die Daten auf diesem Gerät löschen und ein neues Konto erstellen. Deine Chats und Kontakte sind dann weg.</p>
        <div class="zeile">
          <button class="knopf gefahr" type="button" onclick={lokalLoeschen} disabled={laeuft}>Daten auf diesem Gerät löschen</button>
          <button class="knopf zweit" type="button" onclick={() => (zuruecksetzen = false)}>Abbrechen</button>
        </div>
      </div>
    {/if}
  </div>
</section>

<style>
  .entsperren { max-width: 28rem; }
  .einleitung { color: var(--leise); margin: 0 0 1.25rem; }
  .passkey { margin-bottom: 1.25rem; }
  .fehlertext { min-height: 1.5em; }
  .vergessen { margin-top: 2rem; }
  .warnung p { margin: 0 0 .5rem; }
  .link {
    font: inherit; background: none; border: 0; padding: .5rem 0; min-height: 44px;
    color: var(--leise); text-decoration: underline; text-underline-offset: .18em; cursor: pointer;
  }
  .link:hover { color: var(--text); }
</style>
