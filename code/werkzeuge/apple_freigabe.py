#!/usr/bin/env python3
"""Gate before every macOS job (D-42, FE-11, BA-36): Apple starts only if Android is green, once per state.

Per required Android workflow the newest run with the same Android state decides: a run of the commit itself or
of one that differs in no file that starts this workflow (its path triggers, ANDROID). So a push that starts no
Android run never waits for one.
Exit 0: start (`start=true`), or on automatic starts nothing to do yet/any more (`start=false`). Exit 1: refused.
Needs `gh` (GH_TOKEN: actions read, statuses write for --markieren) and a full git history."""
import argparse
import functools
import json
import os
import subprocess
import sys

TESTS, RELEASE = "android-tests.yml", "android.yml"

# The one source of all path lists, as GitHub path patterns; tests/apple_freigabe_test.py compares the workflows.
GEMEINSAM = ("code/crates/**", "code/vendor/**", "code/Cargo.toml", "code/Cargo.lock", "code/rust-toolchain.toml",
             "code/build/bindings.sh")
_ANDROID = (*GEMEINSAM, "code/android/**", "code/build/android.sh", "code/build/gradle_wiederholen.sh")
ANDROID = {
    TESTS: (*_ANDROID, "code/build/testumgebung.sh", "code/web/src/stil/tokens.css",
            ".github/workflows/android-tests.yml"),
    RELEASE: (*_ANDROID, "code/build/android_release.sh", "code/build/Dockerfile.android",
              ".github/workflows/android.yml"),
}
NUR_IOS = ("code/ios/**", "code/build/ios*", ".github/workflows/ios.yml", ".github/workflows/ios-tests.yml")
IOS = (*GEMEINSAM, *NUR_IOS, "code/build/testumgebung.sh")

LOS, WARTET, ROT, FEHLT, GESTARTET = "los", "wartet", "rot", "fehlt", "gestartet"
MELDUNG = {
    LOS: "Freigabe für Apple",
    WARTET: "Noch keine Freigabe: Android läuft noch. Automatische Starts prüfen danach neu, von Hand bitte erneut starten",
    ROT: "Keine Freigabe: Android ist nicht grün. Erst Android fehlerfrei, dann Apple",
    FEHLT: "Keine Freigabe: Android-Lauf fehlt. Erst Android starten, dann Apple",
    GESTARTET: "Kein neuer Start: Apple lief für diesen iOS-Stand schon an (wiederholen: gh run rerun <Lauf>)",
}
MARKE, MARKE_TESTS = "apple", "apple-tests"  # commit statuses: start with TestFlight / tests only
GRUND_MIN = 10
ERGEBNIS = {  # run conclusions of GitHub, as shown in the summary
    "success": "erfolgreich", "failure": "fehlgeschlagen", "cancelled": "abgebrochen", "skipped": "übersprungen",
    "timed_out": "Zeit überschritten", "action_required": "wartet auf Zustimmung", "neutral": "neutral",
    "stale": "veraltet", "startup_failure": "Start fehlgeschlagen",
}


# --- Decision (no GitHub or git access) ---

def passt(datei, muster):
    return any(datei.startswith(m.rstrip("*")) if m.endswith("*") else datei == m for m in muster)


def ohne_belang(workflow, dateien):
    """True if none of the changed files is an input of this Android workflow (would start it)."""
    return not any(passt(d, ANDROID[workflow]) for d in dateien)


def urteil(laeufe, gleich):
    """laeufe: runs of all commits, newest first; gleich(sha) -> same state for this workflow? -> (state, text)"""
    lauf = next((x for x in laeufe if gleich(x["head_sha"])), None)
    if lauf is None:
        return FEHLT, "kein Lauf mit diesem Android-Stand"
    ort = f"Lauf {lauf['id']} ({lauf['head_sha'][:7]})"
    if lauf["status"] != "completed":
        return WARTET, f"{ort} läuft noch"
    return (LOS if lauf["conclusion"] == "success" else ROT), f"{ort}: {ERGEBNIS.get(lauf['conclusion'], 'unbekanntes Ergebnis')}"


