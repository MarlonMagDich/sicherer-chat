#!/usr/bin/env python3
"""FE-11/D-42: `ios.yml` is the only Apple entry point, also by hand, and each of its macOS jobs depends
(directly or via others) on the Linux job `freigabe`, which runs werkzeuge/apple_freigabe.py. Other
workflows with macOS jobs may only be called."""
import pathlib
import sys

import yaml

EINSTIEG = "ios.yml"


def ausloeser(ablauf):
    an = ablauf.get("on", ablauf.get(True))  # YAML 1.1 reads the key `on` as true
    return {an} if isinstance(an, str) else set(an or [])


def braucht_freigabe(jobs, name, gesehen=()):
    needs = jobs.get(name, {}).get("needs", [])
    needs = [needs] if isinstance(needs, str) else needs
    return any(n == "freigabe" or (n not in gesehen and braucht_freigabe(jobs, n, (*gesehen, name)))
               for n in needs)


def umgeht(job):
    """`if: always()` and the like start a job although `freigabe` failed."""
    return any(f in str(job.get("if", "")) for f in ("always(", "failure(", "cancelled("))


def prueft_android(job):
    """The job runs the gate script and its failure counts. A job-level `if` is fine: skipped = no start."""
    schritte = [s for s in job.get("steps", []) if "werkzeuge/apple_freigabe.py" in str(s.get("run", ""))]
    return bool(schritte) and "continue-on-error" not in job and not any(
        "continue-on-error" in x or "if" in x for x in schritte)


def wartet_auf_start(job):
    """Exit 0 of the gate also means „nothing to do“; only its output `start` allows a macOS job (BA-36)."""
    bedingung = str(job.get("if", ""))
    return "needs.freigabe.outputs.start == 'true'" in bedingung and "||" not in bedingung


def verstoesse(ablaeufe):
    """ablaeufe: {file name: parsed workflow} -> list of messages."""
    def apple(job):
        if "macos" in str(job.get("runs-on", "")) or "macos" in str(job.get("strategy", "")):
            return True
        ziel = ablaeufe.get(str(job.get("uses", "")).rsplit("/", 1)[-1])
        return ziel is not None and any(apple(j) for j in ziel["jobs"].values())

    funde = []
    for datei, ablauf in ablaeufe.items():
        jobs = ablauf["jobs"]
        mac = [name for name, job in jobs.items() if apple(job)]
        starts = sorted(ausloeser(ablauf) - {"workflow_call"})
        if not mac or not starts:
            continue
        if datei != EINSTIEG:
            funde.append(f"{datei}: macOS jobs {mac} start on {starts}; only {EINSTIEG} may")
        if not prueft_android(jobs.get("freigabe", {})):
            funde.append(f"{datei}: no job 'freigabe' that runs apple_freigabe.py")
        for name in mac:
            if not braucht_freigabe(jobs, name):
                funde.append(f"{datei}: macOS job '{name}' does not depend on 'freigabe'")
            elif not wartet_auf_start(jobs[name]):
                funde.append(f"{datei}: macOS job '{name}' ignores the output 'start' of 'freigabe'")
        funde += [f"{datei}: job '{name}' runs although 'freigabe' failed" for name, j in jobs.items() if umgeht(j)]
    return funde


def selbsttest():
    mac = {"runs-on": "macos-15"}
    ruf = {"uses": "./.github/workflows/t.yml"}
    t = {"on": "workflow_call", "jobs": {"ui": mac}}
    linux = {"runs-on": "ubuntu-24.04"}
    frei = {**linux, "steps": [{"run": "python3 code/werkzeuge/apple_freigabe.py --commit x"}]}
    start = {"if": "${{ needs.freigabe.outputs.start == 'true' && !inputs.x }}"}
    gut = {"freigabe": frei, "tests": {**ruf, **start, "needs": "freigabe"},
           "tf": {**mac, **start, "needs": ["freigabe", "tests"]}}

    def rot(jobs, datei="ios.yml", an="workflow_dispatch"):
        return verstoesse({"t.yml": t, datei: {True: {an: None}, "jobs": jobs}})

    assert not rot(gut) and not rot(gut, an="workflow_run")
    assert not rot({"x": linux}, "a.yml", "push")
    assert rot(gut, "a.yml")  # second entry point
    assert rot({"x": mac}) and rot({"x": ruf}, an="push")  # no gate, also by hand
    assert rot({**gut, "x": mac})  # one job beside the gate
    assert rot({**gut, "freigabe": linux})  # gate checks nothing
    assert rot({**gut, "freigabe": {**frei, "continue-on-error": True}})
    assert rot({**gut, "freigabe": {**frei, "steps": [{**frei["steps"][0], "if": "x"}]}})
    assert rot({**gut, "tf": {**gut["tf"], "if": "always()"}})
    assert rot({**gut, "tests": {**ruf, "needs": "freigabe"}})  # ignores „nothing to do“
    assert rot({**gut, "tf": {**gut["tf"], "if": start["if"].replace("&&", "||")}})
    assert verstoesse({"t.yml": {"on": ["workflow_call", "workflow_dispatch"], "jobs": {"ui": mac}}})


if __name__ == "__main__":
    selbsttest()
    ordner = pathlib.Path(__file__).resolve().parents[2] / ".github" / "workflows"
    dateien = sorted([*ordner.glob("*.yml"), *ordner.glob("*.yaml")])
    if not dateien:
        sys.exit(f"no workflows found in {ordner}")
    funde = verstoesse({d.name: yaml.safe_load(d.read_text()) for d in dateien})
    print("\n".join(funde) or "ok")
    sys.exit(bool(funde))
