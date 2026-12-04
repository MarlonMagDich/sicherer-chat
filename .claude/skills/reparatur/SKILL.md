---
name: reparatur
description: "Repair after the quality gate: fix red check commands and findings of severity hoch/kritisch from the last \"Prüflauf\" block."
---

# Repair after the gate

1. Read only the last „Prüflauf“ block (section „Prüfung“/"Review" of `bauabschnitte/BA-xx.md` or `fehler/FE-xx.md`) and the lines it names (`grep -n`, line ranges).
2. Red check commands (`qualitaet.befehle` in `projekt.yaml`, run in `code/`): rerun the failing one alone first; a fix-and-rerun loop goes to `test-laeufer`. Green on rerun without a change: note it, fix nothing.
3. Fix findings of severity `hoch` and `kritisch` in order, each with the smallest change and, for code, a test; commit each as `BA-xx/R: …` or `FE-xx/R: …`. Leave `mittel`/`gering`/`info` to the admin's decision at the gate.
4. Run the full check commands once at the end.
5. One line per fixed finding in "Result" (bug: under "Fix"/„Behebung“), `status: pruefung`, commit, stop.
