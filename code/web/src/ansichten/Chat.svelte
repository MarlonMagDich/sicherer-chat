<script lang="ts">
  // One chat (R-05, R-13): bubbles, date separators, multiline input, delivery state of own
  // messages. Links are shown as plain anchors (`rel="noopener noreferrer"`), never fetched.
  import { tick } from "svelte";
  import type { Konto } from "../lib/konto";
  import type { Kontakt } from "../lib/kontakte";
  import { textTeile } from "../lib/links";
  import { MAX_TEXT, type Chat, type Nachricht, type Zustellung } from "../lib/nachrichten";

  interface Props {
    konto: Konto;
    gruppe: string;
    zurueck: () => void;
  }
  let { konto, gruppe, zurueck }: Props = $props();

  let kontakt: Kontakt | undefined = $state();
  let chat: Chat | undefined = $state();
  let nachrichten: Nachricht[] = $state([]);
  let entwurf = $state("");
  let fehler = $state("");
  let verlauf: HTMLElement | undefined = $state();
  const pausiert = $derived(kontakt?.zustand === "schluessel_geaendert");

  const ZUSTELLUNG: Record<Zustellung, string> = {
    wird_gesendet: "wird gesendet",
    gesendet: "gesendet",
    zugestellt: "zugestellt",
  };

  async function laden() {
    kontakt = await konto.kontakte.zuGruppe(gruppe);
    chat = await konto.nachrichten.chat(gruppe);
    const unten = !verlauf || verlauf.scrollHeight - verlauf.scrollTop - verlauf.clientHeight < 80;
    nachrichten = [...chat.nachrichten];
    if (document.visibilityState === "visible" && nachrichten.some((n) => n.angesehen === undefined)) {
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

  async function senden() {
    fehler = "";
    const text = entwurf;
    if (!text.trim() || pausiert || chat?.beendet) return;
    entwurf = "";
    try {
      await konto.nachrichten.senden(gruppe, text);
      await tick();
      verlauf?.scrollTo({ top: verlauf.scrollHeight });
    } catch (e) {
      entwurf = text;
      fehler = e instanceof Error ? e.message : "Die Nachricht konnte nicht gesendet werden.";
    }
  }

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
      <h1 id="chat-titel">{kontakt?.name ?? ""}</h1>
    </div>
  </div>

  {#if pausiert && kontakt}
    <div class="karte warnbanner" role="alert">
      <h3>Schlüssel geändert</h3>
      <p>Die Schlüssel von {kontakt.name} haben sich geändert. Der Chat ist pausiert, bis du die Änderung bestätigst. Vergleiche danach am besten die Sicherheitsnummer erneut.</p>
      <div class="zeile abstand">
        <button class="knopf" type="button" onclick={bestaetigen}>Bestätigen</button>
      </div>
      {#if bestaetigenFehler}<p class="fehlertext">{bestaetigenFehler}</p>{/if}
    </div>
  {/if}

  <div class="verlauf" bind:this={verlauf} aria-live="polite" aria-label="Nachrichten">
    {#if !nachrichten.length}
      <p class="leer">Noch keine Nachrichten. Schreib die erste.</p>
    {/if}
    {#each nachrichten as n, i (n.id)}
      {#if neuerTag(i)}<div class="datum" role="separator">{tag(n.zeit)}</div>{/if}
      <div class="blase" class:eigen={n.eigen}>
        <p class="nachricht">{#each textTeile(n.text) as t, j (j)}{#if t.href}<a href={t.href} target="_blank" rel="noopener noreferrer" referrerpolicy="no-referrer">{t.text}</a>{:else}{t.text}{/if}{/each}</p>
        <span class="meta">
          {uhrzeit(n.zeit)}{#if n.eigen && n.zustand} · {ZUSTELLUNG[n.zustand]}{/if}
        </span>
      </div>
    {/each}
  </div>

  {#if chat?.beendet}
    <p class="info">Dieser Chat wurde beendet. Es können keine Nachrichten mehr gesendet werden.</p>
  {:else}
    <form class="eingabe" onsubmit={(e) => { e.preventDefault(); void senden(); }}>
      <label class="unsichtbar" for="nachricht-feld">Nachricht</label>
      <textarea
        id="nachricht-feld"
        rows="1"
        maxlength={MAX_TEXT}
        placeholder={pausiert ? "Chat pausiert" : "Nachricht schreiben"}
        disabled={pausiert}
        bind:value={entwurf}
        onkeydown={taste}
      ></textarea>
      <button class="knopf" type="submit" disabled={pausiert || !entwurf.trim()}>Senden</button>
    </form>
    {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}
  {/if}
</section>

<style>
  .chat {
    display: grid; grid-template-rows: auto auto 1fr auto auto; gap: .75rem; max-width: 46rem;
    height: calc(100dvh - 9rem); min-height: 22rem;
  }
  .chatkopf { display: flex; align-items: center; gap: .75rem; min-width: 0; }
  .titel { min-width: 0; }
  .titel h1 { margin: 0; font-size: 1.35rem; overflow-wrap: anywhere; }
  .warnbanner { border-color: var(--gefahr); }
  .warnbanner h3 { color: var(--gefahr); }
  .abstand { margin-top: .75rem; }
  .verlauf {
    overflow-y: auto; display: flex; flex-direction: column; gap: .35rem; padding: .25rem .1rem;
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
  .nachricht a { color: inherit; text-decoration: underline; }
  .meta { display: block; text-align: right; font-size: .72rem; color: var(--leise); margin-top: .15rem; }
  .blase.eigen .meta { color: #45454d; }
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
