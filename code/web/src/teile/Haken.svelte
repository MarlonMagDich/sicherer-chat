<script lang="ts">
  // Delivery state of an own message (AE-23): one tick sent, two ticks delivered, two ticks in a
  // filled badge read. The state is also there as text for screen readers.
  export type Sendezustand = "wird_gesendet" | "gesendet" | "zugestellt" | "gelesen";
  let { zustand }: { zustand: Sendezustand } = $props();
  const TEXT: Record<Sendezustand, string> = {
    wird_gesendet: "wird gesendet",
    gesendet: "gesendet",
    zugestellt: "zugestellt",
    gelesen: "gelesen",
  };
</script>

<span class="haken" class:gelesen={zustand === "gelesen"} title={TEXT[zustand]} data-haken={zustand}>
  {#if zustand !== "wird_gesendet"}
    <svg viewBox="0 0 20 12" width="20" height="12" aria-hidden="true" focusable="false">
      <path d={zustand === "gesendet" ? "M5 6.5 8.5 10 15 2.5" : "M1.5 6.5 5 10 11.5 2.5M8.5 9 9.5 10 16.5 2.5"} />
    </svg>
  {/if}
  <span class="unsichtbar">{TEXT[zustand]}</span>
</span>

<style>
  .haken { position: relative; display: inline-flex; vertical-align: -1px; }
  svg { fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .gelesen { background: var(--knopf-text); color: var(--knopf); border-radius: 999px; padding: 1px 4px; opacity: 1; }
  .unsichtbar {
    position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap;
  }
</style>
