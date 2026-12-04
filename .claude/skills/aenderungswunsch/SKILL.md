---
name: aenderungswunsch
description: "Handle a change request (aenderungen/AE-xx.md, D-22) that arrives in the session or by short prompt; case A build now, case B queue for planning."
---

# Change request (D-22)

A request lives in `aenderungen/AE-xx.md` (header data `status: offen`). If it arrives via short prompt or you receive it directly in the session, decide as follows (if the file is missing, create it first: next free number, `status: offen`, `eingang: <datum>`, text under "## Wunsch" (Request), commit):
- **Case A – build immediately**, only if all of the following hold: it affects only things the current section builds; it changes neither the concept, requirements (R-xx), decisions, nor other construction sections; it is roughly one task in size. Then append a new task `- [ ] Txx – AE-xx: …` at the end of the task list and work through it in order; in `AE-xx.md` set `status: eingearbeitet` and `umgesetzt_in: BA-yy/Txx`.
- **Case B – otherwise:** build nothing; in `AE-xx.md` set `status: planung` and under "## Umsetzung" (Implementation) add one line stating which point is violated; continue the section normally. The steering service queues a planning run after the section ends.
- **In a planning run:** incorporate the request into the planning; adjust the concept and unfinished sections; for completed sections create follow-up work sections; in `AE-xx.md` set `status: eingearbeitet` and list the affected sections under `umgesetzt_in`.
- Never rewrite ticked tasks; a rework is always a new task. One commit per change request, `AE-xx: …`.
