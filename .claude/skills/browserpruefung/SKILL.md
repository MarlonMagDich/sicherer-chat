---
name: browserpruefung
description: "Check a web UI change in a real browser (Chromium) without loading screenshots into the main session."
---

# Browser check

1. Run `/srv/werkstatt/werkzeuge/browser_pruefung --ziel <scratchpad>/browser --start '<start command with {port}>' --cwd code --seite <page> [--seite …]` (for the Werkstatt website: `--werkstatt-web <project folder>`). It opens each page at 390×844 and 1280×800 and prints JSON: console errors, failed requests, overflow, screenshot paths; rc 0 green, 1 red, 2 not run.
2. Judge the JSON directly; fix console errors, failed requests and overflow first.
3. Never read a screenshot in the main session (≈ 1–2 k tokens each, kept for every later request). If the look must be judged, give all screenshot paths and the exact question to the subagent `bild-pruefer` in one call; it returns a short text verdict.
4. The quality gate runs its own browser check (`qualitaet.browser`); this skill is for checking during work.
