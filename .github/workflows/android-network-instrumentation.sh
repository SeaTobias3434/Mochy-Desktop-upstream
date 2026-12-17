#!/usr/bin/env bash
set -euo pipefail
adb install -r /tmp/mochy-patched.apk
adb install -r /tmp/mochy-test.apk
runner="$(adb shell pm list instrumentation | tr -d '\r' | sed -n 's/^instrumentation:\([^ ]*\) (target=com\.mochy\.mochymusic\.debug)$/\1/p' | head -1)"
test -n "$runner"
adb shell am instrument -w -r -e class com.mochyy.mochymusic.playback.NetworkRangeInstrumentedTest "$runner" | tee /tmp/mochy-network-instrumentation.txt
grep -F 'OK (3 tests)' /tmp/mochy-network-instrumentation.txt
if grep -E 'FAILURES!!!|INSTRUMENTATION_FAILED|INSTRUMENTATION_ABORTED|shortMsg=' /tmp/mochy-network-instrumentation.txt; then exit 1; fi
echo 'ANDROID_NETWORK_PASS real loopback HTTP, production ranged data source, disconnect/reopen and local WAV on Media3, not full service'
