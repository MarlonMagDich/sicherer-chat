#!/usr/bin/env bash
# UI tests of the iOS app on simulators (BA-22/T10, macOS with Xcode; run by
# .github/workflows/ios-tests.yml). Needs a `build-for-testing` in ios/build first.
# Per device (iPhone SE = smallest, 16e/14 = 390×844 review size, Pro Max = 6.9″) a fresh test environment
# (build/testumgebung.sh: local server + gegenstelle), then `test-without-building`.
# Screenshots land in ios/build/bilder/<geraet>-<schritt>.png, results in ios/build/ergebnisse/.
set -euo pipefail
cd "$(dirname "$0")/.."
bilder="$PWD/ios/build/bilder"
ergebnisse="$PWD/ios/build/ergebnisse"
mkdir -p "$bilder" "$ergebnisse"
xctestrun="$(ls ios/build/Build/Products/*.xctestrun | head -n 1)"
laufzeit="$(xcrun simctl list runtimes -j | python3 -c '
import json, sys
r = [x for x in json.load(sys.stdin)["runtimes"] if x["isAvailable"] and x["platform"] == "iOS"]
print(sorted(r, key=lambda x: [int(t) for t in x["version"].split(".")])[-1]["identifier"])')"
typen="$(xcrun simctl list devicetypes -j)"

geraetetyp() { # first available device type whose name matches one of the arguments
  for name in "$@"; do
    id="$(python3 -c '
import json, sys
n = sys.argv[1]
for t in json.loads(sys.stdin.read())["devicetypes"]:
    if t["name"] == n:
        print(t["identifier"]); break' "$name" <<<"$typen")"
    [ -n "$id" ] && { echo "$name|$id"; return; }
  done
  return 1
}

# CHAT_NUR_FAELLE="testA testB": only these UI tests.
auswahl=()
for f in ${CHAT_NUR_FAELLE:-}; do auswahl+=("-only-testing:SichererChatUITests/AblaufTests/$f"); done

fehler=0
port=18080
for wunsch in "iPhone SE (3rd generation)|iPhone SE (2nd generation)" \
              "iPhone 16e|iPhone 14|iPhone 13" \
              "iPhone 17 Pro Max|iPhone 16 Pro Max|iPhone 15 Pro Max"; do
  IFS='|' read -r -a namen <<<"$wunsch"
  treffer="$(geraetetyp "${namen[@]}")" || { echo "Kein Simulator für: $wunsch"; fehler=1; continue; }
  name="${treffer%%|*}"
  sim="$(xcrun simctl create "UI $name" "${treffer#*|}" "$laufzeit")"
  xcrun simctl boot "$sim"
  # Clean status bar for the App Store screenshots (BA-23/T09, build/ios_eintragsbilder.sh).
  xcrun simctl status_bar "$sim" override --time 9:41 --dataNetwork wifi --wifiMode active --wifiBars 3 \
    --cellularMode active --cellularBars 4 --batteryState discharging --batteryLevel 100 || true
  umg="$(mktemp -d)"
  # The group of real accounts (testGruppeEndeZuEnde, BA-41) on one size only: the others skip it.
  gruppenprobe=0
  case "$wunsch" in "iPhone 16e"*) gruppenprobe=1 ;; esac
  CHAT_EINLADUNG_GRUPPE="" CHAT_KONTAKTCODE_GRUPPE=""
  CHAT_GRUPPENPROBE=$gruppenprobe bash build/testumgebung.sh "$umg" "$port"
  # shellcheck disable=SC1091
  . "$umg/umgebung"
  kurz="$(echo "$name" | tr -cd 'A-Za-z0-9')"
  echo "== $name ($laufzeit)"
  if ! TEST_RUNNER_CHAT_SERVER="$CHAT_SERVER" TEST_RUNNER_CHAT_EINLADUNG="$CHAT_EINLADUNG" \
       TEST_RUNNER_CHAT_KONTAKTCODE="$CHAT_KONTAKTCODE" TEST_RUNNER_CHAT_BILDER="$bilder" \
       TEST_RUNNER_CHAT_EINLADUNG_EINTRAG="$CHAT_EINLADUNG_EINTRAG" \
       TEST_RUNNER_CHAT_KONTAKTCODE_LENA="$CHAT_KONTAKTCODE_LENA" \
       TEST_RUNNER_CHAT_EINLADUNG_GRUPPE="$CHAT_EINLADUNG_GRUPPE" \
       TEST_RUNNER_CHAT_KONTAKTCODE_GRUPPE="$CHAT_KONTAKTCODE_GRUPPE" \
       xcodebuild test-without-building -xctestrun "$xctestrun" -destination "id=$sim" \
       ${auswahl[@]+"${auswahl[@]}"} -resultBundlePath "$ergebnisse/$kurz.xcresult" -quiet; then
    fehler=1
    echo "-- Fehlschläge ($name)"
    xcrun xcresulttool get test-results tests --path "$ergebnisse/$kurz.xcresult" --compact \
      | python3 -c 'import json,sys
def gehen(k):
    for n in k:
        if n.get("nodeType")=="Failure Message": print("  " + n.get("name",""))
        gehen(n.get("children",[]))
gehen(json.load(sys.stdin).get("testNodes",[]))' || true
    for t in "$bilder"/*fehler.txt; do [ -f "$t" ] && head -n 120 "$t"; done
    echo "-- Server"; tail -n 30 "$umg/server.log" 2>/dev/null || true
    echo "-- Gruppenprobe"; tail -n 30 "$umg/gruppenprobe.log" 2>/dev/null || true
    echo "-- Gegenstelle"; tail -n 30 "$umg/gegenstelle.log" 2>/dev/null || true
  fi
  # shellcheck disable=SC2086
  kill $PIDS 2>/dev/null || true
  xcrun simctl shutdown "$sim" || true
  xcrun simctl delete "$sim" || true
  port=$((port + 1))
done
ls "$bilder" | head -n 40
exit "$fehler"
