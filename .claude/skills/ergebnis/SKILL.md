---
name: ergebnis
description: "Write the \"Result\" section („Ergebnis“) at the end of a construction section, then set status pruefung, commit and stop."
---

# Writing the Result

- Before writing: run the full check commands (`qualitaet.befehle`) once; report exactly what ran and its outcome (never report anything not executed as passed).
- Short, per task one line: done, open, notes for the next section; numbers instead of prose; name changed files only where it helps.
- Access entries only by name (e.g. `lxc-101`), never a value.
- No "For the admin" list of executable steps. Instead:
  - "Done after acceptance": what the steering service does automatically (e.g. self-deploy, restart).
  - "Needs the admin": only credentials you lack, physical access or decisions; omit if empty.
- Then set `status: pruefung` in the header, commit as `BA-xx: Result` and stop.
