import { describe, expect, it } from "vitest";
import { releaseLink, versionslisteLesen } from "./aktualisierung";

describe("Versionsliste vom Server (PC-08)", () => {
  it("lässt nur Links auf die GitHub-Releases dieses Repositorys zu", () => {
    const gut = "https://github.com/MarlonMagDich/sicherer-chat/releases/tag/v1.2.0";
    expect(releaseLink(gut)).toBe(gut);
    for (const url of [
      "http://github.com/MarlonMagDich/sicherer-chat/releases/tag/v1.2.0",
      "https://github.com.boese.example/MarlonMagDich/sicherer-chat/releases/tag/v1",
      "https://boese@github.com/MarlonMagDich/sicherer-chat/releases/tag/v1",
      "https://github.com/andere/sicherer-chat/releases/tag/v1",
      "https://github.com/MarlonMagDich/sicherer-chat/releases/../../../andere/x",
      "https://github.com/MarlonMagDich/sicherer-chat-boese/releases/tag/v1",
      "javascript:alert(1)",
      "kein link",
      42,
    ]) {
      expect(releaseLink(url), String(url)).toBeUndefined();
    }
  });

  it("verwirft unvollständige Einträge", () => {
    const e = { version: "1.0.0", datum: "2026-12-01", commit: "abc", manifest: "00", notizen: ["x"], release: "https://x" };
    expect(versionslisteLesen([e, { ...e, commit: 5 }, { ...e, notizen: "x" }, null])).toEqual([e]);
    expect(versionslisteLesen({})).toEqual([]);
  });
});
