<script lang="ts">
  // QR code as plain SVG (no canvas, no data: URI – strict CSP). Always dark on light with a
  // quiet zone of 4 modules so phone cameras read it in both colour schemes.
  import qrcode from "qrcode-generator";

  interface Props {
    text: string;
    beschriftung: string;
  }
  let { text, beschriftung }: Props = $props();

  const RAND = 4;
  const qr = $derived.by(() => {
    const q = qrcode(0, "M");
    q.addData(text);
    q.make();
    const n = q.getModuleCount();
    let d = "";
    for (let y = 0; y < n; y++) {
      for (let x = 0; x < n; x++) if (q.isDark(y, x)) d += `M${x + RAND} ${y + RAND}h1v1h-1z`;
    }
    return { groesse: n + 2 * RAND, d };
  });
</script>

<svg class="qr" viewBox="0 0 {qr.groesse} {qr.groesse}" role="img" aria-label={beschriftung} shape-rendering="crispEdges">
  <rect width={qr.groesse} height={qr.groesse} fill="#ffffff" />
  <path d={qr.d} fill="#000000" />
</svg>

<style>
  .qr { display: block; width: 100%; max-width: 15rem; height: auto; border-radius: var(--radius); }
</style>
