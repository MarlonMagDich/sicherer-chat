#!/usr/bin/env bash
# App Store screenshots (BA-23/T09): picks the listing screens of the 6.9″ simulator from the UI-test
# run (ios/build/bilder, build/ios_uitests.sh) into ios/fastlane/screenshots/de-DE/ for `fastlane
# eintrag_hochladen`. Fails if a screen is missing or the size is not an accepted iPhone 6.9″/6.7″ size.
set -euo pipefail
cd "$(dirname "$0")/.."
quelle="ios/build/bilder"
ziel="ios/fastlane/screenshots/de-DE"
# Files are named "<simulator name>-<step>.png"; the simulator name may carry a prefix ("UI …").
geraet="$(ls "$quelle" | grep -E 'iPhone 1[5-7] Pro Max-01-willkommen' | head -n 1 | sed -E 's/-01-willkommen.*//')"
[ -n "$geraet" ] || { echo "Keine 6.9″-Bilder in $quelle"; exit 1; }
rm -rf "$ziel" && mkdir -p "$ziel"
n=1
for schritt in eintrag-1-chatliste eintrag-2-chat eintrag-3-einmal eintrag-4-einstellungen 01-willkommen; do
  datei="$quelle/$geraet-$schritt.png"
  [ -f "$datei" ] || { echo "Fehlt: $datei"; exit 1; }
  cp "$datei" "$ziel/${n}_iphone69_${schritt}.png"
  n=$((n + 1))
done
python3 - "$ziel" <<'PY'
import struct, sys, pathlib
erlaubt = {(1320, 2868), (1290, 2796), (1284, 2778), (1242, 2688)}
for p in sorted(pathlib.Path(sys.argv[1]).glob("*.png")):
    b = p.read_bytes()[16:24]
    g = struct.unpack(">II", b)
    if g not in erlaubt:
        sys.exit(f"{p.name}: {g[0]}x{g[1]} ist keine App-Store-Größe")
    print(f"{p.name}: {g[0]}x{g[1]}")
PY
