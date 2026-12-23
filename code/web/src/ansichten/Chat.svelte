<script lang="ts">
  // One chat (R-05, R-13): bubbles, date separators, multiline input, delivery state of own
  // messages. Links are shown as plain anchors (`rel="noopener noreferrer"`), never fetched.
  import { tick } from "svelte";
  import type { Konto } from "../lib/konto";
  import type { Kontakt } from "../lib/kontakte";
  import { textTeile } from "../lib/links";
  import { groessePruefen, istBild, vorschauErstellen } from "../lib/dateien";
  import Anhang from "../teile/Anhang.svelte";
  import { absenderAnzeige, type Gruppeneintrag } from "../lib/gruppenliste";
  import type { Tippender } from "../lib/tippen";
  import { MAX_TEXT, type Chat, type Nachricht } from "../lib/nachrichten";
  import Haken from "../teile/Haken.svelte";
  import Quittungen from "../teile/Quittungen.svelte";
  import Skelett from "../teile/Skelett.svelte";
  import {
    dauerText,
    loeschzeit,
    NACH_ANSEHEN_WAHL,
    regelText,
    restText,
    UNGESEHEN_WAHL,
    type Regel,
  } from "../lib/selbstloeschen";

  interface Props {
    konto: Konto;
    gruppe: string;
    zurueck: () => void;
    /** Groups: opens the group info. */
    gruppeOeffnen?: () => void;
  }
  let { konto, gruppe, zurueck, gruppeOeffnen }: Props = $props();

  let kontakt: Kontakt | undefined = $state();
  let eintrag: Gruppeneintrag | undefined = $state();
  let kontakte: Kontakt[] = $state([]);
  let chat: Chat | undefined = $state();
  let nachrichten: Nachricht[] = $state([]);
  let entwurf = $state("");
  let fehler = $state("");
  let verlauf: HTMLElement | undefined = $state();
  /** Keep the newest message in view when the history area shrinks (e.g. the rule form opens). */
  let amEnde = true;
  $effect(() => {
    const v = verlauf;
    if (!v) return;
    const ro = new ResizeObserver(() => {
      if (amEnde) v.scrollTop = v.scrollHeight;
    });
    ro.observe(v);
    return () => ro.disconnect();
  });
  const pausiert = $derived(kontakt?.zustand === "schluessel_geaendert" || !!eintrag?.verlassen || !!chat?.gestoert);
  let regel: Regel | undefined = $state();
  let eigeneRegel = $state(false);
  let jetzt = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (jetzt = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  /** Own messages read by everyone required (AE-23). */
  let gelesene: Set<string> = $state.raw(new Set());
  let quittungenAn = $state(true);
  let quittungenOffen = $state(false);

  async function laden() {
    kontakt = await konto.kontakte.zuGruppe(gruppe);
    eintrag = kontakt ? undefined : await konto.gruppen.zuGruppe(gruppe);
    if (eintrag) kontakte = await konto.kontakte.alle();
    chat = await konto.nachrichten.chat(gruppe);
    const unten = !verlauf || verlauf.scrollHeight - verlauf.scrollTop - verlauf.clientHeight < 80;
    gelesene = await konto.nachrichten.gelesene(gruppe);
    quittungenAn = (await konto.nachrichten.quittungen(gruppe)).an;
    nachrichten = [...chat.nachrichten];
    regel = konto.nachrichten.regel(chat);
    eigeneRegel = !!chat.regel?.regel;
    jetzt = Date.now();
    if (document.visibilityState === "visible" && nachrichten.some((n) => n.angesehen === undefined || (!n.eigen && !n.gemeldet))) {
      void konto.nachrichten.ansehen(gruppe);
    }
    if (unten) {
      await tick();
      verlauf?.scrollTo({ top: verlauf.scrollHeight });
    }
  }
  void laden().then(() => konto.nachrichten.abholen(gruppe).catch(() => undefined));
  $effect(() => {
    const beiChat = (e: Event) => {
      if ((e as CustomEvent<string>).detail === gruppe) void laden();
    };
    const neu = () => void laden();
    konto.nachrichten.ereignisse.addEventListener("chat", beiChat);
    konto.ereignisse.addEventListener("kontakte", neu);
    document.addEventListener("visibilitychange", neu);
    return () => {
      konto.nachrichten.ereignisse.removeEventListener("chat", beiChat);
      konto.ereignisse.removeEventListener("kontakte", neu);
      document.removeEventListener("visibilitychange", neu);
    };
  });

  // ---- typing indicator (AE-23)
  let tippende: Tippender[] = $state([]);
  const tipptText = $derived.by(() => {
    if (!tippende.length) return "";
    if (kontakt) return "tippt…";
    if (tippende.length > 2) return `${tippende.length} Mitglieder tippen…`;
    // Same naming as the bubbles: only a known account gets the contact's name (PC-01).
    const namen = tippende.map((t) => absenderAnzeige({ absender: t.name, absenderIdentitaet: t.wer }, kontakte).name);
    return namen.length === 1 ? `${namen[0]} tippt…` : `${namen.join(" und ")} tippen…`;
  });
  $effect(() => {
    const beiTippen = (e: Event) => {
      if ((e as CustomEvent<string>).detail === gruppe) tippende = konto.nachrichten.tippende(gruppe);
    };
    tippende = konto.nachrichten.tippende(gruppe);
    konto.nachrichten.ereignisse.addEventListener("tippen", beiTippen);
    return () => {
      konto.nachrichten.ereignisse.removeEventListener("tippen", beiTippen);
      konto.nachrichten.tippen(gruppe, false);
    };
  });

  let dateiFeld: HTMLInputElement | undefined = $state();
  async function dateiGewaehlt() {
    const f = dateiFeld?.files?.[0];
    if (dateiFeld) dateiFeld.value = "";
    if (!f || pausiert || chat?.beendet) return;
    fehler = "";
    try {
      groessePruefen(f.size);
      const vorschau = istBild(f.type) ? await vorschauErstellen(f) : undefined;
      await konto.nachrichten.dateiEinreihen(gruppe, {
        name: f.name,
        typ: f.type,
        inhalt: new Uint8Array(await f.arrayBuffer()),
        vorschau,
      });
      await tick();
      verlauf?.scrollTo({ top: verlauf.scrollHeight });
    } catch (e) {
      fehler = e instanceof Error ? e.message : "Die Datei konnte nicht gesendet werden.";
    }
  }

  async function senden() {
    fehler = "";
    const text = entwurf;
    if (!text.trim() || pausiert || chat?.beendet) return;
    entwurf = "";
    konto.nachrichten.tippen(gruppe, false);
    try {
      // Shown at once, sent in the background (AE-23): the next one can be written right away.
      await konto.nachrichten.einreihen(gruppe, text);
      await tick();
      verlauf?.scrollTo({ top: verlauf.scrollHeight });
    } catch (e) {
      entwurf = text;
      fehler = e instanceof Error ? e.message : "Die Nachricht konnte nicht gesendet werden.";
    }
  }

  /** Refused for good, or still waiting in a chat that can no longer send. */
  const nichtGesendet = (n: Nachricht) =>
    n.zustand === "wird_gesendet" && (!!n.fehler || !!chat?.beendet || !!chat?.gestoert);
  const unterwegs = (n: Nachricht) => n.zustand === "wird_gesendet" && !nichtGesendet(n) && !pausiert;

  function taste(e: KeyboardEvent) {
    // Desktop: Enter sends, Shift+Enter breaks the line. Touch: Enter breaks the line.
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && matchMedia("(pointer: fine)").matches) {
      e.preventDefault();
      void senden();
    }
  }

  let bestaetigenFehler = $state("");
  async function bestaetigen() {
    bestaetigenFehler = "";
    try {
      kontakt = await konto.schluesselBestaetigen(gruppe);
      void konto.nachrichten.ausgang(gruppe).catch(() => undefined);
    } catch {
      bestaetigenFehler = "Das hat nicht geklappt.";
    }
  }

  // ---- per-chat self-destruct rule (both sides)
  let regelOffen = $state(false);
  let wahlAnsehen = $state(0);
  let wahlUngesehen = $state(0);
  let regelFehler = $state("");
  function regelOeffnen() {
    wahlAnsehen = regel?.nachAnsehen ?? NACH_ANSEHEN_WAHL[2]!;
    wahlUngesehen = regel?.ungesehen ?? UNGESEHEN_WAHL[2]!;
    regelFehler = "";
    regelOffen = true;
  }
  async function regelSpeichern(neu: Regel | null) {
    regelFehler = "";
    try {
      await konto.nachrichten.regelSetzen(gruppe, neu);
      regelOffen = false;
      await laden();
    } catch {
      regelFehler = "Das hat nicht geklappt.";
    }
  }
  const wahl = (liste: number[], aktuell: number) => (liste.includes(aktuell) ? liste : [...liste, aktuell].sort((a, b) => a - b));

  function tag(ms: number): string {
    const d = new Date(ms);
    const heute = new Date();
    const gestern = new Date(heute);
    gestern.setDate(heute.getDate() - 1);
    if (d.toDateString() === heute.toDateString()) return "Heute";
    if (d.toDateString() === gestern.toDateString()) return "Gestern";
    return d.toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  }
  const uhrzeit = (ms: number) => new Date(ms).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
  const neuerTag = (i: number) =>
    i === 0 || new Date(nachrichten[i - 1]!.zeit).toDateString() !== new Date(nachrichten[i]!.zeit).toDateString();