def entscheide(nebenzweig, laeufe_von, gleich, marken=()):
    """laeufe_von(workflow) -> runs that count, of all commits, newest first;
    marken: names of start marks already set for these iOS inputs -> (state, [text])

    Outside main only Android-Tests decides (D-42): `android.yml` is the Play release and runs only on main."""
    staende, texte = [], []
    for w in (TESTS,) if nebenzweig else (TESTS, RELEASE):
        stand, text = urteil(laeufe_von(w), functools.partial(gleich, w))
        staende.append(stand)
        texte.append(f"{'ok' if stand == LOS else 'NICHT ok'} – {w}: {text}")
    stand = next((s for s in (ROT, FEHLT, WARTET) if s in staende), LOS)
    if stand == LOS and marken:
        stand = GESTARTET
    return stand, texte


def sperrende_marken(nur_tests):
    """A start with TestFlight includes the tests, so it blocks both kinds; tests alone block only tests."""
    return {MARKE, MARKE_TESTS} if nur_tests else {MARKE}


def ausgang(stand, automatisch):
    """-> exit code. An automatic start that has nothing to do (yet) is no failure."""
    return 0 if stand == LOS or (automatisch and stand in (WARTET, GESTARTET)) else 1


# --- Access to git and GitHub ---

def git(wurzel, *args):
    return subprocess.run(["git", "-C", wurzel, *args], capture_output=True, text=True)


def gh(*args):
    aus = subprocess.run(["gh", "api", *args], capture_output=True, text=True)
    if aus.returncode:
        sys.exit(f"GitHub-Abfrage fehlgeschlagen: {aus.stderr.strip()}")
    return json.loads(aus.stdout)


def gleicher_stand(commit, wurzel):
    @functools.lru_cache(maxsize=None)
    def geaendert(sha):
        if git(wurzel, "cat-file", "-e", f"{sha}^{{commit}}").returncode:
            git(wurzel, "fetch", "--quiet", "origin", sha)  # e.g. a deleted branch
        # --no-renames: a file moved from shared code to iOS shows up with its old path too.
        aus = git(wurzel, "diff", "--name-only", "--no-renames", "-z", sha, commit)
        return None if aus.returncode else aus.stdout.split("\0")[:-1]

    def gleich(workflow, sha):
        dateien = geaendert(sha)
        return dateien is not None and ohne_belang(workflow, dateien)
    return gleich


def laeufe_von(nebenzweig):
    """On main only runs on main count: only their end starts the check again (`workflow_run` in ios.yml)."""
    zweig = "" if nebenzweig else "&branch=main"

    def laeufe(workflow):
        basis = f"repos/{{owner}}/{{repo}}/actions/workflows/{workflow}/runs?per_page=100{zweig}"
        return seiten(lambda n: gh(f"{basis}&page={n}")["workflow_runs"])
    return laeufe


def seiten(hole):
    """All entries, page by page, only as far as they are read."""
    n = 1
    while seite := hole(n):
        yield from seite
        n += 1


def gleiche_ios_staende(commit, wurzel):
    """Commits back to the last change of an iOS input, that one included."""
    pfade = [f":(glob){m}" for m in IOS]
    letzter = git(wurzel, "rev-list", "--first-parent", "-1", commit, "--", *pfade).stdout.strip()
    bereich = [commit, f"^{letzter}"] if letzter else [commit]
    aus = git(wurzel, "rev-list", "--first-parent", *bereich)
    if aus.returncode:
        sys.exit(f"git rev-list fehlgeschlagen: {aus.stderr.strip()}")
    return aus.stdout.split() + ([letzter] if letzter else [])


def gesetzte_marken(commits, eigener_lauf=None):
    """Names of the start marks on these commits; those of the own run (a rerun) do not count."""
    namen = set()
    for i in range(0, len(commits), 100):
        felder = " ".join(f'c{n}: object(oid: "{sha}") {{ ... on Commit {{ status {{ contexts {{ context targetUrl }} }} }} }}'
                          for n, sha in enumerate(commits[i:i + 100]))
        frage = f"query($o: String!, $r: String!) {{ repository(owner: $o, name: $r) {{ {felder} }} }}"
        daten = gh("graphql", "-F", "o={owner}", "-F", "r={repo}", "-f", f"query={frage}")["data"]["repository"]
        for c in daten.values():
            for k in ((c or {}).get("status") or {}).get("contexts", []):
                if not eigener_lauf or k["targetUrl"] != eigener_lauf:
                    namen.add(k["context"])
    return namen & {MARKE, MARKE_TESTS}


