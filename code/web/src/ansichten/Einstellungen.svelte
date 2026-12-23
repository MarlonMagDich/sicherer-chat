<script lang="ts">
  import { linkHerkunft } from "../lib/herkunft";
  import { ApiFehler, type Einladung } from "../lib/api";
  import type { EigeneEinladung } from "../lib/konto";
  import type { Konto } from "../lib/konto";
  import { MINDESTLAENGE, MINDESTSTUFE, staerke } from "../lib/passphrase";
  import { dauerText, NACH_ANSEHEN_WAHL, STANDARD_REGEL, UNGESEHEN_WAHL } from "../lib/selbstloeschen";
  import { GRUPPENHINWEIS } from "../lib/quittungen";
  import PasskeyKarte from "../teile/PasskeyKarte.svelte";
  import QrCode from "../teile/QrCode.svelte";
  import Skelett from "../teile/Skelett.svelte";

  interface Props {
    konto: Konto;
    /** After the timeout changed (minutes, 0 = never). */
    sperrzeitGeaendert: (minuten: number) => void;
    /** After the account was deleted. */
    geloescht: () => void;
    /** Opens „Geräte“. */
    geraeteOeffnen: () => void;
    /** Opens „Versionen“. */
    versionenOeffnen: () => void;
    /** Opens „Sicherheit“ (review status, BA-13). */
    sicherheitOeffnen: () => void;
  }
  let { konto, sperrzeitGeaendert, geloescht, geraeteOeffnen, versionenOeffnen, sicherheitOeffnen }: Props = $props();

  const fehlerText = (f: unknown, sonst: string) => (f instanceof ApiFehler ? f.message : sonst);

  // ---- push (BA-09)
  // svelte-ignore state_referenced_locally
  let pushAn = $state(konto.daten?.einstellungen.push === true && konto.p.push.erlaubnis() === "erlaubt");
  let pushLaeuft = $state(false);
  let pushHinweis = $state("");
  // svelte-ignore state_referenced_locally
  const pushMoeglich = konto.p.push.verfuegbar();

  async function pushUmschalten(e: Event) {
    const schalter = e.currentTarget as HTMLInputElement;
    pushLaeuft = true;
    pushHinweis = "";
    try {
      if (pushAn) {
        await konto.pushAusschalten();
        pushAn = false;
      } else {
        const r = await konto.pushEinschalten();
        pushAn = r === "an";
        if (r === "verweigert") {
          pushHinweis =
            konto.p.art === "nativ"
              ? "Benachrichtigungen sind für die App abgeschaltet. Du kannst sie in den Android-Einstellungen erlauben."
              : "Dein Browser hat Benachrichtigungen abgelehnt. Du kannst sie in den Website-Einstellungen erlauben.";
        } else if (r === "nicht_verfuegbar") {
          pushHinweis = "Benachrichtigungen sind hier gerade nicht verfügbar.";
        }
      }
    } catch (f) {
      pushHinweis = fehlerText(f, "Das hat nicht geklappt. Bitte versuche es noch einmal.");
    } finally {
      pushLaeuft = false;
      // The native switch flips on click; show the real state (also after a refusal).
      schalter.checked = pushAn;
    }
  }

  // ---- read receipts and typing (AE-23)
  // svelte-ignore state_referenced_locally
  let quittungenAn = $state(konto.nachrichten.quittungenGlobal);
  let quittungenFehler = $state("");
  $effect(() => {
    // Also changed by another own device (sync).
    const neu = () => (quittungenAn = konto.nachrichten.quittungenGlobal);
    konto.ereignisse.addEventListener("kontakte", neu);
    return () => konto.ereignisse.removeEventListener("kontakte", neu);
  });
  async function quittungenUmschalten(e: Event) {
    const schalter = e.currentTarget as HTMLInputElement;
    quittungenFehler = "";
    try {
      await konto.nachrichten.quittungenSetzen(schalter.checked);
    } catch {
      quittungenFehler = "Das hat nicht geklappt. Bitte versuche es noch einmal.";
    }
    quittungenAn = konto.nachrichten.quittungenGlobal;
    schalter.checked = quittungenAn;
  }

  // ---- screen protection (apps, BA-14)
  const bildschirm = $derived(konto.p.bildschirm);
  let schutzAn = $state(false);
  let schutzHinweis = $state("");
  $effect(() => {
    bildschirm?.an().then(
      (an) => (schutzAn = an),
      () => undefined,
    );
  });

  async function schutzUmschalten(e: Event) {
    const schalter = e.currentTarget as HTMLInputElement;
    schutzHinweis = "";
    try {
      await bildschirm?.setzen(schalter.checked);
      schutzAn = schalter.checked;
    } catch {
      schutzHinweis = "Das hat nicht geklappt. Bitte versuche es noch einmal.";
    }
    schalter.checked = schutzAn;
  }

  // ---- invite
  let einladung: Einladung | undefined = $state();
  let einladungLaeuft = $state(false);
  let einladungFehler = $state("");
  /** What was copied last: "code", "link" or an open invite's id (feedback next to its button). */
  let kopiert = $state("");
  const einladungsLink = (code: string) => `${linkHerkunft()}/#einladung=${encodeURIComponent(code)}`;
  const link = $derived(einladung ? einladungsLink(einladung.code) : "");

  // Open invites (BA-16 T10, AE-02): revoke, copy the link of those created on this device.
  let offene: EigeneEinladung[] = $state([]);
  let offeneMax = $state(0);
  let offeneGeladen = $state(false);
  let zurueckziehenLaeuft = $state("");
  const ablaufText = (tag: number) =>
    new Date(tag * 86_400_000).toLocaleDateString("de-DE", { day: "numeric", month: "long", timeZone: "UTC" });

  async function offeneLaden() {
    try {
      const l = await konto.offeneEinladungen();
      offene = l.einladungen;
      offeneMax = l.max;
      offeneGeladen = true;
    } catch (f) {
      einladungFehler = fehlerText(f, "Die offenen Einladungen konnten nicht geladen werden.");
    }
  }
  $effect(() => {
    void offeneLaden();
  });

  async function einladen() {
    einladungLaeuft = true;
    einladungFehler = "";
    kopiert = "";
    try {
      einladung = await konto.einladungErstellen();
      await offeneLaden();
    } catch (f) {
      einladungFehler = fehlerText(f, "Die Einladung konnte nicht erstellt werden.");
    } finally {
      einladungLaeuft = false;
    }
  }

  async function kopieren(text: string, was: string) {
    try {
      await navigator.clipboard.writeText(text);
      kopiert = was;
    } catch {
      einladungFehler = "Kopieren nicht möglich. Bitte den Code markieren und kopieren.";
    }
  }

  async function zurueckziehen(e: EigeneEinladung) {
    zurueckziehenLaeuft = e.id;
    einladungFehler = "";
    try {
      await konto.einladungZurueckziehen(e.id);
      if (einladung?.id === e.id) einladung = undefined;
    } catch (f) {
      // Already used or expired: the list below is refreshed either way.
      if (!(f instanceof ApiFehler && f.code === "nicht_gefunden"))
        einladungFehler = fehlerText(f, "Die Einladung konnte nicht zurückgezogen werden.");
    } finally {
      zurueckziehenLaeuft = "";
      await offeneLaden();
    }
  }

  // ---- auto-lock
  const SPERRZEITEN = [
    { wert: 1, text: "1 Minute" },
    { wert: 5, text: "5 Minuten" },
    { wert: 15, text: "15 Minuten" },
    { wert: 30, text: "30 Minuten" },
    { wert: 60, text: "1 Stunde" },
    { wert: 0, text: "Nie" },
  ];
  // svelte-ignore state_referenced_locally
  let sperrMinuten = $state(konto.daten?.einstellungen.sperrMinuten ?? 15);

  // svelte-ignore state_referenced_locally
  const standard = konto.daten?.einstellungen.selbstloeschen ?? STANDARD_REGEL;
  let standardAnsehen = $state(standard.nachAnsehen);
  let standardUngesehen = $state(standard.ungesehen);
  async function standardSetzen() {
    await konto.einstellungenSetzen({
      selbstloeschen: { nachAnsehen: standardAnsehen, ungesehen: standardUngesehen },
    });
    void konto.nachrichten.fegen().catch(() => 0);
  }

  async function sperrzeitSetzen() {
    await konto.einstellungenSetzen({ sperrMinuten });
    sperrzeitGeaendert(sperrMinuten);
  }

  // ---- passphrase
  let alt = $state("");
  let neu = $state("");
  let neu2 = $state("");
  let passLaeuft = $state(false);
  let passMeldung = $state("");
  let passOk = $state(false);
  const st = $derived(staerke(neu));
  const passBereit = $derived(alt !== "" && st.stufe >= MINDESTSTUFE && neu === neu2 && !passLaeuft);

  async function passAendern(e: SubmitEvent) {
    e.preventDefault();
    if (!passBereit) return;
    passLaeuft = true;
    passMeldung = "";
    try {
      passOk = await konto.passphraseAendern(alt, neu);
      passMeldung = passOk ? "Passphrase geändert." : "Die bisherige Passphrase stimmt nicht.";
      if (passOk) alt = neu = neu2 = "";
    } catch {
      passOk = false;
      passMeldung = "Die Passphrase konnte nicht geändert werden.";
    } finally {
      passLaeuft = false;
    }
  }

  // ---- delete
  let loeschenOffen = $state(false);
  let bestaetigung = $state("");
  let loeschenLaeuft = $state(false);
  let loeschenFehler = $state("");

  async function loeschen() {
    if (bestaetigung !== konto.daten?.name) return;
    loeschenLaeuft = true;
    loeschenFehler = "";
    try {
      await konto.loeschen();
      geloescht();
    } catch (f) {
      loeschenFehler = fehlerText(f, "Das Konto konnte nicht gelöscht werden.");
    } finally {
      loeschenLaeuft = false;
    }
  }
