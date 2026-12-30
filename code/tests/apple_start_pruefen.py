#!/usr/bin/env python3
"""FE-11/D-42: no workflow may start a macOS job on its own (push, tag, schedule, ...) unless the
job depends (directly or via others) on the Linux job `freigabe`, which checks the Android runs."""
import pathlib
import sys

import yaml

VON_HAND = {"workflow_dispatch", "workflow_call"}


def ausloeser(ablauf):
    an = ablauf.get("on", ablauf.get(True))  # YAML 1.1 reads the key `on` as true
    return {an} if isinstance(an, str) else set(an or [])


def braucht_freigabe(jobs, name, gesehen=()):
    needs = jobs.get(name, {}).get("needs", [])
    needs = [needs] if isinstance(needs, str) else needs
    return any(n == "freigabe" or (n not in gesehen and braucht_freigabe(jobs, n, (*gesehen, name)))
               for n in needs)


def verstoesse(ablaeufe):
    """ablaeufe: {file name: parsed workflow} -> list of messages."""
    def apple(job):
        if "macos" in str(job.get("runs-on", "")) or "macos" in str(job.get("strategy", "")):
            return True
        ziel = ablaeufe.get(str(job.get("uses", "")).rsplit("/", 1)[-1])
        return ziel is not None and any(apple(j) for j in ziel["jobs"].values())

    funde = []
    for datei, ablauf in ablaeufe.items():
        automatisch = ausloeser(ablauf) - VON_HAND
        if not automatisch:
            continue
        for name, job in ablauf["jobs"].items():
            if apple(job) and not braucht_freigabe(ablauf["jobs"], name):
                funde.append(f"{datei}: macOS job '{name}' starts on {sorted(automatisch)} without 'freigabe'")
    return funde


def selbsttest():
    mac = {"runs-on": "macos-15"}
    ruf = {"uses": "./.github/workflows/t.yml"}
    t = {"on": "workflow_call", "jobs": {"ui": mac}}
    linux = {"runs-on": "ubuntu-24.04"}
    assert verstoesse({"a.yml": {True: {"push": None}, "jobs": {"x": mac}}})
    assert verstoesse({"a.yml": {True: ["push"], "jobs": {"x": ruf}}, "t.yml": t})
    assert not verstoesse({"a.yml": {True: {"workflow_dispatch": None}, "jobs": {"x": mac}}})
    assert not verstoesse({"a.yml": {True: {"push": None}, "jobs": {"x": linux}}})
    assert not verstoesse({"t.yml": t, "a.yml": {True: {"workflow_run": {}}, "jobs": {
        "freigabe": linux, "tests": {**ruf, "needs": "freigabe"}, "tf": {**mac, "needs": ["tests"]}}}})


if __name__ == "__main__":
    selbsttest()
    ordner = pathlib.Path(__file__).resolve().parents[2] / ".github" / "workflows"
    dateien = sorted([*ordner.glob("*.yml"), *ordner.glob("*.yaml")])
    if not dateien:
        sys.exit(f"no workflows found in {ordner}")
    funde = verstoesse({d.name: yaml.safe_load(d.read_text()) for d in dateien})
    print("\n".join(funde) or "ok")
    sys.exit(bool(funde))
