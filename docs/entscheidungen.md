# Decisions

| ID | Decision | Date |
|---|---|---|
| D-01 | Access: registration by invite only; keep a switch to open it to everyone later (admin: „Nur mit Einladung, aber offen halten für Offen für alle im späteren Verlauf“) | 2026-12-04 |
| D-02 | Self-destruct default: 1 day after viewing, 4 days if not viewed; default and per-chat value changeable (admin: „1 Tag, nachdem man sie angesehen hat. 4 Tage, wenn man sie nicht ansieht. Bei beidem lässt sich der Standard sowie pro Chat die Zahl ändern.“) | 2026-12-04 |
| D-03 | Groups in v1 as pairwise sessions (own solution, fully PQ), max 50 members | 2026-12-04 |
| D-04 | Images and files in v1, max 25 MB per file | 2026-12-04 |
| D-05 | Web app (PWA) first; native apps later | 2026-12-04 |
| D-06 | Undelivered items stay on the server at most 4 days | 2026-12-04 |
| D-07 | Hosting: own container in the Werkstatt behind the reverse proxy, domain chat.marlonmagdich.de | 2026-12-04 |
| D-08 | No external audit for now; do not market as audited/„100 % sicher“ | 2026-12-04 |
| D-09 | Crypto: hybrid X25519 + ML-KEM-768 (KEM), Ed25519 + ML-DSA (signatures), versioned protocol for crypto agility; no RSA | 2026-12-04 |
