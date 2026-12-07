<script lang="ts">
  import { linkHerkunft } from "../lib/herkunft";
  // Contact invite code (R-03): valid 24 hours, single use. Share code or link; whoever
  // redeems it becomes a contact on both sides automatically (unverified).
  import type { Konto } from "../lib/konto";
  import QrCode from "../teile/QrCode.svelte";

  interface Props {
    konto: Konto;
    zurueck: () => void;
    /** Code from a `#kontakt=…` link. */
    vorgabe?: string;
  }
  let { konto, zurueck, vorgabe = "" }: Props = $props();

  const fehlerText = (f: unknown, sonst: string) => (f instanceof Error && f.name !== "Error" ? f.message : sonst);

  // ---- create
  let code = $state("");
  let erstellt = $state(0);
  let erstelltLaeuft = $state(false);
  let erstelltFehler = $state("");
  let kopiert = $state("");
  const link = $derived(code ? `${linkHerkunft()}/#kontakt=${encodeURIComponent(code)}` : "");
  const teilbar = typeof navigator !== "undefined" && typeof navigator.share === "function";

  async function erstellen() {
    erstelltLaeuft = true;
    erstelltFehler = "";
    kopiert = "";
    try {
      code = await konto.beziehungen.codeErstellen();
      erstellt = Date.now();
    } catch (f) {
      erstelltFehler = fehlerText(f, "Der Code konnte nicht erstellt werden.");
    } finally {
      erstelltLaeuft = false;
    }
  }

  async function kopieren(text: string, was: string) {
    try {
      await navigator.clipboard.writeText(text);
      kopiert = was;
    } catch {
      erstelltFehler = "Kopieren nicht möglich. Bitte markieren und kopieren.";
    }
  }

  async function teilen() {
    await navigator.share({ title: "Sicherer Chat", text: `Mein Kontaktcode: ${code}`, url: link }).catch(() => undefined);
  }

  // ---- redeem
  // svelte-ignore state_referenced_locally
  let eingabe = $state(vorgabe);
  let einloesenLaeuft = $state(false);
  let einloesenFehler = $state("");
  let hinzugefuegt = $state("");

  async function einloesen(e: SubmitEvent) {
    e.preventDefault();
    if (!eingabe.trim()) return;
    einloesenLaeuft = true;
    einloesenFehler = "";
    hinzugefuegt = "";
    try {
      const k = await konto.beziehungen.codeEinloesen(eingabe);
      hinzugefuegt = k.name;
      eingabe = "";
      konto.ereignisse.dispatchEvent(new Event("kontakte"));
    } catch (f) {
      einloesenFehler = fehlerText(f, "Der Code konnte nicht eingelöst werden.");
    } finally {
      einloesenLaeuft = false;
    }
  }

  const bis = $derived(
    new Date(erstellt + 24 * 3600_000).toLocaleString("de-DE", { weekday: "short", hour: "2-digit", minute: "2-digit" }),
  );
</script>

<section class="kontakt-code" aria-labelledby="code-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="code-titel">Per Einladungscode</h1>
  <p class="leise">Ein Kontaktcode gilt 24 Stunden und nur einmal. Wer ihn einlöst, wird auf beiden Seiten als Kontakt eingetragen.</p>

  <div class="karte">
    <h3>Code einlösen</h3>
    <form class="formular abstand" onsubmit={einloesen}>
      <div class="feld">
        <label for="kontaktcode">Kontaktcode</label>
        <input id="kontaktcode" bind:value={eingabe} autocomplete="off" autocapitalize="none" spellcheck="false"
          placeholder="xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx" aria-invalid={einloesenFehler ? "true" : undefined} />
      </div>
      <div class="zeile">
        <button class="knopf" type="submit" disabled={einloesenLaeuft || !eingabe.trim()}>
          {einloesenLaeuft ? "Wird eingelöst …" : "Einlösen"}
        </button>
      </div>
    </form>
    {#if einloesenFehler}<p class="fehlertext" role="alert">{einloesenFehler}</p>{/if}
    {#if hinzugefuegt}<p class="info gut" role="status">{hinzugefuegt} ist jetzt dein Kontakt.</p>{/if}
  </div>

  <div class="karte">
    <h3>Eigenen Code erstellen</h3>
    <p>Schick den Code oder Link an die Person, die du hinzufügen möchtest.</p>
    <div class="zeile abstand">
      <button class="knopf" class:zweit={code !== ""} type="button" onclick={erstellen} disabled={erstelltLaeuft}>
        {erstelltLaeuft ? "Wird erstellt …" : code ? "Neuen Code erstellen" : "Code erstellen"}
      </button>
    </div>
    {#if erstelltFehler}<p class="fehlertext" role="alert">{erstelltFehler}</p>{/if}
    {#if code}
      <div class="einladung">
        <QrCode text={link} beschriftung="QR-Code des Kontakt-Links" />
        <div>
          <p class="code" aria-label="Kontaktcode">{code}</p>
          <p>Gültig bis {bis} Uhr.</p>
          <div class="zeile">
            <button class="knopf zweit" type="button" onclick={() => kopieren(code, "Code")}>Code kopieren</button>
            <button class="knopf zweit" type="button" onclick={() => kopieren(link, "Link")}>Link kopieren</button>
            {#if teilbar}<button class="knopf zweit" type="button" onclick={teilen}>Teilen</button>{/if}
          </div>
          <span class="info gut" role="status">{kopiert ? `${kopiert} kopiert.` : ""}</span>
        </div>
      </div>
    {/if}
  </div>
</section>

<style>
  .kontakt-code { display: grid; gap: .75rem; max-width: 40rem; }
  .kontakt-code h1 { margin: .25rem 0 0; }
  .leise { color: var(--leise); margin: 0; }
  .abstand { margin-top: .9rem; }
  .einladung { display: grid; gap: 1rem; margin-top: 1rem; align-items: start; }
  .code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 1.05rem; overflow-wrap: anywhere;
    color: var(--text) !important; letter-spacing: .04em; user-select: all; margin-bottom: .5rem !important;
  }
  @media (min-width: 40rem) {
    .einladung { grid-template-columns: 15rem minmax(0, 1fr); }
  }
</style>