</script>

<section class="einstellungen" aria-labelledby="einst-titel">
  <h1 id="einst-titel">Einstellungen</h1>

  <div class="karte">
    <h3>Benutzername</h3>
    <p class="name">{konto.daten?.name}</p>
    <p>Unter diesem Namen finden dich deine Kontakte. Er lässt sich nicht ändern.</p>
  </div>

  <h2>Geräte</h2>
  <div class="karte">
    <h3>Meine Geräte</h3>
    <p>Nutze dein Konto auf mehreren Geräten. Kontakte, Gruppen und Einstellungen bleiben überall gleich.</p>
    <div class="zeile">
      <button class="knopf zweit" type="button" onclick={geraeteOeffnen}>Geräte verwalten</button>
    </div>
  </div>

  <h2>Einladungen</h2>
  <div class="karte">
    <h3>Einladung erstellen</h3>
    <p>Mit einem Einladungscode kann sich jemand neu registrieren. Er gilt 7 Tage und nur einmal.</p>
    <div class="zeile abstand">
      <button class="knopf" type="button" onclick={einladen} disabled={einladungLaeuft}>
        {einladungLaeuft ? "Wird erstellt …" : einladung ? "Weitere Einladung erstellen" : "Einladung erstellen"}
      </button>
    </div>
    {#if einladungFehler}<p class="fehlertext" role="alert">{einladungFehler}</p>{/if}
    {#if einladung}
      <div class="einladung">
        <QrCode text={link} beschriftung="QR-Code der Einladung" />
        <div>
          <p class="code" aria-label="Einladungscode">{einladung.code}</p>
          <div class="zeile">
            <button class="knopf zweit" type="button" onclick={() => kopieren(einladung!.code, "code")}>Code kopieren</button>
            <button class="knopf zweit" type="button" onclick={() => kopieren(link, "link")}>Link kopieren</button>
            <span class="info gut" role="status">{kopiert === "code" ? "Code kopiert" : kopiert === "link" ? "Link kopiert" : ""}</span>
          </div>
        </div>
      </div>
    {/if}
  </div>
  {#if offeneGeladen}
    <div class="karte">
      <h3>Offene Einladungen</h3>
      <p>{offene.length} von {offeneMax} offen. Eine zurückgezogene Einladung kann niemand mehr nutzen.</p>
      {#if offene.length > 0}
        <ul class="offene">
          {#each offene as e (e.id)}
            <li>
              <div>
                <span class="code klein-code" translate="no">{e.code ?? "Auf einem anderen Gerät erstellt"}</span>
                <span class="leise">gültig bis {ablaufText(e.ablauf_tag)}</span>
              </div>
              <div class="zeile">
                {#if e.code}
                  <button class="knopf zweit klein" type="button" onclick={() => kopieren(einladungsLink(e.code!), e.id)}>Link kopieren</button>
                {/if}
                <button class="knopf gefahr klein" type="button" onclick={() => zurueckziehen(e)} disabled={zurueckziehenLaeuft !== ""}>
                  {zurueckziehenLaeuft === e.id ? "Wird zurückgezogen …" : "Zurückziehen"}
                </button>
                {#if kopiert === e.id}<span class="info gut" role="status">Link kopiert</span>{/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {:else if !einladungFehler}
    <Skelett text="Offene Einladungen werden geladen" anzahl={1} />
  {/if}

  <h2>Sicherheit</h2>
  <div class="karte">
    <h3>App-Version</h3>
    <p>Die App läuft nur in einer signierten, geprüften Version. Prüfwerte aller Versionen sind veröffentlicht.</p>
    <div class="zeile">
      <button class="knopf zweit" type="button" onclick={versionenOeffnen}>Versionen anzeigen</button>
    </div>
  </div>
  <div class="karte">
    <h3>Datenschutz und Impressum</h3>
    <p>Was der Server speichert, welche Dienstleister beteiligt sind und wie du alles löschst.</p>
    <div class="zeile">
      <a class="knopf zweit" href={`${konto.p.art === "nativ" ? linkHerkunft() : ""}/datenschutz.html`} target="_blank" rel="noopener noreferrer">Datenschutzerklärung</a>
      <a class="knopf zweit" href={`${konto.p.art === "nativ" ? linkHerkunft() : ""}/impressum.html`} target="_blank" rel="noopener noreferrer">Impressum</a>
    </div>
  </div>
  <div class="karte">
    <h3>Sicherheitsprüfung</h3>
    <p>KI-gestützte Sicherheitsprüfung, kein professionelles Audit.</p>
    <div class="zeile">
      <button class="knopf zweit" type="button" onclick={sicherheitOeffnen}>Mehr zur Sicherheit</button>
    </div>
  </div>
  <div class="karte">
    <div class="feld">
      <label for="sperrzeit">Automatisch sperren nach</label>
      <select id="sperrzeit" bind:value={sperrMinuten} onchange={sperrzeitSetzen}>
        {#each SPERRZEITEN as s (s.wert)}<option value={s.wert}>{s.text}</option>{/each}
      </select>
      <p class="info">Ohne Bedienung sperrt sich die App; zum Öffnen brauchst du die Passphrase oder deinen Passkey.</p>
    </div>
  </div>
  <PasskeyKarte {konto} />

  {#if bildschirm}
    <div class="karte">
      <h3>Bildschirmschutz</h3>
      <label class="schalter">
        <input type="checkbox" role="switch" checked={schutzAn} onchange={schutzUmschalten} data-test="bildschirmschutz" />
        <span>Bildschirmfotos und Aufnahmen verhindern</span>
      </label>
      <p>Die App erscheint dann auch in der Übersicht der geöffneten Apps nur als leere Fläche.</p>
      {#if schutzHinweis}<p class="fehlertext" role="alert">{schutzHinweis}</p>{/if}
    </div>
  {/if}

  <div class="karte">
    <h3>Benachrichtigungen</h3>
    {#if pushMoeglich}
      <label class="schalter">
        <input type="checkbox" role="switch" checked={pushAn} disabled={pushLaeuft} onchange={pushUmschalten} />
        <span>Auf diesem Gerät benachrichtigen</span>
      </label>
      <p>Du siehst nur „Neue Nachricht“ – ohne Absender und Inhalt. Wer geschrieben hat, siehst du erst in der App.</p>
      <p class="push-hinweis" role="note">Benachrichtigungen laufen über Apple bzw. Google, im Browser über den Push-Dienst deines Browsers. Diese
      Dienste sehen, dass und wann dein Gerät eine Benachrichtigung bekommt – nicht von wem und nicht den Inhalt.</p>
      <p>Ohne Benachrichtigungen holt der Chat neue Nachrichten nur ab, solange er geöffnet ist – du erfährst
      dann erst beim nächsten Öffnen davon.</p>
    {:else}
      <p>Dieser Browser unterstützt keine Benachrichtigungen. Auf dem iPhone geht es, wenn du die App zum Home-Bildschirm hinzufügst.</p>
    {/if}
    {#if pushHinweis}<p class="fehlertext" role="alert">{pushHinweis}</p>{/if}
  </div>

  <div class="karte">
    <h3>Lesebestätigungen</h3>
    <label class="schalter">
      <input type="checkbox" role="switch" checked={quittungenAn} onchange={quittungenUmschalten} data-test="quittungen" />
      <span>Lesebestätigungen und „tippt“ senden und sehen</span>
    </label>
    <p>Hat einer von euch sie aus, sehen beide keine. In jedem Chat kannst du etwas anderes festlegen.</p>
    <p>{GRUPPENHINWEIS}</p>
    {#if quittungenFehler}<p class="fehlertext" role="alert">{quittungenFehler}</p>{/if}
  </div>

  <div class="karte">
    <h3>Selbstlöschung</h3>
    <p>Standard für alle Chats ohne eigene Einstellung. Im Chat kannst du für euch beide etwas anderes festlegen.</p>
    <div class="formular abstand">
      <div class="feld">
        <label for="standard-ansehen">Nach dem Lesen löschen nach</label>
        <select id="standard-ansehen" bind:value={standardAnsehen} onchange={standardSetzen}>
          {#each NACH_ANSEHEN_WAHL as w (w)}<option value={w}>{dauerText(w)}</option>{/each}
        </select>
      </div>
      <div class="feld">
        <label for="standard-ungesehen">Ungelesen löschen nach</label>
        <select id="standard-ungesehen" bind:value={standardUngesehen} onchange={standardSetzen}>
          {#each UNGESEHEN_WAHL as w (w)}<option value={w}>{dauerText(w)}</option>{/each}
        </select>
      </div>
    </div>
  </div>

  <div class="karte">
    <h3>Passphrase ändern</h3>
    <form class="formular abstand" onsubmit={passAendern}>
      <div class="feld">
        <label for="pass-alt">Bisherige Passphrase</label>
        <input id="pass-alt" type="password" bind:value={alt} autocomplete="current-password" />
      </div>
      <div class="feld">
        <label for="pass-neu">Neue Passphrase</label>
        <input id="pass-neu" type="password" bind:value={neu} autocomplete="new-password" aria-describedby="pass-neu-info" />
        <p id="pass-neu-info" class="info" class:gut={st.stufe === 3} class:schlecht={neu !== "" && st.stufe <= 1}>
          {neu === "" ? `Mindestens ${MINDESTLAENGE} Zeichen.` : st.text}
        </p>
      </div>
      <div class="feld">
        <label for="pass-neu2">Neue Passphrase wiederholen</label>
        <input id="pass-neu2" type="password" bind:value={neu2} autocomplete="new-password"
          aria-invalid={neu2 !== "" && neu !== neu2} />
        {#if neu2 !== "" && neu !== neu2}<p class="info schlecht">Die Passphrasen stimmen nicht überein.</p>{/if}
      </div>
      {#if passMeldung}<p class="info" class:gut={passOk} class:schlecht={!passOk} role="status">{passMeldung}</p>{/if}
      <div class="zeile">
        <button class="knopf" type="submit" disabled={!passBereit}>
          {passLaeuft ? "Wird geändert …" : "Passphrase ändern"}
        </button>
      </div>
    </form>
  </div>

  <h2>Konto</h2>
  <div class="karte gefahrzone">
    <h3>Konto löschen</h3>
    <p>Löscht dein Konto auf dem Server und alle Daten auf diesem Gerät. Das lässt sich nicht rückgängig machen.</p>
    {#if !loeschenOffen}
      <div class="zeile abstand">
        <button class="knopf zweit" type="button" onclick={() => (loeschenOffen = true)}>Konto löschen …</button>
      </div>
    {:else}
      <div class="feld abstand">
        <label for="loeschen-name">Zur Bestätigung deinen Benutzernamen eingeben</label>
        <input id="loeschen-name" bind:value={bestaetigung} autocomplete="off" autocapitalize="off" spellcheck="false" />
      </div>
      {#if loeschenFehler}<p class="fehlertext" role="alert">{loeschenFehler}</p>{/if}
      <div class="zeile abstand">
        <button class="knopf gefahr" type="button" onclick={loeschen}
          disabled={bestaetigung !== konto.daten?.name || loeschenLaeuft}>
          {loeschenLaeuft ? "Wird gelöscht …" : "Endgültig löschen"}
        </button>
        <button class="knopf zweit" type="button" onclick={() => { loeschenOffen = false; bestaetigung = ""; }}>Abbrechen</button>
      </div>
    {/if}
  </div>
</section>

<style>
  .schalter { display: flex; gap: .6rem; align-items: center; cursor: pointer; min-height: 44px; }
  .schalter input { width: 1.25rem; height: 1.25rem; margin: 0; flex: none; accent-color: var(--akzent); }
  .einstellungen { display: grid; gap: .75rem; max-width: 40rem; }
  .einstellungen h2 { margin: 1.5rem 0 0; }
  .einstellungen h1 { margin-bottom: .25rem; }
  .name { font-size: 1.2rem; font-weight: 700; color: var(--text) !important; }
  .abstand { margin-top: .9rem; }
  .offene { list-style: none; padding: 0; margin: .75rem 0 0; display: grid; gap: .75rem; }
  .offene li { display: grid; gap: .4rem; padding-top: .75rem; border-top: 1px solid var(--rand); }
  .offene li > div:first-child { display: flex; flex-direction: column; gap: .15rem; }
  .klein-code { font-family: ui-monospace, monospace; font-size: .85rem; overflow-wrap: anywhere; }
  .leise { color: var(--leise); font-size: .9rem; }
  .einladung { display: grid; gap: 1rem; margin-top: 1rem; align-items: start; }
  .code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 1.05rem;
    color: var(--text) !important; letter-spacing: .04em; user-select: all; margin-bottom: .5rem !important;
  }
  select {
    font: inherit; color: var(--text); background: var(--fl);
    border: 1px solid var(--feld-rand); border-radius: var(--radius);
    padding: .55rem .75rem; min-height: 44px; max-width: 16rem;
  }
  .gefahrzone { border-color: var(--gefahr); }
  @media (min-width: 40rem) {
    .einladung { grid-template-columns: 15rem minmax(0, 1fr); }
  }
  .push-hinweis { color: var(--text); border-left: 3px solid var(--akzent); padding-left: .6rem; }
</style>
