<script lang="ts">
  import { apiBasis } from "./lib/herkunft";
  import Aktualisierung from "./ansichten/Aktualisierung.svelte";
  import Chat from "./ansichten/Chat.svelte";
  import Chatliste from "./ansichten/Chatliste.svelte";
  import Einstellungen from "./ansichten/Einstellungen.svelte";
  import Gruppe from "./ansichten/Gruppe.svelte";
  import GruppeNeu from "./ansichten/GruppeNeu.svelte";
  import Entsperren from "./ansichten/Entsperren.svelte";
  import Kontakte from "./ansichten/Kontakte.svelte";
  import Registrieren from "./ansichten/Registrieren.svelte";
  import Geraete from "./ansichten/Geraete.svelte";
  import Versionen from "./ansichten/Versionen.svelte";
  import Sicherheit from "./ansichten/Sicherheit.svelte";
  import Koppeln from "./ansichten/Koppeln.svelte";
  import Einfuehrung from "./ansichten/Einfuehrung.svelte";
  import Skelett from "./teile/Skelett.svelte";
  import { kernSelbsttest } from "./kern";
  import { Api } from "./lib/api";
  import { Konto } from "./lib/konto";
  import { Tresor } from "./lib/speicher";
  import { einladungAusHash, ENTSPERRT, zustandErstellen } from "./lib/zustand";
  import { plattform } from "./plattform";

  const p = plattform();
  const konto = new Konto(p, new Tresor(p), new Api({ basis: apiBasis(import.meta.env.VITE_API_BASIS) }));
  const app = zustandErstellen(konto);
  const { ansicht, name, einladung, kontaktcode } = app;
  const offen = $derived(ENTSPERRT.includes($ansicht));
  /** Nav „Kontakte“ always leads back to the list (re-mounts the hub). */
  let kontakteNeu = $state(0);
  /** Open chat (group id) inside „Chats“. */
  let offenerChat = $state("");
  let gruppeNeu = $state(false);
  let geraeteOffen = $state(false);
  let versionenOffen = $state(false);
  let sicherheitOffen = $state(false);
  let gruppenInfo = $state(false);
  // Tutorial once after registration (BA-16 T08); also after an unlock if it was not finished.
  let einfuehrung = $state(false);
  // Unlock at start (AE-23): the passkey dialog comes by itself once per app start; afterwards
  // „Entsperrt“ stays until the relay is connected, the stored chats are usable meanwhile.
  let gestartet = $state(false);
  let verbindet = $state(false);
  $effect(() => {
    const verbunden = () => (verbindet = false);
    konto.ereignisse.addEventListener("verbunden", verbunden);
    return () => konto.ereignisse.removeEventListener("verbunden", verbunden);
  });
  function nachEntsperren() {
    einfuehrung = konto.daten?.einstellungen.einfuehrungOffen === true;
    gestartet = true;
    app.entsperrt();
  }
  function entsperrt() {
    verbindet = true;
    nachEntsperren();
  }
  async function einfuehrungFertig() {
    // Store first: closing the app right after the tutorial must not show it again.
    await konto.einstellungenSetzen({ einfuehrungOffen: false }).catch(() => undefined);
    einfuehrung = false;
  }

  void app.starten(location.hash).then(() => {
    if (location.hash) history.replaceState(null, "", location.pathname + location.search);
  });

  // A contact link opened while the app is already loaded (same document, only the hash
  // changes): open the redeem form now, or after unlock.
  $effect(() => {
    const beiHash = () => {
      const code = einladungAusHash(location.hash, "kontakt");
      if (!code) return;
      history.replaceState(null, "", location.pathname + location.search);
      kontaktcode.set(code);
      if (konto.offen) {
        kontakteNeu++;
        app.zeigen("kontakte");
      }
    };
    addEventListener("hashchange", beiHash);
    return () => removeEventListener("hashchange", beiHash);
  });

  // Notification tap (AE-23, sw.ts): reload the open chat in place. Locked: nothing to do, the
  // unlock fetches everything.
  $effect(() =>
    p.arbeiter.beiNachricht((daten) => {
      const d = daten as { art?: unknown; chat?: unknown } | null;
      if (d?.art !== "neu_laden") return;
      const chat = typeof d.chat === "string" && d.chat ? d.chat : offenerChat;
      void konto.neuLaden(chat || undefined).catch(() => undefined);
    }),
  );

  type Zustand = "bereit" | "laeuft" | "ok" | "fehler";
  let zustand: Zustand = $state("bereit");

  async function selbsttest() {
    zustand = "laeuft";
    try {
      zustand = (await kernSelbsttest()).startsWith("ok:") ? "ok" : "fehler";
    } catch {
      zustand = "fehler";
    }
  }

  const merkmale = [
    {
      titel: "Ende-zu-Ende verschlüsselt",
      text: "Nachrichten werden auf deinem Gerät verschlüsselt. Der Server kann sie nicht lesen; er sieht nur, wann und wie viel übertragen wird.",
    },
    {
      titel: "Quantensicher verschlüsselt",
      text: "Bewährte und Post-Quanten-Verfahren zusammen schützen Nachrichten davor, später mit Quantencomputern entschlüsselt zu werden. Die Signaturen einzelner Nachrichten sind vorerst klassisch.",
    },
    {
      titel: "Nur mit Kontakten",
      text: "Du schreibst mit Menschen, die du kennst. Keine Telefonnummer, keine Werbung, kein Tracking.",
    },
  ];

  const meldung: Record<Zustand, string> = {
    bereit: "",
    laeuft: "Prüfung läuft …",
    ok: "Verschlüsselung funktioniert auf diesem Gerät.",
    fehler: "Die Verschlüsselung konnte auf diesem Gerät nicht geprüft werden.",
  };
