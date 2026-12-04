import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { initSync, spikeRundlauf } from "./pkg/kern.js";

describe("kern (wasm)", () => {
  it("runs the PQXDH + SPQR round trip", () => {
    initSync({ module: readFileSync(new URL("./pkg/kern_bg.wasm", import.meta.url)) });
    expect(spikeRundlauf(Date.now())).toMatch(/^ok: 4 messages/);
  });
});
