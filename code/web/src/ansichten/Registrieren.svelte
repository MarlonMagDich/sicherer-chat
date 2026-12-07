<script lang="ts">
  import { ApiFehler } from "../lib/api";
  import { istEigenstaendig, mobilesSystem } from "../lib/geraet";
  import { linkHerkunft } from "../lib/herkunft";
  import type { Konto } from "../lib/konto";
  import { abfrageBestanden, type Frage, fragenErzeugen } from "../lib/abfrage";
  import { nameGueltig, passphraseErzeugen, type Vorschlag } from "../lib/passphrase";
  import HomeBildschirm from "../teile/HomeBildschirm.svelte";

  interface Props {
    konto: Konto;
    einladungVorgabe?: string;
    fertig: () => void;
    zurueck: () => void;
  }
  let { konto, einladungVorgabe = "", fertig, zurueck }: Props = $props();

  // Guided registration (BA-16): question about notifications → home-screen guide → notes → form.
  type Schritt = "frage" | "homebildschirm" | "hinweise" | "formular" | "abfrage";
  const system = mobilesSystem(navigator.userAgent, navigator.maxTouchPoints ?? 0);
  // Only mobile browsers outside the home screen; native apps and installed PWAs skip it.
  // svelte-ignore state_referenced_locally
  const anleitungNoetig = konto.p.art !== "nativ" && system !== "anderes" && !istEigenstaendig();
  let schritt = $state<Schritt>("frage");
  let pushWunsch = $state(false);
  let frageLaeuft = $state(false);

  async function frageBeantworten(ja: boolean) {
    pushWunsch = ja;
    if (ja && konto.p.push.verfuegbar()) {
      frageLaeuft = true;
      // Ask now (user gesture); the subscription follows right after the account exists.
      await konto.p.push.erlaubnisAnfragen().catch(() => undefined);
      frageLaeuft = false;
    }
    schritt = ja && anleitungNoetig ? "homebildschirm" : "hinweise";
  }

  // svelte-ignore state_referenced_locally
  let einladung = $state(einladungVorgabe);
  let name = $state("");
  // New accounts only get the generated passphrase (BA-16 T06, AE-01); no own input.
  let vorschlag = $state<Vorschlag>(passphraseErzeugen());
  let verstanden = $state(false);
  let laeuft = $state(false);
  let fehler = $state("");

  type Verfuegbar = "" | "pruefe" | "frei" | "vergeben" | "fehler";
  let verfuegbar = $state<Verfuegbar>("");
  let verfuegbarText = $state("");

  const nameOk = $derived(nameGueltig(name));
  const bereit = $derived(
    nameOk && verfuegbar !== "vergeben" && verstanden && !laeuft,
  );

  // Availability check (debounced). The server answers only with a valid invite.
  let pruefNr = 0;
  $effect(() => {
    const n = name;
    const e = einladung.trim();
    verfuegbar = "";
    if (!nameGueltig(n)) return;
    const nr = ++pruefNr;
    const t = setTimeout(async () => {
      verfuegbar = "pruefe";
      try {
        const frei = await konto.api.nameFrei(n, e);
        if (nr !== pruefNr) return;
        verfuegbar = frei ? "frei" : "vergeben";
      } catch (f) {
        if (nr !== pruefNr) return;
        verfuegbar = "fehler";
        verfuegbarText = f instanceof ApiFehler ? f.message : "Prüfung nicht möglich.";
      }
    }, 400);
    return () => clearTimeout(t);
  });

  function nameEingabe(e: Event) {
    name = (e.currentTarget as HTMLInputElement).value.trim().toLowerCase();
  }

  // Recall check (T07): the passphrase is hidden; a wrong answer returns to it (new questions).
  let fragen = $state<Frage[]>([]);
  let antworten = $state<string[]>([]);

  function absenden(e: SubmitEvent) {
    e.preventDefault();
    if (!bereit) return;
    fehler = "";
    fragen = fragenErzeugen(vorschlag);
    antworten = fragen.map(() => "");
    schritt = "abfrage";
  }

  async function pruefen(e: SubmitEvent) {
    e.preventDefault();
    if (laeuft) return;
    if (!abfrageBestanden(fragen, antworten)) {
      fehler = "Mindestens eine Antwort stimmt nicht. Schau dir deine Passphrase noch einmal an und speichere sie sicher.";
      schritt = "formular";
      return;
    }
    laeuft = true;
    fehler = "";
    try {
      await konto.registrieren(name, einladung, vorschlag.text);
      vorschlag = { woerter: [], zahl: "", text: "" };
      await konto.einstellungenSetzen({ einfuehrungOffen: true });
      // Never blocks the new account: a failed subscription can be retried in Einstellungen.
      if (pushWunsch && konto.p.push.erlaubnis() === "erlaubt") await konto.pushEinschalten().catch(() => undefined);
      fertig();
    } catch (f) {
      fehler = f instanceof ApiFehler ? f.message : "Das Konto konnte nicht erstellt werden. Bitte erneut versuchen.";
      if (f instanceof ApiFehler && f.code === "name_vergeben") verfuegbar = "vergeben";
      schritt = "formular";
    } finally {
      laeuft = false;
    }
  }
