#!/usr/bin/env bash
# Guard (BA-32, D-39): users read only „mmd. chat“. Fails if the old product name appears in app
# sources, served pages or store metadata; comments are allowed. Optional argument: code root.
set -uo pipefail
cd "${1:-$(dirname "$0")/..}" || exit 2

orte=(android/app/src ios/App ios/Pakete/ChatKern/Sources crates/server/seiten
  android/fastlane/metadata ios/fastlane/metadata)
for ort in "${orte[@]}"; do
  [ -d "$ort" ] || { echo "Guard folder missing: $ort"; exit 2; }
done

alt='Sicherer Chat'
# Comments: in source files a line starting with //, /* or *, or // after code without a string;
# in markup a <!-- … --> around the name. Text files have no comments.
quelle="^[^:]+\.(kt|java|swift):[0-9]+:([[:space:]]*(/\*|\*)|[^\"]*//)"
markup="^[^:]+\.(html|xml|plist):[0-9]+:[^>]*<!--[^>]*$alt[^>]*-->[^>]*\$"
treffer="$(grep -rnI -- "$alt" "${orte[@]}" | grep -vE -- "$quelle" | grep -vE -- "$markup")"
[ -z "$treffer" ] && exit 0
echo "Old product name „$alt“ in user-visible text (use „mmd. chat“):"
echo "$treffer"
exit 1
