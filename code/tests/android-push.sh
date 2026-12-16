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
adb shell monkey -p "$paket" -c android.intent.category.LAUNCHER 1 >/dev/null
for _ in $(seq 1 36); do
	sleep 5
	laenge="$(adb shell "cat $prefs 2>/dev/null" | grep -oE '[A-Za-z0-9_-]{10,}:APA91[A-Za-z0-9_-]{60,}' | head -1 | wc -c || true)"
	if ((laenge > 60)); then echo "FCM token received ($laenge characters)"; exit 0; fi
done
echo "no FCM token after 180 s; app process: $(adb shell pidof "$paket" || echo none)" >&2
adb logcat -d | grep -iE 'firebase|FIS|AndroidRuntime|GmsClient|SERVICE_NOT|AUTHENTICATION' |
	sed -E 's/[A-Za-z0-9_-]{30,}/…/g' | tail -60 >&2
exit 1