</script>

<header class="kopf">
  <div class="kopf-innen">
    <span class="logo"><span class="logo-mmd">mmd</span><span class="logo-punkt">.</span> <span class="logo-name">sicherer chat</span></span>
    {#if offen && !einfuehrung}
      <nav class="navigation" aria-label="Hauptmenü">
        <button class="nav" type="button" aria-current={$ansicht === "uebersicht" ? "page" : undefined}
          onclick={() => { offenerChat = ""; gruppeNeu = false; gruppenInfo = false; app.zeigen("uebersicht"); }}>Chats</button>
        <button class="nav" type="button" aria-current={$ansicht === "kontakte" ? "page" : undefined}
          onclick={() => { kontakteNeu++; app.zeigen("kontakte"); }}>Kontakte</button>
        <button class="nav" type="button" aria-current={$ansicht === "einstellungen" ? "page" : undefined}
          onclick={() => { geraeteOffen = false; versionenOffen = false; sicherheitOffen = false; app.zeigen("einstellungen"); }}>Einstellungen</button>
        <button class="knopf zweit klein" type="button" onclick={app.sperren}>Sperren</button>
      </nav>
    {/if}
  </div>
</header>
<Aktualisierung />
{#if offen && verbindet}
  <p class="verbindet" role="status"><span class="punkt" aria-hidden="true"></span>Entsperrt – Verbindung wird aufgebaut…</p>
{/if}

{#if $ansicht === "laden"}
  <main class="inhalt" aria-busy="true"><Skelett text="Die App wird geladen" anzahl={3} /></main>
{:else if $ansicht === "registrieren"}
  <main class="inhalt">
    <Registrieren {konto} einladungVorgabe={$einladung} fertig={nachEntsperren} zurueck={() => app.zeigen("start")} />
  </main>
{:else if $ansicht === "koppeln"}
  <main class="inhalt">
    <Koppeln {konto} fertig={app.entsperrt} zurueck={() => app.zeigen("start")} />
  </main>
{:else if $ansicht === "gesperrt"}
  <main class="inhalt">
    <Entsperren {konto} {entsperrt} sofort={!gestartet} zurueckgesetzt={app.zurueckgesetzt} />
  </main>
{:else if einfuehrung && $ansicht === "uebersicht"}
  <main class="inhalt">
    <Einfuehrung name={konto.daten?.name ?? ""} fertig={einfuehrungFertig} />
  </main>
{:else if $ansicht === "uebersicht"}
  <main class="inhalt">
    {#if gruppeNeu}
      <GruppeNeu {konto} fertig={(g) => { gruppeNeu = false; offenerChat = g; }} zurueck={() => (gruppeNeu = false)} />
    {:else if offenerChat && gruppenInfo}
      {#key offenerChat}
        <Gruppe {konto} gruppe={offenerChat} zurueck={() => (gruppenInfo = false)}
          entfernt={() => { gruppenInfo = false; offenerChat = ""; }} />
      {/key}
    {:else if offenerChat}
      {#key offenerChat}<Chat {konto} gruppe={offenerChat} zurueck={() => (offenerChat = "")} gruppeOeffnen={() => (gruppenInfo = true)} />{/key}
    {:else}
      <Chatliste {konto} oeffnen={(g) => (offenerChat = g)} zuKontakten={() => { kontakteNeu++; app.zeigen("kontakte"); }}
        neueGruppe={() => (gruppeNeu = true)} />
    {/if}
  </main>
{:else if $ansicht === "kontakte"}
  <main class="inhalt">
    {#key kontakteNeu}
      <Kontakte {konto} kontaktcode={$kontaktcode} codeVerbraucht={() => kontaktcode.set("")} />
    {/key}
  </main>
{:else if $ansicht === "einstellungen"}
  <main class="inhalt">
    {#if geraeteOffen}
      <Geraete {konto} zurueck={() => (geraeteOffen = false)} />
    {:else if versionenOffen}
      <Versionen zurueck={() => (versionenOffen = false)} />
    {:else if sicherheitOffen}
      <Sicherheit zurueck={() => (sicherheitOffen = false)} />
    {:else}
      <Einstellungen {konto} sperrzeitGeaendert={app.sperrzeit} geloescht={app.zurueckgesetzt}
        geraeteOeffnen={() => (geraeteOffen = true)} versionenOeffnen={() => (versionenOffen = true)}
        sicherheitOeffnen={() => (sicherheitOffen = true)} />
    {/if}
  </main>
{:else}
<main class="start">
  <section class="einstieg" aria-labelledby="titel">
    <h1 id="titel">Sicherer Chat</h1>
    <p class="einleitung">
      Privat schreiben mit deinen Kontakten – Ende-zu-Ende und quantensicher verschlüsselt.
    </p>
    <div class="aktionen">
      <button class="knopf" type="button" onclick={() => app.zeigen("registrieren")}>Konto erstellen</button>
      <button class="knopf zweit" type="button" onclick={() => app.zeigen("koppeln")}>Mit bestehendem Konto verbinden</button>
    </div>
    <p class="hinweis">Für ein neues Konto brauchst du einen Einladungscode. Hast du schon ein Konto, verbinde dieses Gerät mit einem deiner Geräte.</p>
  </section>

  <section class="merkmale" aria-labelledby="merkmale-titel">
    <h2 id="merkmale-titel">Was ihn ausmacht</h2>
    <ul class="karten">
      {#each merkmale as m (m.titel)}
        <li class="karte">
          <h3>{m.titel}</h3>
          <p>{m.text}</p>
        </li>
      {/each}
    </ul>
    <div class="selbsttest">
      <button class="knopf zweit" type="button" onclick={selbsttest} disabled={zustand === "laeuft"}>
        Verschlüsselung prüfen
      </button>
      <p class="status" class:ok={zustand === "ok"} class:fehler={zustand === "fehler"} role="status">
        {meldung[zustand]}
      </p>
    </div>
  </section>
</main>
{/if}

<footer class="fuss">
  <p>Sicherer Chat · quelloffen unter Apache-2.0</p>
</footer>

<style>
  .kopf {
    position: sticky; top: 0; z-index: 5;
    background: var(--kopf-bg);
    -webkit-backdrop-filter: saturate(160%) blur(14px);
    backdrop-filter: saturate(160%) blur(14px);
    border-bottom: 1px solid var(--rand);
  }
  .kopf-innen, .start, .inhalt, .fuss, .verbindet {
    width: 100%; max-width: var(--breite); margin: 0 auto;
    padding-left: max(1rem, env(safe-area-inset-left));
    padding-right: max(1rem, env(safe-area-inset-right));
  }
  .kopf-innen {
    padding-top: .7rem; padding-bottom: .55rem;
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .5rem;
  }
  .navigation { display: flex; flex-wrap: wrap; align-items: center; gap: .25rem; max-width: 100%; }
  .nav {
    font: inherit; font-weight: 600; color: var(--leise); background: none; border: 0;
    padding: .4rem .6rem; min-height: 44px; border-radius: var(--radius); cursor: pointer;
  }
  .nav:hover, .nav[aria-current="page"] { color: var(--text); }
  .nav[aria-current="page"] { text-decoration: underline; text-underline-offset: .35em; }
  .klein { min-height: 40px; padding: .35rem .8rem; }
  .navigation .klein { margin-left: .5rem; }
  @media (max-width: 26rem) {
    .navigation { gap: 0; }
    .nav { padding-left: .45rem; padding-right: .45rem; }
  }
  .inhalt { flex: 1; padding-top: 1.25rem; padding-bottom: 2.5rem; }
  .verbindet {
    display: flex; align-items: center; gap: .6rem; margin-top: .75rem; color: var(--leise); font-size: .95rem;
  }
  .punkt { width: .55rem; height: .55rem; border-radius: 50%; background: var(--gut); animation: punkt 1.4s ease-in-out infinite; }
  @keyframes punkt { 50% { opacity: .3; } }
  .logo { font-size: 1.2rem; line-height: 1.2; letter-spacing: -.02em; }
  .logo-mmd, .logo-punkt { font-weight: 850; }
  .logo-punkt { color: var(--grau); }
  .logo-name { color: var(--leise); font-weight: 500; }

  .start { flex: 1; padding-top: 1.25rem; padding-bottom: 2.5rem; }
  .einleitung { color: var(--leise); font-size: 1.1rem; margin: 0 0 1.25rem; }
  .aktionen { display: flex; flex-wrap: wrap; gap: .5rem; }
  .hinweis, .status { color: var(--leise); font-size: .95rem; }
  .status { min-height: 1.5em; margin: .5rem 0 0; }
  .status.ok { color: var(--gut); }
  .status.fehler { color: var(--gefahr); }

  .karten { list-style: none; padding: 0; margin: 0; display: grid; gap: .75rem; }
  .selbsttest { margin-top: 1.5rem; }

  .fuss {
    padding-bottom: max(1.75rem, env(safe-area-inset-bottom));
    color: var(--leise); font-size: .9rem;
  }
  .fuss p { margin: 0; padding-top: 1.25rem; border-top: 1px solid var(--rand); }

  @media (min-width: 64rem) {
    .kopf-innen, .start, .inhalt, .fuss, .verbindet { max-width: var(--breite-weit); }
    .start {
      display: grid; grid-template-columns: minmax(0, 5fr) minmax(0, 6fr);
      gap: 4rem; align-items: start; padding-top: 4rem;
    }
    h1 { font-size: 2.75rem; margin-top: 0; }
    .inhalt { padding-top: 3rem; }
    .merkmale h2 { margin-top: .5rem; }
  }
</style>
