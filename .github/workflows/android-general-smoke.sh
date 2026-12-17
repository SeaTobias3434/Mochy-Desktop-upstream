#!/usr/bin/env bash
set -euo pipefail
APK="${1:-/tmp/mochy.apk}"
PKG="${2:-com.mochy.mochymusic}"
adb shell getprop ro.build.version.release
adb shell getprop ro.build.version.sdk
adb install -g "$APK"
adb shell pm path "$PKG"
activity="$(adb shell cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER "$PKG" | tr -d '\r' | tail -1)"
[[ "$activity" == "$PKG/"* ]]
adb logcat -b crash -c
for i in 1 2 3; do
    adb shell am force-stop "$PKG"
    adb shell am start -W -n "$activity" | tee "/tmp/start-$i"
    grep -q 'Status: ok' "/tmp/start-$i"
    sleep 5
    adb shell pidof "$PKG"
    adb shell dumpsys activity activities | grep -E 'mResumedActivity|topResumedActivity' | grep -F "$PKG"
    echo "ANDROID_COLD_START trial=$i"
    grep -E '(ThisTime|TotalTime|WaitTime):' "/tmp/start-$i" || true
done
adb shell dumpsys meminfo "$PKG" | tee /tmp/mochy-meminfo-idle.txt
pid="$(adb shell pidof "$PKG" | tr -d '\r' | cut -d' ' -f1)"
adb shell top -b -n 1 -p "$pid" || true
for i in 1 2 3; do
    adb shell input keyevent KEYCODE_HOME
    sleep 2
    adb shell am start -W -n "$activity"
    sleep 2
    adb shell pidof "$PKG"
    adb shell dumpsys activity activities | grep -E 'mResumedActivity|topResumedActivity' | grep -F "$PKG"
    echo "ANDROID_RESUME_PASS trial=$i"
done
adb shell dumpsys meminfo "$PKG" | tee /tmp/mochy-meminfo-resume.txt
adb shell uiautomator dump /sdcard/mochy-screen.xml
adb pull /sdcard/mochy-screen.xml /tmp/mochy-screen.xml
python3 - <<'PY'
import xml.etree.ElementTree as E
r=E.parse('/tmp/mochy-screen.xml')
for n in r.iter('node'):
    if n.get('text') or n.get('content-desc'):
        print('UI_NODE',n.get('text'),n.get('content-desc'),n.get('resource-id'))
PY
adb logcat -b crash -d | tee /tmp/mochy-crash.txt
if grep -Fq "Process: $PKG," /tmp/mochy-crash.txt; then
    echo "ANDROID_CRASH_FOUND"; exit 1
fi
echo "ANDROID_GENERAL_SMOKE_PASS launch, foreground and resume; no playback or Link claim"
