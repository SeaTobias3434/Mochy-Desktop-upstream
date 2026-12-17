#!/usr/bin/env bash
set -euo pipefail
adb install -r /tmp/mochy-patched.apk
adb install -r /tmp/mochy-test.apk
runner="$(adb shell pm list instrumentation | tr -d '\r' | sed -n 's/^instrumentation:\([^ ]*\) (target=com\.mochy\.mochymusic\.debug)$/\1/p' | head -1)"
test -n "$runner"
adb forward tcp:47890 tcp:47890
core/target/debug/examples/desktop_android_wire_probe > /tmp/mochy-wire-desktop.log 2>&1 &
pid=$!
cleanup() {
  kill "$pid" 2>/dev/null || true
  adb forward --remove tcp:47890 || true
  cat /tmp/mochy-wire-desktop.log || true
  adb logcat -d -s MochyWire:I '*:S' | tail -20 || true
}
trap cleanup EXIT
for i in $(seq 1 50); do
  if grep -q 'WIRE_DESKTOP_SERVER_READY' /tmp/mochy-wire-desktop.log; then break; fi
  kill -0 "$pid"
  sleep 0.1
done
grep -q 'WIRE_DESKTOP_SERVER_READY' /tmp/mochy-wire-desktop.log
adb shell am instrument -w -r -e class com.mochyy.mochymusic.link.DesktopWireInstrumentedTest "$runner" | tee /tmp/mochy-wire-instrumentation.log
grep -F 'OK (1 test)' /tmp/mochy-wire-instrumentation.log
if grep -E 'FAILURES!!!|INSTRUMENTATION_FAILED|INSTRUMENTATION_ABORTED|shortMsg=' /tmp/mochy-wire-instrumentation.log; then exit 1; fi
wait "$pid"
grep -q 'WIRE_DESKTOP_PASS' /tmp/mochy-wire-desktop.log
adb logcat -d -s MochyWire:I '*:S' | grep 'WIRE_ANDROID_TO_DESKTOP'