</script>

<section class="registrieren" aria-labelledby="reg-titel">
  <h1 id="reg-titel">Konto erstellen</h1>
  {#if schritt === "frage"}
  <div class="karte schritt">
    <h2>Möchtest du Benachrichtigungen?</h2>
    <p>Bei einer neuen Nachricht zeigt dein Gerät nur „Neue Nachricht“ – ohne Absender und ohne Inhalt. Du kannst
      das später in den Einstellungen ändern.</p>
    <p class="push-hinweis" role="note">Benachrichtigungen laufen über Apple bzw. Google, im Browser über den Push-Dienst deines Browsers. Diese
      Dienste sehen, dass und wann dein Gerät eine Benachrichtigung bekommt – nicht von wem und nicht den Inhalt.</p>
    <p>Ohne Benachrichtigungen holt der Chat neue Nachrichten nur ab, solange er geöffnet ist – du erfährst
      dann erst beim nächsten Öffnen davon.</p>
    <div class="zeile">
      <button class="knopf" type="button" onclick={() => frageBeantworten(true)} disabled={frageLaeuft}>Ja, benachrichtigen</button>
      <button class="knopf zweit" type="button" onclick={() => frageBeantworten(false)} disabled={frageLaeuft}>Nein, danke</button>
    </div>
  </div>
  <div class="zeile">
    <button class="knopf zweit" type="button" onclick={zurueck}>Zurück</button>
  </div>
  {:else if schritt === "homebildschirm"}
  <HomeBildschirm {system} einladung={einladung.trim()} weiter={() => (schritt = "hinweise")} />
  <div class="zeile">
    <button class="knopf zweit" type="button" onclick={() => (schritt = "frage")}>Zurück</button>
  </div>
  {:else if schritt === "hinweise"}
  <div class="karte schritt hinweise">
    <h2>Gut zu wissen</h2>
    <ul>
      <li><strong>Kein privates Fenster.</strong> Im privaten bzw. Inkognito-Modus löscht der Browser beim Schließen
        alles – Konto, Kontakte und Nachrichten wären dann weg.</li>
      <li><strong>Neues Handy?</strong> Verbinde es mit deinem Konto: auf dem alten Gerät unter Einstellungen →
        Geräte → „Gerät hinzufügen“, auf dem neuen „Mit bestehendem Konto verbinden“.</li>
      <li><strong>Mehrere Geräte.</strong> Auf dieselbe Weise nutzt du den Chat gleichzeitig auf Handy, Tablet und
        Computer.</li>
      <li><strong>Verschlüsselt auf dem Gerät.</strong> Was auf deinem Gerät gespeichert ist, ist mit AES-256-GCM
        verschlüsselt; den Schlüssel leitet Argon2id aus deiner Passphrase ab. Symmetrische Verschlüsselung mit
        256 Bit gilt nach heutigem Stand auch gegen Quantencomputer als sicher – so gut wie deine Passphrase und wie
        sicher du sie aufbewahrst.</li>
    </ul>
    <div class="zeile">
      <button class="knopf" type="button" onclick={() => (schritt = "formular")}>Verstanden, weiter</button>
      <button class="knopf zweit" type="button" onclick={() => (schritt = "frage")}>Zurück</button>
    </div>
  </div>
  {:else if schritt === "abfrage"}
  <form class="formular karte schritt" onsubmit={pruefen} novalidate aria-labelledby="abfrage-titel">
    <h2 id="abfrage-titel">Hast du sie gespeichert?</h2>
    <p>Beantworte die Fragen mit deiner gespeicherten Passphrase.</p>
    {#each fragen as f, i (f.text)}
      <div class="feld">
        <label for={`abfrage-${i}`}>{f.text}</label>
        <input id={`abfrage-${i}`} bind:value={antworten[i]} autocomplete="off" autocapitalize="off" spellcheck="false"
          inputmode={f.text.startsWith("Welche Zahl") ? "numeric" : "text"} />
      </div>
    {/each}
    <div class="zeile">
      <button class="knopf" type="submit" disabled={laeuft || antworten.some((a) => a.trim() === "")}>
        {laeuft ? "Konto wird erstellt …" : "Prüfen und Konto erstellen"}
      </button>
      <button class="knopf zweit" type="button" onclick={() => (schritt = "formular")} disabled={laeuft}>
        Passphrase noch einmal zeigen
      </button>
    </div>
  </form>
  {:else}
  <p class="einleitung">Kein Telefon, keine E-Mail: nur ein Benutzername und eine Passphrase, die dieses Gerät schützt.</p>

  <form class="formular" onsubmit={absenden} novalidate>
    <div class="feld">
      <label for="einladung">Einladungscode</label>
      <input id="einladung" bind:value={einladung} autocomplete="off" autocapitalize="off" spellcheck="false"
        placeholder="xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx" />
      <p class="info">Den Code bekommst du von jemandem, der den Chat schon nutzt.</p>
    </div>

    <div class="feld">
      <label for="name">Benutzername</label>
      <input id="name" value={name} oninput={nameEingabe} autocomplete="username" autocapitalize="off"
        spellcheck="false" maxlength="32" aria-invalid={name !== "" && (!nameOk || verfuegbar === "vergeben")}
        aria-describedby="name-info" />
      <p id="name-info" class="info" class:gut={verfuegbar === "frei"}
        class:schlecht={(name !== "" && !nameOk) || verfuegbar === "vergeben" || verfuegbar === "fehler"} aria-live="polite">
        {#if name !== "" && !nameOk}
          3–32 Zeichen: Kleinbuchstaben, Ziffern, Punkt und Unterstrich.
        {:else if verfuegbar === "pruefe"}
          Wird geprüft …
        {:else if verfuegbar === "frei"}
          Verfügbar.
        {:else if verfuegbar === "vergeben"}
          Schon vergeben.
        {:else if verfuegbar === "fehler"}
          {verfuegbarText}
        {:else}
          Unter diesem Namen finden dich deine Kontakte.
        {/if}
      </p>
    </div>

    <div class="feld">
      <p class="label" id="pass-titel">Deine Passphrase</p>
      <p class="info">Zufällig erzeugt: 12 Wörter und eine Zahl. Schreib sie genau so auf – mit Leerzeichen und in dieser
        Reihenfolge – auf Papier oder in einen Passwortmanager.</p>
      <ol class="passphrase" aria-labelledby="pass-titel" translate="no">
        {#each vorschlag.text.split(" ") as teil, i (i)}
          <li class:zahl={teil === vorschlag.zahl}>{teil}</li>
        {/each}
      </ol>
      <p class="info passtext" translate="no" data-passphrase={vorschlag.text}>{vorschlag.text}</p>
      <div class="zeile">
        <button class="knopf zweit klein" type="button" onclick={() => { vorschlag = passphraseErzeugen(); verstanden = false; }}>
          Neuer Vorschlag
        </button>
      </div>
    </div>

    <div class="warnung" role="note">
      <p><strong>Passphrase vergessen = Konto und Verlauf weg.</strong></p>
      <p>Die Passphrase verlässt nie dieses Gerät. Niemand kann sie zurücksetzen – auch wir nicht.</p>
      <label class="haken">
        <input type="checkbox" bind:checked={verstanden} />
        Verstanden, ich bewahre die Passphrase sicher auf.
      </label>
    </div>

    {#if fehler}<p class="fehlertext" role="alert">{fehler}</p>{/if}

    <div class="zeile">
      <button class="knopf" type="submit" disabled={!bereit}>
        Weiter
      </button>
      <button class="knopf zweit" type="button" onclick={zurueck} disabled={laeuft}>Zurück</button>
    </div>
  </form>
  {/if}

  <p class="rechtliches">
    <a href={`${konto.p.art === "nativ" ? linkHerkunft() : ""}/datenschutz.html`} target="_blank" rel="noopener noreferrer">Datenschutz</a>
    ·
    <a href={`${konto.p.art === "nativ" ? linkHerkunft() : ""}/impressum.html`} target="_blank" rel="noopener noreferrer">Impressum</a>
  </p>
</section>

<style>
  .registrieren { max-width: 32rem; }
  .einleitung { color: var(--leise); margin: 0 0 1.25rem; }
  .schritt h2 { margin: 0 0 .5rem; font-size: 1.15rem; text-transform: none; letter-spacing: 0; }
  .schritt { margin-bottom: 1rem; }
  .hinweise ul { margin: .5rem 0 1rem; padding-left: 1.2rem; }
  .hinweise li { margin: .5rem 0; color: var(--leise); }
  .hinweise li strong { color: var(--text, inherit); }
  .label { font-weight: 600; margin: 0 0 .25rem; }
  .passphrase { list-style: none; padding: 0; margin: .75rem 0 .5rem; display: grid;
    grid-template-columns: repeat(auto-fill, minmax(7.5rem, 1fr)); gap: .4rem; }
  .passphrase li { padding: .45rem .6rem; border: 1px solid var(--rand, currentColor); border-radius: .5rem;
    font-family: ui-monospace, monospace; font-size: 1rem; overflow-wrap: anywhere; }
  .passphrase li.zahl { font-weight: 700; }
  .passtext { font-family: ui-monospace, monospace; user-select: all; overflow-wrap: anywhere; }
  .warnung p { margin: 0 0 .5rem; }
  .haken { display: flex; gap: .6rem; align-items: flex-start; cursor: pointer; }
  .rechtliches { margin: 1.5rem 0 0; color: var(--leise); font-size: .9rem; }
  .rechtliches a { color: var(--leise); }
  .haken input { width: 1.25rem; height: 1.25rem; margin: .15rem 0 0; flex: none; }
  .push-hinweis { color: var(--text); border-left: 3px solid var(--akzent); padding-left: .6rem; }
</style>
