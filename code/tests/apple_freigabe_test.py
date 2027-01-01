#!/usr/bin/env python3
"""Tests of the Apple gate (code/werkzeuge/apple_freigabe.py) with stub runs, a stub `gh`, a throwaway git
repo and the real gate step of ios.yml. No network."""
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile

import yaml

sys.dont_write_bytecode = True
WURZEL = pathlib.Path(__file__).resolve().parents[2]
SKRIPT = WURZEL / "code" / "werkzeuge" / "apple_freigabe.py"
sys.path.insert(0, str(SKRIPT.parent))
import apple_freigabe as af  # noqa: E402


def lauf(sha, conclusion="success", status="completed", zweig="main"):
    return {"id": 1, "head_sha": sha, "head_branch": zweig, "status": status, "conclusion": conclusion}


# --- Decision: commit "neu"; "gleich" has the same Android state, "alt" another one ---
def stand(tests, release, nebenzweig=False, marken=()):
    laeufe = {af.TESTS: tests, af.RELEASE: release}
    return af.entscheide(nebenzweig, laeufe.get, lambda w, sha: sha in ("neu", "gleich"), marken)[0]


gruen = [lauf("neu")]
assert stand(gruen, gruen) == af.LOS
for erwartet, schlecht in (
        (af.ROT, [lauf("neu", "failure")]), (af.ROT, [lauf("neu", "cancelled")]),
        (af.WARTET, [lauf("neu", None, "in_progress")]), (af.WARTET, [lauf("neu", None, "queued")]),
        (af.FEHLT, []), (af.FEHLT, [lauf("alt")]),  # missing; green only for other inputs
        (af.ROT, [lauf("neu", "failure"), lauf("neu")]),  # the newest run decides
        (af.ROT, [lauf("gleich", "failure"), lauf("neu")]),  # also a newer one of an equivalent commit
        (af.WARTET, [lauf("gleich", None, "in_progress"), lauf("neu")]),
        (af.ROT, [lauf("gleich", "failure"), lauf("gleich")])):
    assert stand(schlecht, gruen) == erwartet, schlecht
    assert stand(gruen, schlecht) == erwartet, schlecht
    assert stand(schlecht, gruen, nebenzweig=True) == erwartet, schlecht
    # Outside main the Play release does not count (D-42), whatever its state.
    assert stand(gruen, schlecht, nebenzweig=True) == af.LOS, schlecht
assert stand([lauf("gleich"), lauf("neu", "failure")], gruen) == af.LOS  # green again on an equivalent commit
assert stand([lauf("alt", "failure"), lauf("gleich")], gruen) == af.LOS  # red for other inputs does not count
assert stand([lauf("neu", None, "queued")], [lauf("neu", "failure")]) == af.ROT  # red beats waiting

# The summary and the CLI help are German (T02).
for ergebnis, text in (("success", "erfolgreich"), ("failure", "fehlgeschlagen"), ("cancelled", "abgebrochen"),
                       ("new_value", "unbekanntes Ergebnis")):
    assert af.urteil([lauf("neu", ergebnis)], lambda sha: True)[1].endswith(f": {text}")
hilfe = subprocess.run([sys.executable, SKRIPT, "--help"], capture_output=True, text=True, check=True).stdout
assert hilfe.startswith("Aufruf: ") and not re.search(r"usage|options|show this|\b(the|start without|only)\b", hilfe), hilfe

# Start marks: once per state; red stays red.
assert stand(gruen, gruen, marken={af.MARKE}) == af.GESTARTET
assert stand([lauf("neu", "failure")], gruen, marken={af.MARKE}) == af.ROT
assert af.MARKE_TESTS not in af.sperrende_marken(nur_tests=False)  # tests alone do not block TestFlight
assert af.sperrende_marken(nur_tests=True) == {af.MARKE, af.MARKE_TESTS}

# Exit codes: automatic starts with nothing to do are no failure, by hand only a start is a success.
assert [af.ausgang(s, True) for s in (af.LOS, af.WARTET, af.GESTARTET, af.ROT, af.FEHLT)] == [0, 0, 0, 1, 1]
assert [af.ausgang(s, False) for s in (af.LOS, af.WARTET, af.GESTARTET, af.ROT, af.FEHLT)] == [0, 1, 1, 1, 1]

# Paging: read only as far as needed, a match beyond page one is found.
geholt = []
def seite(n):  # noqa: E302
    geholt.append(n)
    return {1: [lauf("alt")] * 100, 2: [lauf("gleich")], 3: [lauf("alt")]}.get(n, [])
