#!/usr/bin/env python3
"""Compare Android builds by content (BA-25 T06). Standard library only; run with `python3 -I`.

  apk_vergleichen.py zwei <a.apk|aab> <b.apk|aab>
      Entry by entry, signature files ignored. Use it when two rebuilds differ (which entries?)
      or to check a signed APK against the published unsigned one.

  apk_vergleichen.py play <unsigned.aab> <base.apk> [<split_config.*.apk> …]
      Checks the APKs Google Play installed on a phone (`adb shell pm path de.marlonmagdich.chat`,
      then `adb pull` each path) against the AAB rebuilt from the source: every dex file, native
      library and asset on the phone must be byte-identical to the one in the AAB. Manifest and
      resources are recompiled by Play (protobuf → binary XML), so they are listed but not compared.

Exit code 0: identical (as far as compared), 1: differences, 2: usage error.
"""
import hashlib
import re
import sys
import zipfile

SIGNATUR = re.compile(r"^META-INF/([^/]+\.(SF|RSA|DSA|EC)|MANIFEST\.MF|BNDLTOOL\.\w+)$|^stamp-cert-sha256$")


def inhalt(pfad):
    with zipfile.ZipFile(pfad) as z:
        return {i.filename: hashlib.sha256(z.read(i)).hexdigest() for i in z.infolist() if not i.is_dir()}


def zwei(a, b):
    x = {k: v for k, v in inhalt(a).items() if not SIGNATUR.match(k)}
    y = {k: v for k, v in inhalt(b).items() if not SIGNATUR.match(k)}
    fehler = 0
    for k in sorted(set(x) | set(y)):
        if k not in x:
            print(f"nur in {b}: {k}")
        elif k not in y:
            print(f"nur in {a}: {k}")
        elif x[k] != y[k]:
            print(f"verschieden: {k}")
        else:
            continue
        fehler += 1
    print(f"{len(set(x) | set(y))} Einträge, {fehler} Unterschiede")
    return 1 if fehler else 0


def code_schluessel(name, bundle):
    """Maps an entry to a comparable key: dex, native libraries and assets."""
    if bundle:
        if not name.startswith("base/"):
            return None
        name = name[len("base/"):]
        if name.startswith("dex/"):
            name = name[len("dex/"):]
        elif name.startswith("root/"):
            name = name[len("root/"):]
    if re.fullmatch(r"classes\d*\.dex", name) or name.startswith("lib/") or name.startswith("assets/"):
        return name
    return None


def play(aab, apks):
    soll = {}
    for k, v in inhalt(aab).items():
        s = code_schluessel(k, True)
        if s:
            soll[s] = v
    fehler = verglichen = 0
    for apk in apks:
        for k, v in inhalt(apk).items():
            s = code_schluessel(k, False)
            if s is None:
                continue
            verglichen += 1
            if s not in soll:
                print(f"nicht im AAB: {s} ({apk})")
                fehler += 1
            elif soll[s] != v:
                print(f"verschieden: {s} ({apk})")
                fehler += 1
    if verglichen == 0:
        print("Keine Code-Dateien in den APKs gefunden.")
        return 1
    print(f"{verglichen} Code-Dateien verglichen, {fehler} Unterschiede")
    return 1 if fehler else 0


def main(argv):
    if len(argv) == 4 and argv[1] == "zwei":
        return zwei(argv[2], argv[3])
    if len(argv) >= 4 and argv[1] == "play":
        return play(argv[2], argv[3:])
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
