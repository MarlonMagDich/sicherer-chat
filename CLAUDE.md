# Sicherer Chat

Ende-zu-Ende- und quantensicher verschlüsselter Chat mit Kontakten unter chat.marlonmagdich.de

## Entry Points
- Profile and concept: `docs/konzept.md` · Decisions: `docs/entscheidungen.md` · Knowledge: `docs/wissen.md`
- Construction sections: `bauabschnitte/BA-xx.md` (format: header data + task checkboxes + result)
- Code lives exclusively under `code/`.

## Work rules (T-15)
- Terse output: no recaps, no restating the plan, no filler; report outcomes in a line or two.
- Batch independent tool calls in one turn; combine reads (one `grep -n`/`sed -n` over several files).
- No whole-file dumps (`cat`, `cat -n`): `grep -n` and line ranges; screenshots only via the subagent `bild-pruefer` (text verdict).
- Edit with the smallest unique anchor; no whole-file rewrites, no heredoc or script edits of existing files.
- Verify flags and APIs (`--help`, source) instead of guessing.
- Up to two tool calls and short output: directly; three or more tool calls or long output: `Explore`, `test-laeufer`, `log-leser`; wait, never poll. Never call `claude -p` once per file.
- While working run only the affected tests with a quiet reporter; the full check commands once before the Result.
- After each task tick it and commit as `BA-xx/Tyy: <short>`. Never change completed sections; follow-up work goes into a new one.
- Deploy only with `werkstatt deployen` (mirrors the main branch), never by hand from a branch or worktree (FE-09). Code changes only under `code/`.
- Keep the profile in `docs/konzept.md` current; insights that save work go briefly into `docs/wissen.md`.

## Skills (load on demand)
`fehlermeldung` (bug report, takes precedence) · `aenderungswunsch` (change request, D-22) · `reparatur` (repair after the gate) · `browserpruefung` (UI check without screenshots in the session) · `ergebnis` (writing the Result at the end).

# Compact instructions
Keep: section and current task, open tasks, open errors and failing tests, changed files (one line each), decisions made. Drop: file contents, old test and command output, used search results.