assert af.urteil(af.seiten(seite), lambda sha: sha == "gleich")[0] == af.LOS and geholt == [1, 2]  # noqa: E305
assert af.urteil(af.seiten(seite), lambda sha: False)[0] == af.FEHLT

# --- Path lists match the workflows ---
def ablauf(name):  # noqa: E302
    d = yaml.safe_load((WURZEL / ".github/workflows" / name).read_text())
    return d, d[True]  # YAML 1.1 reads the key `on` as true


for w in (af.TESTS, af.RELEASE):
    assert set(ablauf(w)[1]["push"]["paths"]) == set(af.ANDROID[w]), w
# Every build script an Android workflow uses, also through other scripts, is in its list.
for w in af.ANDROID:
    offen, gesehen = [f".github/workflows/{w}"], set()
    while offen:
        datei = offen.pop()
        gesehen.add(datei)
        assert af.passt(datei, af.ANDROID[w]), (w, datei)
        text = "\n".join(z for z in (WURZEL / datei).read_text().splitlines() if not z.lstrip().startswith("#"))
        benutzt = re.findall(r"bash (?:\.\./)?((?:build|tests|werkzeuge)/[\w./-]+)|file: code/(\S+)", text)
        offen += {f"code/{a or b}" for a, b in benutzt} - gesehen
    assert {"code/build/android.sh", "code/build/bindings.sh"} <= gesehen, w
ios, an = ablauf("ios.yml")
assert set(an["push"]["paths"]) == set(af.NUR_IOS) and an["push"]["branches"] == ["main"]
assert an["workflow_run"] == {"workflows": [ablauf(af.RELEASE)[0]["name"], ablauf(af.TESTS)[0]["name"]],
                              "types": ["completed"], "branches": ["main"]}
assert ablauf(af.TESTS)[1]["push"]["branches"] == ["**"]  # no runs for tags
# Every iOS input starts something: iOS-only paths this workflow, the others Android-Tests.
assert set(af.IOS) <= set(af.NUR_IOS) | set(af.ANDROID[af.TESTS])
# An iOS-only change starts no Android run.
assert not any(af.passt(m.rstrip("*") + "x", af.ANDROID[w]) for m in af.NUR_IOS for w in af.ANDROID)

# --- ios.yml: gate step, secrets, checked commit ---
freigabe = ios["jobs"]["freigabe"]
schritt = next(s for s in freigabe["steps"] if "apple_freigabe.py" in s.get("run", ""))
assert "${{" not in schritt["run"]  # inputs reach the shell only via env
assert freigabe["permissions"] == {"contents": "read", "actions": "read", "statuses": "write"}
assert "head_repository.full_name == github.repository" in freigabe["if"]
assert freigabe["concurrency"] == {"group": "ios-freigabe-${{ github.ref }}", "cancel-in-progress": False}
for name, job in {**ios["jobs"], **ablauf("ios-tests.yml")[0]["jobs"]}.items():
    assert name == "testflight" or "secrets." not in str(job), name
assert ios["jobs"]["tests"]["with"] == {"commit": "${{ needs.freigabe.outputs.commit }}",
                                        "nur_faelle": "${{ inputs.nur_faelle || '' }}"}
# A trial with single UI tests leads to no TestFlight and leaves no start mark.
assert "!inputs.nur_faelle" in ios["jobs"]["testflight"]["if"]
assert '[ -n "$NUR_FAELLE" ] || args+=(--markieren "$LAUF")' in schritt["run"]
for job, commit in ((ios["jobs"]["testflight"], "${{ needs.freigabe.outputs.commit }}"),
                    (ablauf("ios-tests.yml")[0]["jobs"]["ui"], "${{ inputs.commit }}")):
    aus = [s for s in job["steps"] if s.get("uses", "").startswith("actions/checkout@")]
    assert [s["with"]["ref"] for s in aus] == [commit]
assert set(ablauf("ios-tests.yml")[1]) == {"workflow_call"}
assert "github.ref == 'refs/heads/main'" in ios["jobs"]["testflight"]["if"]
assert schritt["env"]["NEBENZWEIG"] == "${{ github.ref != 'refs/heads/main' }}"
assert schritt["env"]["AUTOMATISCH"] == "${{ github.event_name != 'workflow_dispatch' }}"

