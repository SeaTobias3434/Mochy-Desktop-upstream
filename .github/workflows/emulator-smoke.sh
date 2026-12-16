#!/usr/bin/env bash
set -euo pipefail
adb shell getprop ro.build.version.release
adb shell getprop ro.build.version.sdk
adb install /tmp/mochy.apk
adb shell pm path com.mochy.mochymusic
adb shell monkey -p com.mochy.mochymusic -c android.intent.category.LAUNCHER 1
sleep 8
adb shell pidof com.mochy.mochymusic
# Check real emulator -> CI host connectivity separately from Link pairing.
python3 -m http.server 47801 --bind 127.0.0.1 >/tmp/mochy-host-http.log 2>&1 &
hostpid=$!
trap 'kill "$hostpid" 2>/dev/null || true; adb logcat -d -t 120' EXIT
sleep 2
adb shell 'printf "GET / HTTP/1.0\r\n\r\n" | toybox nc -w 5 10.0.2.2 47801' | tee /tmp/emulator-http.txt
grep 'HTTP/1.0 200' /tmp/emulator-http.txt
echo 'APK launch and host connectivity verified; NOT an audio handoff test.'
