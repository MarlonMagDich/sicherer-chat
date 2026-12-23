<script lang="ts">
  // Settings card „Entsperren mit Passkey“ (AE-23): set up (needs the passphrase once) or remove.
  import type { Konto } from "../lib/konto";

  let { konto }: { konto: Konto } = $props();

  let moeglich = $state(false);
  let eingerichtet = $state(false);
  let offen = $state(false);
  let passphrase = $state("");
  let laeuft = $state(false);
  let meldung = $state("");
  let ok = $state(false);

  $effect(() => {
    void (async () => {
      eingerichtet = await konto.tresor.passkeyEingerichtet();
      moeglich = eingerichtet || (await konto.p.passkey?.verfuegbar()) === true;
    })().catch(() => undefined);
  });

  async function einrichten(e: SubmitEvent) {
    e.preventDefault();
    if (!passphrase || laeuft) return;
    laeuft = true;
    meldung = "";
    ok = false;
    try {
      const r = await konto.tresor.passkeyEinrichten(passphrase);
      if (r === "ok") {
        ok = eingerichtet = true;
        offen = false;
        passphrase = "";
        meldung = "Passkey eingerichtet. Beim nächsten Start wirst du direkt danach gefragt.";
      } else if (r === "falsche_passphrase") {
        meldung = "Die Passphrase stimmt nicht.";
      } else {
        meldung = "Dein Gerät oder Browser unterstützt das Entsperren mit Passkey nicht.";
      }
    } catch (f) {
      meldung =
        f instanceof DOMException && f.name === "NotAllowedError"
          ? "Abgebrochen. Es wurde nichts geändert."
          : "Der Passkey konnte nicht eingerichtet werden.";
    } finally {
      laeuft = false;
    }
  }

  async function entfernen() {
    await konto.tresor.passkeyEntfernen();
    eingerichtet = ok = false;
    meldung = "Passkey entfernt. Den Eintrag in deinem Passwortmanager kannst du dort löschen.";
  }
</script>

{#if moeglich}
  <div class="karte" data-test="passkey">
    <h3>Entsperren mit Passkey</h3>
    <p>
      Öffne den Chat auf diesem Gerät mit Gesicht, Fingerabdruck oder Geräte-PIN. Deine Passphrase gilt weiter; ohne sie
      lässt sich nichts wiederherstellen.
    </p>
    {#if eingerichtet}
      <div class="zeile abstand">
        <button class="knopf zweit" type="button" onclick={entfernen}>Passkey entfernen</button>
      </div>
    {:else if offen}
      <form class="formular abstand" onsubmit={einrichten}>
        <div class="feld">
          <label for="passkey-pass">Zur Bestätigung deine Passphrase</label>
          <input id="passkey-pass" type="password" bind:value={passphrase} autocomplete="current-password" />
        </div>
        <div class="zeile">
          <button class="knopf" type="submit" disabled={!passphrase || laeuft}>{laeuft ? "Wird eingerichtet …" : "Einrichten"}</button>
          <button class="knopf zweit" type="button" onclick={() => { offen = false; passphrase = ""; }}>Abbrechen</button>
        </div>
      </form>
    {:else}
      <div class="zeile abstand">
        <button class="knopf zweit" type="button" onclick={() => { offen = true; meldung = ""; }}>Passkey einrichten</button>
      </div>
    {/if}
    {#if meldung}<p class="info" class:gut={ok} role="status">{meldung}</p>{/if}
  </div>
{/if}

<style>
  .abstand { margin-top: .9rem; }
</style>
