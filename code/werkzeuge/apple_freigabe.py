#!/usr/bin/env python3
"""Gate before every macOS job (D-42, FE-11): exit 0 only if Android is green for the commit.

For each required workflow the newest run whose Android inputs are identical to the commit's decides,
so an iOS-only change reuses the last run. Red, cancelled, running or missing -> exit 1.
Needs `gh` (GH_TOKEN with actions: read) and a full git history."""
import argparse
import json
import subprocess
import sys

TESTS, RELEASE = "android-tests.yml", "android.yml"
# Everything the Android builds read; must contain the `paths` of both workflows (apple_freigabe_test.py).
ANDROID_EINGABEN = [
    "code/android", "code/crates", "code/vendor", "code/Cargo.toml", "code/Cargo.lock",
    "code/rust-toolchain.toml", "code/build/android.sh", "code/build/android_release.sh",
    "code/build/gradle_wiederholen.sh", "code/build/bindings.sh", "code/build/testumgebung.sh",
    "code/build/Dockerfile.android", "code/web/src/stil/tokens.css",
    ".github/workflows/android.yml", ".github/workflows/android-tests.yml",
]


def urteil(laeufe, gleich):
    """laeufe: runs of one workflow, newest first; gleich(sha) -> same Android inputs? -> (ok, text)"""
    for lauf in laeufe:
        if gleich(lauf["head_sha"]):
            ort = f"Lauf {lauf['id']} ({lauf['head_sha'][:7]})"
            if lauf["status"] != "completed":
                return False, f"{ort} läuft noch"
            return lauf["conclusion"] == "success", f"{ort}: {lauf['conclusion']}"
    return False, "kein Lauf mit diesem Android-Stand, bitte zuerst starten"


def entscheide(nur_tests, laeufe_von, gleich):
    """-> [(workflow, ok, text)]; TestFlight needs both workflows, tests only Android-Tests."""
    return [(w, *urteil(laeufe_von(w), gleich)) for w in ([TESTS] if nur_tests else [TESTS, RELEASE])]


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def gleiche_eingaben(commit, wurzel):
    def gleich(sha):
        if git("-C", wurzel, "cat-file", "-e", f"{sha}^{{commit}}").returncode:
            git("-C", wurzel, "fetch", "--quiet", "origin", sha)  # e.g. a deleted branch
        rc = git("-C", wurzel, "diff", "--quiet", sha, commit, "--", *ANDROID_EINGABEN).returncode
        return rc == 0  # 1 = different, 128 = commit unknown: neither proves anything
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
    p.add_argument("--nur-tests", action="store_true", help="no TestFlight: Android-Tests is enough")
    a = p.parse_args()
    wurzel = git("rev-parse", "--show-toplevel").stdout.strip()
    if git("-C", wurzel, "cat-file", "-e", f"{a.commit}^{{commit}}").returncode:
        sys.exit(f"Commit {a.commit} unbekannt")
    ergebnis = entscheide(a.nur_tests, laeufe_von, gleiche_eingaben(a.commit, wurzel))
    for w, ok, text in ergebnis:
        print(f"{'grün' if ok else 'NICHT grün'} – {w}: {text}")
    frei = all(ok for _, ok, _ in ergebnis)
    print("Freigabe für Apple" if frei else "Keine Freigabe: erst Android fehlerfrei, dann Apple")
    sys.exit(not frei)
