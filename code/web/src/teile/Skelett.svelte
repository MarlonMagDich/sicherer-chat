<script lang="ts">
  // Tiles in the shape of what is loading (AE-23) instead of a „Laden…“ text: list rows, chat
  // bubbles or a square (QR code, image). Screen readers get one status text.
  interface Props {
    art?: "liste" | "blasen" | "flaeche";
    anzahl?: number;
    /** What is loading, for screen readers. */
    text: string;
  }
  let { art = "liste", anzahl = 4, text }: Props = $props();
  const BREITEN = ["45%", "60%", "35%", "52%"];
</script>

<div class="skelett" role="status" data-test="skelett">
  <span class="unsichtbar">{text}</span>
  {#if art === "flaeche"}
    <div class="skelett-flaeche" aria-hidden="true"></div>
  {:else}
    {#each { length: anzahl }, i (i)}
      {#if art === "blasen"}
        <div class="skelett-blase" aria-hidden="true"></div>
      {:else}
        <div class="skelett-kachel" aria-hidden="true">
          <div class="skelett-balken" style:width={BREITEN[i % 4]}></div>
          <div class="skelett-balken" style:width={BREITEN[(i + 1) % 4]}></div>
        </div>
      {/if}
    {/each}
  {/if}
</div>

<style>
  .unsichtbar {
    position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap;
  }
</style>
