<script lang="ts">
  // Short tutorial right after registration (BA-16 T08, AE-01): adding people and writing.
  // Shown once; the flag `einfuehrungOffen` lives in the encrypted store.
  interface Props {
    name: string;
    fertig: () => void;
  }
  let { name, fertig }: Props = $props();

  const SEITEN = 3;
  let seite = $state(0);
</script>

<section class="einfuehrung" aria-labelledby="einf-titel" aria-roledescription="Einführung">
  <p class="schritte" aria-live="polite">Schritt {seite + 1} von {SEITEN}</p>
  {#if seite === 0}
    <h1 id="einf-titel">Willkommen{name ? `, ${name}` : ""}!</h1>
    <p>Dein Konto ist fertig. In zwei kurzen Schritten zeigen wir dir, wie du Leute hinzufügst und schreibst.</p>
  {:else if seite === 1}
    <h1 id="einf-titel">Leute hinzufügen</h1>
    <p>Öffne unten <strong>Kontakte</strong> und wähle unter „Kontakt hinzufügen“:</p>
    <ul>
      <li><strong>Persönlich (QR)</strong> – ihr scannt gegenseitig eure QR-Codes. Am sichersten, weil ihr euch dabei
        seht.</li>
      <li><strong>Per Benutzername</strong> – du schickst eine Anfrage, die dein Kontakt annehmen oder ablehnen kann.</li>
      <li><strong>Per Einladungscode</strong> – du schickst einen Code oder Link, zum Beispiel per Nachricht.</li>
    </ul>
  {:else}
    <h1 id="einf-titel">Schreiben</h1>
    <ul>
      <li>Tippe in <strong>Chats</strong> auf einen Kontakt, schreib unten deine Nachricht und tippe auf
        <strong>Senden</strong>. Bilder und Dateien schickst du über <strong>Anhang</strong>.</li>
      <li>Mit <strong>Neue Gruppe</strong> schreibst du mit bis zu 50 Leuten.</li>
      <li>Nachrichten löschen sich von selbst: standardmäßig einen Tag nach dem Ansehen. Das kannst du in den
        Einstellungen und für jeden Chat ändern.</li>
    </ul>
  {/if}

  <div class="zeile aktionen">
    {#if seite < SEITEN - 1}
      <button class="knopf" type="button" onclick={() => seite++}>Weiter</button>
    {:else}
      <button class="knopf" type="button" onclick={fertig}>Los geht’s</button>
    {/if}
    {#if seite > 0}
      <button class="knopf zweit" type="button" onclick={() => seite--}>Zurück</button>
    {/if}
  </div>
</section>

<style>
  .einfuehrung { max-width: 32rem; }
  .schritte { color: var(--leise); font-size: .9rem; margin: 0 0 .25rem; }
  ul { padding-left: 1.2rem; }
  li { margin: .6rem 0; }
  .aktionen { margin-top: 1.25rem; }
</style>
