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
sample_pss() {
    local label="$1"
    local pss
    pss="$(adb shell dumpsys meminfo "$PKG" | tr -d '\r' | awk '$1=="TOTAL" && !seen {print $2; seen=1}')"
    echo "ANDROID_PSS_KB label=$label pss=$pss"
}
sleep 20
sample_pss settled_start
for i in $(seq 1 8); do
    adb shell input keyevent KEYCODE_HOME
    sleep 2
    adb shell am start -W -n "$activity"
    sleep 2
    adb shell pidof "$PKG"
    adb shell dumpsys activity activities | grep -E 'mResumedActivity|topResumedActivity' | grep -F "$PKG"
    echo "ANDROID_RESUME_PASS trial=$i"
    sample_pss "resume_$i"
done
sleep 30
sample_pss settled_after_resume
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
# Only exercise the welcome -> terms navigation, never accept any terms or sign in.
coords="$(python3 - <<'PYUI'
import re, xml.etree.ElementTree as E
for n in E.parse('/tmp/mochy-screen.xml').iter('node'):
    if 'Tap anywhere to continue' in (n.get('text') or ''):
        b=list(map(int,re.findall(r'\d+',n.get('bounds',''))))
        if len(b)==4:
            print((b[0]+b[2])//2,(b[1]+b[3])//2)
        break
PYUI
)"
if [ -n "$coords" ]; then
    read -r x y <<< "$coords"
    adb shell input tap "$x" "$y"
    sleep 3
    adb shell uiautomator dump /sdcard/mochy-terms.xml
    adb pull /sdcard/mochy-terms.xml /tmp/mochy-terms.xml
    python3 - <<'PYTERMS'
import xml.etree.ElementTree as E
texts=[n.get('text','') for n in E.parse('/tmp/mochy-terms.xml').iter('node')]
print('ANDROID_TERMS_UI',texts)
assert any('terms of use' in t.lower() for t in texts), 'welcome did not advance to terms'
print('ANDROID_ONBOARDING_NAVIGATION_PASS welcome to terms, no acceptance')
PYTERMS
else
    echo "ANDROID_ONBOARDING_NAVIGATION_NOT_ATTEMPTED welcome label unavailable"
fi
adb logcat -b crash -d | tee /tmp/mochy-crash.txt
if grep -Fq "Process: $PKG," /tmp/mochy-crash.txt; then
    echo "ANDROID_CRASH_FOUND"; exit 1
fi
echo "ANDROID_GENERAL_SMOKE_PASS launch, foreground and resume; no playback or Link claim"
