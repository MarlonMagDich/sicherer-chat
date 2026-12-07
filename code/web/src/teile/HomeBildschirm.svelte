<script lang="ts">
  // Home-screen guide (BA-16 T04): shown before the account exists when notifications are wanted
  // and the web app does not run from the home screen yet.
  import type { System } from "../lib/geraet";

  interface Props {
    system: System;
    einladung?: string;
    weiter: () => void;
  }
  let { system, einladung = "", weiter }: Props = $props();

  let kopiert = $state(false);
  let kopierFehler = $state(false);

  async function codeKopieren() {
    try {
      await navigator.clipboard.writeText(einladung);
      kopiert = true;
      kopierFehler = false;
    } catch {
      kopierFehler = true;
    }
  }
</script>

<div class="karte schritt">
  <h2>Zum Home-Bildschirm hinzufügen</h2>
  {#if system === "ios"}
    <p>Auf dem iPhone kommen Benachrichtigungen nur an, wenn du den Chat vom Home-Bildschirm öffnest. Ein Konto, das du
      hier in Safari erstellst, ist dort <strong>nicht</strong> vorhanden – erstelle es deshalb direkt dort.</p>
    <ol>
      <li>Tippe unten auf <strong>Teilen</strong> (Quadrat mit Pfeil nach oben).</li>
      <li>Wähle <strong>„Zum Home-Bildschirm“</strong> und tippe auf <strong>Hinzufügen</strong>.</li>
      <li>Öffne „Sicherer Chat“ vom Home-Bildschirm und erstelle dort dein Konto.</li>
    </ol>
  {:else}
    <p>Als App auf dem Startbildschirm öffnet sich der Chat mit einem Tipp, und Benachrichtigungen kommen zuverlässig an.</p>
    <ol>
      <li>Tippe oben rechts auf das <strong>Menü</strong> (drei Punkte).</li>
      <li>Wähle <strong>„App installieren“</strong> oder <strong>„Zum Startbildschirm hinzufügen“</strong>.</li>
      <li>Öffne „Sicherer Chat“ danach vom Startbildschirm.</li>
    </ol>
  {/if}
  {#if einladung}
    <p>Die App startet ohne deinen Einladungslink. Kopiere den Code jetzt und füge ihn dort wieder ein.</p>
    <div class="zeile">
      <button class="knopf zweit" type="button" onclick={codeKopieren}>Einladungscode kopieren</button>
      {#if kopiert}<span class="gut" role="status">Code kopiert</span>{/if}
    </div>
    {#if kopierFehler}<p class="fehlertext" role="alert">Kopieren nicht möglich. Bitte den Code notieren: {einladung}</p>{/if}
  {/if}
  <div class="zeile aktionen">
    <button class="knopf zweit" type="button" onclick={weiter}>
      {system === "ios" ? "Trotzdem hier weiter" : "Weiter"}
    </button>
  </div>
</div>

<style>
  h2 { margin: 0 0 .5rem; font-size: 1.15rem; text-transform: none; letter-spacing: 0; }
  .schritt { margin-bottom: 1rem; }
  ol { margin: .75rem 0; padding-left: 1.3rem; }
  li { margin: .35rem 0; }
  .aktionen { margin-top: 1rem; }
  .gut { color: var(--gut, inherit); }
</style>
