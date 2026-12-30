#!/usr/bin/env python3
"""Gate before every macOS job (D-42, FE-11): exit 0 only if Android is green for the commit.

For each required workflow the newest run for the commit decides; the run of another commit counts only
if nothing but iOS files or project notes differ (NUR_IOS, NOTIZEN). Red, cancelled, running or missing -> exit 1.
Needs `gh` (GH_TOKEN with actions: read) and a full git history."""
import argparse
import json
import subprocess
import sys

TESTS, RELEASE = "android-tests.yml", "android.yml"
KEIN_LAUF = "kein Lauf mit diesem Android-Stand, bitte zuerst starten"
# Only these changes may reuse the run of another commit; anything else needs its own Android run.
NUR_IOS = ("code/ios/", "code/build/ios", ".github/workflows/ios.yml", ".github/workflows/ios-tests.yml")
# Project notes: neither built nor checked (the Werkstatt commits a status after every run).
NOTIZEN = ("docs/", "bauabschnitte/", "fehler/", "aenderungen/", "aufgaben/", "ideen/")


def urteil(laeufe, gleich):
    """laeufe: runs of one workflow, newest first; gleich(sha) -> same state for Android? -> (ok, text)"""
    for lauf in laeufe:
        if gleich(lauf["head_sha"]):
            ort = f"Lauf {lauf['id']} ({lauf['head_sha'][:7]})"
            if lauf["status"] != "completed":
                return False, f"{ort} läuft noch"
            return lauf["conclusion"] == "success", f"{ort}: {lauf['conclusion']}"
    return False, KEIN_LAUF


def entscheide(nebenzweig, laeufe_von, gleich):
    """-> [(workflow, ok, text)]; both workflows must be green, also for tests only.

    Outside main `android.yml` (the Play release) does not run, and Android-Tests builds the app there
    (D-42): only a missing release run is accepted, a red or unfinished one still refuses."""
    ergebnis = [(w, *urteil(laeufe_von(w), gleich)) for w in (TESTS, RELEASE)]
    if nebenzweig and ergebnis[1][2] == KEIN_LAUF:
        ergebnis[1] = (RELEASE, True, "kein Lauf, außerhalb von main nicht nötig (D-42)")
    return ergebnis


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def gleicher_stand(commit, wurzel):
    def gleich(sha):
        if git("-C", wurzel, "cat-file", "-e", f"{sha}^{{commit}}").returncode:
            git("-C", wurzel, "fetch", "--quiet", "origin", sha)  # e.g. a deleted branch
        # --no-renames: a file moved from shared code to iOS shows up with its old path too.
        aus = git("-C", wurzel, "diff", "--name-only", "--no-renames", "-z", sha, commit)
        dateien = aus.stdout.split("\0")[:-1]
        return aus.returncode == 0 and all(d.startswith(NUR_IOS + NOTIZEN) for d in dateien)
    return gleich


def laeufe_von(workflow):
    aus = subprocess.run(["gh", "api", f"repos/{{owner}}/{{repo}}/actions/workflows/{workflow}/runs?per_page=100"],
                         capture_output=True, text=True)
    if aus.returncode:
        sys.exit(f"GitHub-Abfrage fehlgeschlagen: {aus.stderr.strip()}")
    return json.loads(aus.stdout)["workflow_runs"]


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--commit", required=True)
    p.add_argument("--nebenzweig", action="store_true", help="not main: a missing android.yml run is accepted")
    a = p.parse_args()
    wurzel = git("rev-parse", "--show-toplevel").stdout.strip()
    if git("-C", wurzel, "cat-file", "-e", f"{a.commit}^{{commit}}").returncode:
        sys.exit(f"Commit {a.commit} unbekannt")
    ergebnis = entscheide(a.nebenzweig, laeufe_von, gleicher_stand(a.commit, wurzel))
    for w, ok, text in ergebnis:
        print(f"{'ok' if ok else 'NICHT ok'} – {w}: {text}")
    frei = all(ok for _, ok, _ in ergebnis)
    print("Freigabe für Apple" if frei else "Keine Freigabe: erst Android fehlerfrei, dann Apple")
    sys.exit(not frei)
