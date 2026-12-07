import { describe, expect, it } from "vitest";
import { textTeile } from "./links";

describe("Links (R-13)", () => {
  it("http(s) und www. werden Anker, Satzzeichen bleiben Text", () => {
    expect(textTeile("Schau: https://example.org/a?b=1. Und www.test.de!")).toEqual([
      { text: "Schau: " },
      { text: "https://example.org/a?b=1", href: "https://example.org/a?b=1" },
      { text: ". Und " },
      { text: "www.test.de", href: "https://www.test.de" },
      { text: "!" },
    ]);
  });

  it("andere Schemata und HTML bleiben reiner Text", () => {
    expect(textTeile("javascript:alert(1) <b>x</b> ftp://a.b")).toEqual([{ text: "javascript:alert(1) <b>x</b> ftp://a.b" }]);
    expect(textTeile("http://localhost")).toEqual([{ text: "http://localhost" }]);
    expect(textTeile("")).toEqual([]);
  });

  it("PC-10: unsichtbare Formatzeichen werden nie Teil eines Links", () => {
    expect(textTeile("https://bank.example\u202E/moc.liame")).toEqual([
      { text: "https://bank.example", href: "https://bank.example" },
      { text: "\u202E/moc.liame" },
    ]);
    const teile = textTeile("www.a\u200Bb.de \u2066https://x.de/\u2069");
    for (const t of teile) if (t.href) expect(t.href + t.text).not.toMatch(/\p{Cf}/u);
  });
});
