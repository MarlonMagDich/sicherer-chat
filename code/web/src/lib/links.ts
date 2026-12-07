// Links in messages (R-13): shown as text with a plain anchor (`rel="noopener noreferrer"`), never
// fetched, no previews. Only http(s) targets become anchors; everything else stays text.

export type Teil = { text: string; href?: string };

// A link ends at invisible format characters (`\p{Cf}`: bidi controls, zero-width), so they never
// become part of the target or the anchor text (PC-10); the anchor is bidi-isolated (Chat.svelte).
const MUSTER = /\b(?:https?:\/\/|www\.)[^\s<>"\p{Cf}]+/giu;
/** Trailing punctuation that usually ends a sentence, not the link. */
const ENDE = /[.,:;!?)\]}'"»“”]+$/u;

export function textTeile(text: string): Teil[] {
  const teile: Teil[] = [];
  let pos = 0;
  for (const m of text.matchAll(MUSTER)) {
    let link = m[0];
    const rest = ENDE.exec(link)?.[0] ?? "";
    link = link.slice(0, link.length - rest.length);
    const start = m.index ?? 0;
    const href = /^www\./iu.test(link) ? `https://${link}` : link;
    let gueltig = false;
    try {
      const u = new URL(href);
      gueltig = (u.protocol === "https:" || u.protocol === "http:") && u.hostname.includes(".");
    } catch {
      gueltig = false;
    }
    if (!gueltig || !link) continue;
    if (start > pos) teile.push({ text: text.slice(pos, start) });
    teile.push({ text: link, href });
    pos = start + link.length;
  }
  if (pos < text.length) teile.push({ text: text.slice(pos) });
  return teile;
}
