<script lang="ts">
  import { kernSelbsttest } from "./kern";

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
      text: "Nachrichten werden auf deinem Gerät verschlüsselt. Der Server sieht nur unlesbare Daten.",
    },
    {
      titel: "Quantensicher",
      text: "Hybride Verfahren aus bewährter und Post-Quanten-Kryptografie schützen auch vor künftigen Quantencomputern.",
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
  </div>
</header>

<main class="start">
  <section class="einstieg" aria-labelledby="titel">
    <h1 id="titel">Sicherer Chat</h1>
    <p class="einleitung">
      Privat schreiben mit deinen Kontakten – Ende-zu-Ende und quantensicher verschlüsselt.
    </p>
    <div class="aktionen">
      <button class="knopf" type="button" disabled>Konto erstellen</button>
      <button class="knopf zweit" type="button" disabled>Anmelden</button>
    </div>
    <p class="hinweis">Registrierung und Anmeldung folgen in Kürze.</p>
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
  .kopf-innen, .start, .fuss {
    width: 100%; max-width: var(--breite); margin: 0 auto;
    padding-left: max(1rem, env(safe-area-inset-left));
    padding-right: max(1rem, env(safe-area-inset-right));
  }
  .kopf-innen { padding-top: .7rem; padding-bottom: .55rem; }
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
    padding-top: 1.25rem;
    padding-bottom: max(1.75rem, env(safe-area-inset-bottom));
    border-top: 1px solid var(--rand);
    color: var(--leise); font-size: .9rem;
  }
  .fuss p { margin: 0; }

  @media (min-width: 64rem) {
    .kopf-innen, .start, .fuss { max-width: var(--breite-weit); }
    .start {
      display: grid; grid-template-columns: minmax(0, 5fr) minmax(0, 6fr);
      gap: 4rem; align-items: start; padding-top: 4rem;
    }
    h1 { font-size: 2.75rem; margin-top: 0; }
    .merkmale h2 { margin-top: .5rem; }
  }
</style>
