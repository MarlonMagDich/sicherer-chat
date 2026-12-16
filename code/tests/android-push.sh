#!/usr/bin/env bash
# Starts a release APK on a connected emulator (google_apis image, `adb root`) and waits until Firebase
# has stored a registration token for the app (BA-25/T05). Prints the length, never the token.
#   tests/android-push.sh app.apk
set -euo pipefail
apk="$1"; paket=de.marlonmagdich.chat
prefs="/data/data/$paket/shared_prefs/com.google.android.gms.appid.xml"
adb root >/dev/null; adb wait-for-device
adb install -r "$apk"
adb logcat -c
# A fresh emulator needs a while until Google services are checked in, and the app asks once per start:
# several starts, each with its own log excerpt of the app process.
for lauf in 1 2 3 4 5; do
	adb shell am force-stop "$paket"
	adb shell monkey -p "$paket" -c android.intent.category.LAUNCHER 1 >/dev/null
	for _ in $(seq 1 9); do
		sleep 5
		laenge="$(adb shell "cat $prefs 2>/dev/null" | grep -oE '[A-Za-z0-9_-]{10,}:APA91[A-Za-z0-9_-]{60,}' | head -1 | wc -c || true)"
		if ((laenge > 60)); then echo "FCM token received at start $lauf ($laenge characters)"; exit 0; fi
	done
	pid="$(adb shell pidof "$paket" || true)"
	echo "start $lauf: no token; app process: ${pid:-none}"
	[[ -z "$pid" ]] || adb logcat -d --pid="${pid%% *}" | grep -vE ' (D|V) ' | sed -E 's/[A-Za-z0-9_-]{30,}/…/g' | tail -40
done
echo "files: $(adb shell "ls /data/data/$paket/shared_prefs /data/data/$paket/files 2>&1" | tr '\n' ' ')"
exit 1
