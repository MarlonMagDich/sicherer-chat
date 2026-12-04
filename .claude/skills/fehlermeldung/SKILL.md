---
name: fehlermeldung
description: "Handle a bug report (fehler/FE-xx.md) from a short prompt, a bug run or the chat; bugs take precedence over everything else."
---

# Bug report

A reported bug lives in `fehler/FE-xx.md` (header data `art: fehler`, `status`, `bezug: BA-xx` optional, `behoben_in`). Bugs take precedence over everything else. If one arrives via short prompt, in the bug run, or the admin writes it directly into the session, the following applies (if the file is missing, create it first: next free number, `status: offen`, `eingang: <datum>`, text under "## Beschreibung" (Description), commit):
- Complete the running task cleanly or pause at a safe point, then address the bug first: `status: in_arbeit`, reproduce it, find the cause, fix it specifically, add a test that covers it, check commands green.
- In `FE-xx.md` under "## Behebung" (Fix) briefly record cause, change and tests; under `behoben_in` the commits; `status: pruefung`. No bug or not reproducible: `status: verworfen` with justification. Commits as `FE-xx: …`.
- `status: behoben` is set only by the steering service: after `status: pruefung` it reviews the fix (quality gate as for construction sections; findings block under "## Prüfung" (Review) of the FE file; for "hoch"/"kritisch" (high/critical) a repair bug run follows). Depending on the `fehler_abnahme` switch, the session then waits for the admin's acceptance (follow-up questions and further bugs come in the same chat), or the steering service sets `behoben` itself. What the run's task says about this applies.
- Never change completed construction sections: the bug file is the follow-up work. If the fix needs new tasks beyond the bug, create a follow-up work section and name it in `FE-xx.md`.
- In the running construction section: continue normally afterwards; do not rewrite ticked tasks.
