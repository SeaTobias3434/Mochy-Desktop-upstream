#!/usr/bin/env bash
set -euo pipefail
# The smoke test measures the debug APK only; release baseline differs in build mode.
bash .github/workflows/android-general-smoke.sh /tmp/mochy-patched.apk com.mochy.mochymusic.debug
adb install -r /tmp/mochy-test.apk
adb shell pm list instrumentation
runner="$(adb shell pm list instrumentation | tr -d '\r' | sed -n 's/^instrumentation:\([^ ]*\) (target=com\.mochy\.mochymusic\.debug)$/\1/p' | head -1)"
test -n "$runner"
# Run upstream instrumentation tests as well as the real local Media3 regression.
adb shell am instrument -w -r "$runner" | tee /tmp/mochy-android-instrumentation.txt
grep -E 'OK \([0-9]+ tests?\)' /tmp/mochy-android-instrumentation.txt
if grep -E 'FAILURES!!!|INSTRUMENTATION_FAILED|INSTRUMENTATION_ABORTED|shortMsg=' /tmp/mochy-android-instrumentation.txt; then exit 1; fi
grep -F 'PauseSnapshotInstrumentedTest' /tmp/mochy-android-instrumentation.txt
echo 'ANDROID_INSTRUMENTATION_PASS actual Android player component, not full app Link handoff'
