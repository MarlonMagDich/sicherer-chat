#!/usr/bin/env python3
"""Tests of the Apple gate (code/werkzeuge/apple_freigabe.py) with stub runs and a throwaway git repo."""
import pathlib
import subprocess
import sys
import tempfile

import yaml

sys.dont_write_bytecode = True
WURZEL = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(WURZEL / "code" / "werkzeuge"))
import apple_freigabe as af  # noqa: E402


def lauf(sha, conclusion="success", status="completed"):
    return {"id": 1, "head_sha": sha, "status": status, "conclusion": conclusion}


def frei(tests, release, nebenzweig=False, gleich=lambda sha: sha == "neu"):
    laeufe = {af.TESTS: tests, af.RELEASE: release}
    return all(ok for _, ok, _ in af.entscheide(nebenzweig, laeufe.get, gleich))


gruen = [lauf("neu")]
assert frei(gruen, gruen)
for schlecht in ([lauf("neu", "failure")], [lauf("neu", "cancelled")], [lauf("neu", None, "in_progress")],
                 [lauf("neu", None, "queued")], [], [lauf("alt")],  # missing; green only for other inputs
                 [lauf("neu", "failure"), lauf("neu")]):  # the newest run decides
    assert not frei(schlecht, gruen), schlecht
    assert not frei(gruen, schlecht), schlecht
    assert not frei(schlecht, gruen, nebenzweig=True), schlecht
    # Outside main only a missing release run is accepted (D-42), never a red or unfinished one.
    assert frei(gruen, schlecht, nebenzweig=True) == (schlecht in ([], [lauf("alt")])), schlecht
assert frei([lauf("alt", "failure"), lauf("neu")], gruen)  # red for other inputs does not count

# `nur_tests` must not relax the gate: on main tests alone need the Android build as well.
schritt = next(s for s in yaml.safe_load((WURZEL / ".github/workflows/ios.yml").read_text())["jobs"]["freigabe"]["steps"]
               if "apple_freigabe.py" in s.get("run", ""))
assert "nur_tests" not in str(schritt)
assert schritt["env"]["NEBENZWEIG"] == "${{ github.ref != 'refs/heads/main' }}"

# Which commits count as the same state: iOS-only change yes, shared or vendored code no, unknown no.
with tempfile.TemporaryDirectory() as ordner:
    def git(*args):
        return subprocess.run(["git", "-C", ordner, "-c", "user.name=t", "-c", "user.email=t@localhost",
                               "-c", "commit.gpgsign=false", *args],
                              check=True, capture_output=True, text=True).stdout.strip()

    def commit(datei):
        pfad = pathlib.Path(ordner, datei)
        pfad.parent.mkdir(parents=True, exist_ok=True)
        pfad.write_text(datei)
        git("add", "-A")
        git("commit", "-q", "-m", datei)
        return git("rev-parse", "HEAD")

    git("init", "-q")
    basis = commit("code/crates/a.rs")
    ios = commit("code/ios/a.swift")
    vendor = commit("code/vendor/a.rs")
    crates = commit("code/crates/b.rs")
    assert af.gleiche_eingaben(ios, ordner)(basis)
    assert not af.gleiche_eingaben(vendor, ordner)(ios)
    assert not af.gleiche_eingaben(crates, ordner)(vendor)
    assert not af.gleiche_eingaben(ios, ordner)("0" * 40)

for datei in (af.TESTS, af.RELEASE):
    ablauf = yaml.safe_load((WURZEL / ".github" / "workflows" / datei).read_text())
    pfade = {p.removesuffix("/**") for p in ablauf[True]["push"]["paths"]}  # YAML 1.1: `on` is true
    assert pfade <= set(af.ANDROID_EINGABEN), pfade - set(af.ANDROID_EINGABEN)
print("ok")