def markieren(commit, name, lauf_url):
    text = "Apple gestartet: nur Tests" if name == MARKE_TESTS else "Apple gestartet: Tests, dann TestFlight"
    gh(f"repos/{{owner}}/{{repo}}/statuses/{commit}", "-f", "state=success", "-f", f"context={name}",
       "-f", f"description={text} (Ergebnis im Lauf)", "-f", f"target_url={lauf_url}")


def ausgabe(**werte):
    if ziel := os.environ.get("GITHUB_OUTPUT"):
        with open(ziel, "a") as f:
            f.writelines(f"{k}={v}\n" for k, v in werte.items())


class Hilfe(argparse.HelpFormatter):
    def add_usage(self, usage, actions, groups, prefix=None):
        super().add_usage(usage, actions, groups, "Aufruf: " if prefix is None else prefix)


def main():
    parser = argparse.ArgumentParser(
        add_help=False, formatter_class=Hilfe,
        description="Prüft vor jedem Apple-Start, ob Android für diesen Stand grün ist. Braucht ein angemeldetes `gh`.")
    p = parser.add_argument_group("Optionen")
    p.add_argument("-h", "--help", action="help", help="diese Hilfe zeigen")
    p.add_argument("--commit", required=True, help="zu prüfender Commit")
    p.add_argument("--nebenzweig", action="store_true", help="nicht main: nur Tests, nur Android-Tests muss grün sein")
    p.add_argument("--nur-tests", action="store_true", help="Start ohne TestFlight")
    p.add_argument("--automatisch", action="store_true", help="Start durch ein Ereignis: Warten/schon gestartet ist kein Fehler")
    p.add_argument("--eintrag", action="store_true", help="Store-Eintrag hochladen: lässt nur die Prüfung auf einen früheren Start aus")
    p.add_argument("--uebergehen", default="", metavar="GRUND", help="ganze Prüfung auslassen, nur beim Start von Hand")
    p.add_argument("--trocken", action="store_true", help="nur die Entscheidung zeigen, nichts starten oder markieren")
    p.add_argument("--markieren", metavar="LAUF_URL", help="Start als Commit-Status vermerken")
    a = parser.parse_args()

    grund = " ".join(a.uebergehen.split())
    if grund and a.automatisch:
        sys.exit("Übergehen geht nur beim Start von Hand")
    if a.uebergehen and len(grund) < GRUND_MIN:
        sys.exit(f"Übergehen braucht eine Begründung (mindestens {GRUND_MIN} Zeichen)")
    wurzel = git(".", "rev-parse", "--show-toplevel").stdout.strip()
    commit = git(wurzel, "rev-parse", "--verify", "--quiet", f"{a.commit}^{{commit}}").stdout.strip()
    if not commit:
        sys.exit(f"Commit {a.commit} unbekannt")
    print(f"Commit {commit[:7]}\n")

    nur_tests = a.nur_tests or a.nebenzweig
    if grund:
        stand = LOS
        print(f"- Prüfung übergangen, Begründung: {grund}")
    else:
        marken = set()
        if not a.eintrag:
            marken = gesetzte_marken(gleiche_ios_staende(commit, wurzel), a.markieren) & sperrende_marken(nur_tests)
        stand, texte = entscheide(a.nebenzweig, laeufe_von(a.nebenzweig), gleicher_stand(commit, wurzel), marken)
        print("\n".join(f"- {t}" for t in texte))
    print(f"\n{MELDUNG[stand]}")
    start = stand == LOS and not a.trocken
    if a.trocken:
        print("Trockener Lauf: es startet nichts")
    elif start and a.markieren:
        markieren(commit, MARKE_TESTS if nur_tests else MARKE, a.markieren)
    ausgabe(start=str(start).lower(), commit=commit)
    sys.exit(ausgang(stand, a.automatisch))


if __name__ == "__main__":
    main()
