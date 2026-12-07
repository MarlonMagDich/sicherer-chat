<script lang="ts">
  // „Sicherheit“ (BA-13 T10, D-08/D-18): how the chat is protected, what the server still
  // sees, and the honest status of the review – an AI-assisted review, no professional audit.
  import { onMount } from "svelte";

  // Opened from far down in „Einstellungen“: start at the top.
  onMount(() => scrollTo({ top: 0, behavior: "instant" }));

  interface Props {
    zurueck: () => void;
  }
  let { zurueck }: Props = $props();
</script>

<section class="sicherheit-info" aria-labelledby="sicherheit-titel">
  <div class="zeile">
    <button class="knopf zweit klein" type="button" onclick={zurueck}>Zurück</button>
  </div>
  <h1 id="sicherheit-titel">Sicherheit</h1>

  <div class="karte">
    <h3>KI-gestützte Sicherheitsprüfung, kein professionelles Audit</h3>
    <p>
      Vor dem Start hat ein Team aus KI-Agenten das System anhand eines schriftlichen Bedrohungsmodells geprüft.
      Gefundene Schwachstellen wurden behoben oder mit Begründung als Restrisiko festgehalten.
    </p>
    <p class="leise">Ein unabhängiges, professionelles Audit hat nicht stattgefunden.</p>
  </div>

  <div class="karte">
    <h3>So wird geschützt</h3>
    <ul>
      <li>Ende-zu-Ende-Verschlüsselung mit dem Standardprotokoll MLS (RFC 9420); nur eure Geräte können Nachrichten lesen.</li>
      <li>Schlüsselaustausch hybrid aus X25519 und ML-KEM-768, damit spätere Quantencomputer mitgeschnittene Nachrichten nicht entschlüsseln können.</li>
      <li>Konten und Geräte sind zusätzlich mit ML-DSA-65 unterschrieben. Die Signaturen einzelner Nachrichten sind vorerst klassisch (Ed25519).</li>
      <li>Mit der Sicherheitsnummer oder dem QR-Code prüfst du, dass du wirklich mit deinem Kontakt schreibst.</li>
    </ul>
  </div>

  <div class="karte">
    <h3>Was der Server sieht</h3>
    <p>
      Der Server kann Nachrichten und Dateien nicht lesen. Er sieht aber Benutzernamen, wann und wie viel übertragen
      wird und welches Gerät welche Postfächer abruft.
    </p>
  </div>
</section>

<style>
  .sicherheit-info { display: grid; gap: .75rem; }
  .zeile { display: flex; gap: .5rem; }
  h1 { margin: .25rem 0 0; }
  ul { margin: .25rem 0 0; padding-left: 1.2rem; display: grid; gap: .35rem; color: var(--leise); }
  .leise { color: var(--leise); margin: 0; }
  .klein { min-height: 40px; padding: .35rem .8rem; }
</style>