</script>

<section class="chat" aria-labelledby="chat-titel">
  <div class="chatkopf">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
    <div class="titel">
      <h1 id="chat-titel">{kontakt?.name ?? eintrag?.name ?? ""}</h1>
      <p class="untertitel" class:tippt={tipptText} data-test="tippt">{tipptText || (eintrag ? `${eintrag.mitglieder.length} Mitglieder` : "")}</p>
      {#if regel}
        <button class="regel" type="button" onclick={regelOeffnen} aria-expanded={regelOffen}>
          Selbstlöschung: {regelText(regel)}{eigeneRegel ? "" : " (Standard)"}
        </button>
      {/if}
      {#if kontakt}
        <button class="regel" type="button" onclick={() => (quittungenOffen = !quittungenOffen)} aria-expanded={quittungenOffen}>
          Lesebestätigungen: {quittungenAn ? "an" : "aus"}
        </button>
      {/if}
    </div>
    {#if eintrag && gruppeOeffnen}
      <button class="knopf zweit klein info-knopf" type="button" onclick={gruppeOeffnen}>Gruppeninfo</button>
    {/if}
  </div>

  {#if regelOffen}
    <form class="karte formular" onsubmit={(e) => { e.preventDefault(); void regelSpeichern({ nachAnsehen: wahlAnsehen, ungesehen: wahlUngesehen }); }}>
      <h3>Selbstlöschung für diesen Chat</h3>
      <p>{eintrag ? "Gilt für alle Mitglieder und wird verschlüsselt an die Gruppe übertragen." : `Gilt für euch beide und wird verschlüsselt an ${kontakt?.name ?? "deinen Kontakt"} übertragen.`}</p>
      <div class="feld">
        <label for="regel-ansehen">Nach dem Lesen löschen nach</label>
        <select id="regel-ansehen" bind:value={wahlAnsehen}>
          {#each wahl(NACH_ANSEHEN_WAHL, wahlAnsehen) as w (w)}<option value={w}>{dauerText(w)}</option>{/each}
        </select>
      </div>
      <div class="feld">
        <label for="regel-ungesehen">Ungelesen löschen nach</label>
        <select id="regel-ungesehen" bind:value={wahlUngesehen}>
          {#each wahl(UNGESEHEN_WAHL, wahlUngesehen) as w (w)}<option value={w}>{dauerText(w)}</option>{/each}
        </select>
      </div>
      <div class="zeile">
        <button class="knopf" type="submit">Speichern</button>
        {#if eigeneRegel}
          <button class="knopf zweit" type="button" onclick={() => regelSpeichern(null)}>Standard verwenden</button>
        {/if}
        <button class="knopf zweit" type="button" onclick={() => (regelOffen = false)}>Abbrechen</button>
      </div>
      {#if regelFehler}<p class="fehlertext" role="alert">{regelFehler}</p>{/if}
    </form>
  {/if}

  {#if quittungenOffen && kontakt}
    <div class="karte formular">
      <Quittungen {konto} {gruppe} kontaktname={kontakt.name} />
      <div class="zeile">
        <button class="knopf zweit" type="button" onclick={() => (quittungenOffen = false)}>Schließen</button>
      </div>
    </div>
  {/if}

  {#if kontakt?.zustand === "schluessel_geaendert"}
    <div class="karte warnbanner" role="alert">
      <h3>Schlüssel geändert</h3>
      <p>Die Schlüssel von {kontakt.name} haben sich geändert. Der Chat ist pausiert, bis du die Änderung bestätigst. Vergleiche danach am besten die Sicherheitsnummer erneut.</p>
      <div class="zeile abstand">
        <button class="knopf" type="button" onclick={bestaetigen}>Bestätigen</button>
      </div>
      {#if bestaetigenFehler}<p class="fehlertext">{bestaetigenFehler}</p>{/if}
    </div>
  {/if}

  {#if chat?.gestoert && !chat.beendet}
    <div class="karte warnbanner" role="alert">
      <h3>{eintrag ? "Gruppe gestört" : "Chat gestört"}</h3>
      <p>
        {eintrag
          ? "Diese Gruppe ist gestört: Ein Mitglied hat einen ungültigen Schlüsselwechsel gesendet. Lege eine neue Gruppe ohne dieses Mitglied an."
          : "Dieser Chat ist gestört: Ein Gerät in diesem Chat hat einen ungültigen Schlüsselwechsel gesendet. Lösche den Kontakt und füge ihn neu hinzu, wenn du ihm weiter vertraust."}
      </p>
    </div>
  {/if}

  <div class="verlauf" bind:this={verlauf} onscroll={() => (amEnde = !!verlauf && verlauf.scrollHeight - verlauf.scrollTop - verlauf.clientHeight < 80)} onloadcapture={() => { if (amEnde && verlauf) verlauf.scrollTop = verlauf.scrollHeight; }} aria-live="polite" aria-label="Nachrichten">
    {#if !chat}
      <Skelett art="blasen" anzahl={6} text="Nachrichten werden geladen" />
    {:else if !nachrichten.length}
      <p class="leer">Noch keine Nachrichten. Schreib die erste.</p>
    {/if}
    {#each nachrichten as n, i (n.id)}
      {#if neuerTag(i)}<div class="datum" role="separator">{tag(n.zeit)}</div>{/if}
      <div class="blase" class:eigen={n.eigen} class:sendet={unterwegs(n)} data-zustand={n.zustand}>
        {#if eintrag && !n.eigen && n.absender}
          {@const a = absenderAnzeige(n, kontakte)}
          <span class="absender">{a.name}{#if a.marke}<span class="marke unverifiziert">{a.marke}</span>{/if}{#if a.warnung}<span class="marke schluessel_geaendert">{a.warnung}</span>{/if}</span>
        {/if}
        {#if n.datei}<Anhang {konto} {gruppe} {n} />{/if}
        {#if n.text}<p class="nachricht">{#each textTeile(n.text) as t, j (j)}{#if t.href}<a href={t.href} target="_blank" rel="noopener noreferrer" referrerpolicy="no-referrer">{t.text}</a>{:else}{t.text}{/if}{/each}</p>{/if}
        <span class="meta">
          {[uhrzeit(n.zeit), regel ? restText(loeschzeit(n, regel) - jetzt) : ""].filter(Boolean).join(" · ")}
          {#if nichtGesendet(n)}<strong>Nicht gesendet</strong>{:else if n.eigen && n.zustand}<Haken zustand={gelesene.has(n.id) && n.zustand !== "wird_gesendet" ? "gelesen" : n.zustand} />{/if}
        </span>
        {#if n.fehler && !chat?.beendet && !chat?.gestoert}
          <button class="knopf zweit klein erneut" type="button" onclick={() => konto.nachrichten.erneutSenden(gruppe, n.id)}>Erneut senden</button>
        {/if}
      </div>
    {/each}
  </div>

  {#if chat?.beendet}
    <p class="info">{eintrag ? "Du bist nicht mehr Mitglied dieser Gruppe. Es können keine Nachrichten mehr gesendet werden." : "Dieser Chat wurde beendet. Es können keine Nachrichten mehr gesendet werden."}</p>
  {:else}
    <form class="eingabe" onsubmit={(e) => { e.preventDefault(); void senden(); }}>
      <label class="unsichtbar" for="nachricht-feld">Nachricht</label>
      <textarea
        id="nachricht-feld"
        rows="1"
        maxlength={MAX_TEXT}
        placeholder={chat?.gestoert ? "Chat gestört" : eintrag?.verlassen ? "Du verlässt die Gruppe" : pausiert ? "Chat pausiert" : "Nachricht schreiben"}
        disabled={pausiert}
        bind:value={entwurf}
        onkeydown={taste}
        oninput={() => konto.nachrichten.tippen(gruppe, entwurf.trim() !== "")}
        onblur={() => konto.nachrichten.tippen(gruppe, false)}
      ></textarea>
      <input class="unsichtbar" type="file" bind:this={dateiFeld} onchange={dateiGewaehlt} tabindex="-1" aria-hidden="true" />
      <button class="knopf zweit anhang-knopf" type="button" onclick={() => dateiFeld?.click()} disabled={pausiert}
        aria-label="Bild oder Datei senden" title="Bild oder Datei senden">Anhang</button>
      <button class="knopf" type="submit" disabled={pausiert || !entwurf.trim()}>Senden</button>
    </form>
    {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
  {/if}
</section>

<style>
  .chat {
    display: flex; flex-direction: column; gap: .75rem;
    height: calc(100dvh - 9rem); min-height: 22rem;
  }
  .chatkopf { display: flex; align-items: center; gap: .75rem; min-width: 0; }
  .titel { min-width: 0; flex: 1 1 0; }
  .titel h1 { margin: 0; font-size: 1.35rem; overflow-wrap: break-word; }
  /* Always one line high, so „tippt…“ does not move the chat. */
  .untertitel { margin: 0; color: var(--leise); font-size: .85rem; min-height: 1.5em; overflow-wrap: anywhere; }
  .untertitel.tippt { color: var(--text); font-style: italic; }
  .info-knopf { margin-left: auto; flex-shrink: 0; }
  @media (max-width: 600px) {
    .chatkopf { flex-wrap: wrap; row-gap: .4rem; }
    .titel { order: 3; flex-basis: 100%; }
  }
  .absender { display: flex; align-items: center; gap: .4rem; flex-wrap: wrap; font-size: .8rem; font-weight: 700; color: var(--akzent); }
  .absender .marke { font-weight: 400; }
  .regel {
    display: block; font: inherit; font-size: .9rem; color: var(--leise); background: none; border: 0;
    padding: .1rem 0; text-align: left; cursor: pointer; text-decoration: underline dotted;
  }
  .regel:hover { color: var(--text); }
  select {
    font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--feld-rand);
    border-radius: var(--radius); padding: .55rem .7rem; min-height: 44px;
  }
  .warnbanner { border-color: var(--gefahr); }
  .warnbanner h3 { color: var(--gefahr); }
  .abstand { margin-top: .75rem; }
  .verlauf {
    flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: .35rem; padding: .25rem .1rem;
    min-height: 0; overscroll-behavior: contain;
  }
  .leer { color: var(--leise); margin: auto; text-align: center; }
  .datum {
    align-self: center; color: var(--leise); font-size: .8rem; margin: .6rem 0 .2rem;
    padding: .15rem .6rem; border: 1px solid var(--rand); border-radius: 999px;
  }
  .blase {
    max-width: min(80%, 34rem); align-self: flex-start; background: var(--fl);
    border: 1px solid var(--rand); border-radius: 16px 16px 16px 4px; padding: .5rem .75rem .35rem;
  }
  .blase.eigen {
    align-self: flex-end; background: var(--knopf); color: var(--knopf-text); border-color: var(--knopf);
    border-radius: 16px 16px 4px 16px;
  }
  .nachricht { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  /* PC-10: bidi controls around a link cannot reorder its visible text. */
  .nachricht a { color: inherit; text-decoration: underline; unicode-bidi: isolate; }
  .meta { display: block; text-align: right; font-size: .72rem; color: var(--leise); margin-top: .15rem; }
  .blase.eigen .meta { color: inherit; opacity: .85; }
  .blase.eigen :global(.knopf.zweit) { color: inherit; border-color: currentColor; }
  .erneut { display: block; margin: .35rem 0 .25rem auto; }
  .eingabe { display: flex; gap: .5rem; align-items: flex-end; }
  .eingabe textarea {
    flex: 1; min-width: 0; resize: none; field-sizing: content; max-height: 9rem; min-height: 44px;
    font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--feld-rand);
    border-radius: var(--radius); padding: .6rem .75rem;
  }
  .eingabe textarea:focus-visible { outline: 2px solid var(--akzent); outline-offset: 1px; }
  .eingabe .knopf { min-height: 44px; }
  .unsichtbar {
    position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap;
  }
</style>
