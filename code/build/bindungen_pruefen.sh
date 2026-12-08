#!/usr/bin/env bash
# Generates the Swift and Kotlin bindings, compiles each with a small program
# (build/rauchtest/) and runs it against the host libklient: sync and async calls,
# a Klient object and a German error must cross the FFI boundary.
# Needs swiftc (Debian package swiftlang) and Kotlin + JNA + kotlinx-coroutines in
# $KOTLIN_WERKZEUGE (default ~/werkzeuge/kotlin: kotlinc/, jna.jar,
# kotlinx-coroutines-core-jvm.jar). Fails if a toolchain is missing.
set -euo pipefail
cd "$(dirname "$0")/.."
ziel="$(mktemp -d)"
trap 'rm -rf "$ziel"' EXIT
bash build/bindings.sh "$ziel" >/dev/null
erwartet=$'version=0.1.0\nwoerter=12 staerke=3\nbereit=true\neingerichtet=false\nfehler=Die App ist gesperrt. Bitte zuerst entsperren.'
lib="$PWD/target/release"

swiftc -swift-version 5 -Xcc -fmodule-map-file="$ziel/swift/klientFFI.modulemap" -I "$ziel/swift" \
  "$ziel/swift/klient.swift" build/rauchtest/main.swift -L "$lib" -lklient -o "$ziel/rauch-swift"
aus="$(LD_LIBRARY_PATH="$lib" "$ziel/rauch-swift")"
[ "$aus" = "$erwartet" ] || { echo "Swift: $aus"; exit 1; }

k="${KOTLIN_WERKZEUGE:-$HOME/werkzeuge/kotlin}"
cp="$k/jna.jar:$k/kotlinx-coroutines-core-jvm.jar"
"$k/kotlinc/bin/kotlinc" -nowarn -cp "$cp" "$ziel/kotlin/uniffi/klient/klient.kt" build/rauchtest/Rauch.kt \
  -d "$ziel/rauch.jar" 2>/dev/null
aus="$(java -Djna.library.path="$lib" -cp "$ziel/rauch.jar:$cp:$k/kotlinc/lib/kotlin-stdlib.jar" RauchKt)"
[ "$aus" = "$erwartet" ] || { echo "Kotlin: $aus"; exit 1; }
echo "Swift und Kotlin: ok"