# --- The real gate step end to end: throwaway repo, stub `gh` with its data in a JSON file ---
GH = '''#!/usr/bin/env python3
import json, os, re, sys
datei = os.environ["GH_DATEN"]
daten = json.load(open(datei))
ziel = sys.argv[2]
if ziel == "graphql":
    frage = next(a for a in sys.argv if a.startswith("query="))
    r = {k: {"status": {"contexts": [m for m in daten["marken"] if m["sha"] == sha]}}
         for k, sha in re.findall(r'(c\\d+): object\\(oid: "(\\w+)"\\)', frage)}
    print(json.dumps({"data": {"repository": r}}))
elif "/statuses/" in ziel:
    felder = dict(a.split("=", 1) for a in sys.argv if "=" in a)
    daten["marken"].append({"sha": ziel.rsplit("/", 1)[1], "context": felder["context"],
                            "targetUrl": felder["target_url"]})
    json.dump(daten, open(datei, "w"))
    print("{}")
else:
    laeufe = daten["laeufe"].get(ziel.split("/workflows/")[1].split("/")[0], [])
    if m := re.search("branch=(\\w+)", ziel):
        laeufe = [x for x in laeufe if x["head_branch"] == m[1]]
    if not ziel.endswith("&page=1"):
        laeufe = []
    print(json.dumps({"workflow_runs": laeufe}))
'''

