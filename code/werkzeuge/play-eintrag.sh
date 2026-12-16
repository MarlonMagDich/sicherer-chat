#!/usr/bin/env bash
# Play Store listing (texts, icon, feature graphic, phone screenshots) from android/fastlane/metadata
# into Google Play without a new app build (BA-25/T09).
#   werkzeuge/play-eintrag.sh             – upload into an edit, let Google validate it, discard it
#   werkzeuge/play-eintrag.sh --speichern – the same, then commit. Google sends committed changes for
#                                           review automatically: only when the admin wants the review.
set -euo pipefail
cd "$(dirname "$0")/.."
speichern=0
case "${1:-}" in "") ;; --speichern) speichern=1 ;; *) sed -n '2,7p' "$0" >&2; exit 2 ;; esac
api=werkzeuge/play-api.sh
ordner=android/fastlane/metadata/android/de-DE

edit="$($api POST /edits '{}' | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["id"])')"
trap '$api DELETE "/edits/$edit" >/dev/null 2>&1 || true' EXIT
texte="$(python3 -I - "$ordner" <<'PY'
import json, sys
lies = lambda n: open(f"{sys.argv[1]}/{n}.txt", encoding="utf-8").read().strip()
print(json.dumps({"language": "de-DE", "title": lies("title"), "shortDescription": lies("short_description"),
                  "fullDescription": lies("full_description")}))
PY
)"
$api PUT "/edits/$edit/listings/de-DE" "$texte" >/dev/null
echo "texts ok"
for art in icon featureGraphic phoneScreenshots; do
	$api DELETE "/edits/$edit/listings/de-DE/$art" >/dev/null
	for bild in "$ordner/images/$art.png" "$ordner/images/$art"/*.png; do
		[[ -f "$bild" ]] || continue
		$api BILD "/edits/$edit/listings/de-DE/$art" "$bild" >/dev/null
		echo "$art $(basename "$bild") ok"
	done
done
$api POST "/edits/$edit:validate" >/dev/null
echo "validated by Google"
if [[ "$speichern" == 1 ]]; then
	$api POST "/edits/$edit:commit" >/dev/null
	trap - EXIT
	echo "committed (sent for review)"
else
	echo "discarded (dry run; --speichern commits)"
fi