with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    ordner = tmp / "repo"
    (tmp / "bin").mkdir()
    (tmp / "bin/gh").write_text(GH)
    (tmp / "bin/gh").chmod(0o755)
    daten = tmp / "daten.json"
    (ordner / "code/werkzeuge").mkdir(parents=True)
    (ordner / "code/werkzeuge/apple_freigabe.py").write_text(SKRIPT.read_text())

    def git(*args):
        return subprocess.run(["git", "-C", ordner, "-c", "user.name=t", "-c", "user.email=t@localhost",
                               "-c", "commit.gpgsign=false", *args],
                              check=True, capture_output=True, text=True).stdout.strip()

    def commit(datei, inhalt=None):
        pfad = ordner / datei
        pfad.parent.mkdir(parents=True, exist_ok=True)
        pfad.write_text(inhalt or datei)
        git("add", "-A")
        git("commit", "-q", "-m", datei)
        return git("rev-parse", "HEAD")

    def starte(nr=1, automatisch=True, pfad=None, **env):
        """Runs the step as GitHub does (bash -e) -> (exit code, start, summary)"""
        aus, bericht = tmp / "aus", tmp / "bericht"
        aus.write_text("")
        bericht.write_text("")
        umgebung = {"PATH": f"{pfad or tmp / 'bin'}:{os.environ['PATH']}", "HOME": str(tmp), "GH_DATEN": str(daten),
                    "GITHUB_OUTPUT": str(aus), "GITHUB_STEP_SUMMARY": str(bericht), "PYTHONDONTWRITEBYTECODE": "1",
                    "AUTOMATISCH": str(automatisch).lower(), "NEBENZWEIG": "false", "NUR_TESTS": "false",
                    "EINTRAG": "false", "TROCKEN": "false", "UEBERGEHEN": "", "LAUF": f"https://x/runs/{nr}", **env}
        r = subprocess.run(["bash", "-e", "-c", schritt["run"]], cwd=ordner, env=umgebung, capture_output=True, text=True)
        return r.returncode, "start=true" in aus.read_text(), bericht.read_text()

    def laeufe(tests, release):
        alt = json.loads(daten.read_text())["marken"] if daten.exists() else []
        daten.write_text(json.dumps({"laeufe": {af.TESTS: tests, af.RELEASE: release}, "marken": alt}))

    def marken():
        return [m["context"] for m in json.loads(daten.read_text())["marken"]]

    git("init", "-q", "-b", "main")
    basis = commit("code/crates/a.rs")
    rot, laeuft, ok = lauf(basis, "failure"), lauf(basis, None, "in_progress"), lauf(basis)

    # Android red, cancelled, missing or running -> no start, with a message in the summary.
    for tests, code, text in ((rot, 1, "nicht grün"), (lauf(basis, "cancelled"), 1, "nicht grün"),
                              (None, 1, "fehlt"), (laeuft, 0, "läuft noch")):
        laeufe([tests] if tests else [], [ok])
        r = starte()
        assert r[:2] == (code, False) and text in r[2], r
        r = starte(automatisch=False)
        assert r[:2] == (1, False) and text in r[2], r
    assert marken() == []

    # Dry run and both green: exactly one start, also when both Android workflows report at the same time.
    laeufe([ok], [ok])
    assert starte(TROCKEN="true")[:2] == (0, False) and marken() == []
    assert starte(1)[:2] == (0, True)
    assert starte(2)[:2] == (0, False)
    assert starte(3, automatisch=False)[:2] == (1, False)
    assert starte(1)[:2] == (0, True)  # „Re-run all jobs“ of the run that set the mark
    # Tests alone are covered by the full start; the listing upload skips only this check.
    assert starte(4, automatisch=False, NUR_TESTS="true")[:2] == (1, False)
    assert starte(5, automatisch=False, EINTRAG="true")[:2] == (0, True)

    # Project notes: same state, no second start. iOS-only change: the last green Android run counts.
    commit("fehler/FE-01.md")
    assert starte(6)[:2] == (0, False)
    commit("code/ios/a.swift")
    assert starte(7, automatisch=False, NUR_TESTS="true")[:2] == (0, True)
    assert starte(8, automatisch=False, NUR_TESTS="true")[:2] == (1, False)
    assert starte(9)[:2] == (0, True)  # tests alone do not block TestFlight
    assert starte(10)[:2] == (0, False)

    # iOS change together with files that start no Android run (one push): Apple starts, nothing waits for Android.
    for nr, datei in enumerate(("code/tests/pruefen.sh", "code/tests/apple_freigabe_test.py", "code/werkzeuge/neu.sh",
                                "projekt.yaml")):
        assert not any(af.passt(datei, af.ANDROID[w]) for w in af.ANDROID), datei
        commit(datei)
        commit("code/ios/b.swift", str(nr))
        assert starte(30 + nr)[:2] == (0, True), datei

    # Side branch: a red or running Play release on main does not matter, Android-Tests does.
    commit("code/ios/c.swift")
    for release in (rot, laeuft):
        laeufe([ok], [release])
        assert starte(21, automatisch=False, NEBENZWEIG="true", TROCKEN="true")[0] == 0
        assert starte(21, automatisch=False)[:2] == (1, False)
    laeufe([rot], [ok])
    assert starte(21, automatisch=False, NEBENZWEIG="true")[:2] == (1, False)

    # Main: a newer run with the same Android state on a side branch does not count, its end would start no new
    # check (`workflow_run` listens to main only). A side branch counts its own runs.
    for fremd in (lauf(basis, None, "in_progress", "zweig"), lauf(basis, "failure", zweig="zweig")):
        laeufe([fremd, ok], [ok])
        assert starte(22, TROCKEN="true")[0] == 0 and "Freigabe für Apple" in starte(22, TROCKEN="true")[2]
        assert starte(22, automatisch=False, NEBENZWEIG="true")[:2] == (1, False)
    laeufe([lauf(basis, zweig="zweig")], [ok])
    assert starte(22)[:2] == (1, False)

    # Shared or vendored files: Android has to run again.
    vorher = git("rev-parse", "HEAD")
    for datei in ("code/crates/b.rs", "code/vendor/a.rs", "code/Cargo.toml", "code/build/bindings.sh"):
        neu = commit(datei)
        laeufe([lauf(vorher)], [lauf(vorher)])
        r = starte(11)
        assert r[:2] == (1, False) and "fehlt" in r[2], datei
        for w in af.ANDROID:
            assert not af.gleicher_stand(neu, ordner)(w, vorher), datei
        vorher = neu
    git("mv", "code/crates/b.rs", "code/ios/b.rs")
    git("commit", "-q", "-m", "moved")
    assert not af.gleicher_stand("HEAD", ordner)(af.TESTS, vorher)
    assert not af.gleicher_stand("HEAD", ordner)(af.TESTS, "0" * 40)

    # Input of only one Android workflow: only that one has to run again.
    vorher = git("rev-parse", "HEAD")
    neu = commit("code/build/testumgebung.sh")
    gleich = af.gleicher_stand(neu, ordner)
    assert gleich(af.RELEASE, vorher) and not gleich(af.TESTS, vorher)
    laeufe([lauf(neu), lauf(vorher)], [lauf(vorher)])
    assert starte(12)[:2] == (0, True)

    # Override: only by hand and only with a reason; it is written to the summary.
    commit("code/crates/c.rs", "c")
    assert starte(13, automatisch=False)[:2] == (1, False)
    for grund in ("  ", "egal"):
        assert starte(13, automatisch=False, UEBERGEHEN=grund)[:2] == (1, False)
    grund = 'Notfall, $(touch gehackt) "Android" klemmt'
    r = starte(13, automatisch=False, UEBERGEHEN=grund)
    assert r[:2] == (0, True) and grund in r[2] and not (ordner / "gehackt").exists()
    assert starte(14, UEBERGEHEN=grund)[:2] == (1, False)

    # The step passes on the refusal of the script (pipefail).
    (tmp / "rot").mkdir()
    (tmp / "rot/python3").write_text("#!/bin/sh\nexit 1\n")
    (tmp / "rot/python3").chmod(0o755)
    assert starte(pfad=tmp / "rot")[0] == 1
print("ok")
