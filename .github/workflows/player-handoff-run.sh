#!/usr/bin/env bash
set -euo pipefail
adb install -r /tmp/mochy-patched.apk
adb install -r /tmp/mochy-test.apk
runner="$(adb shell pm list instrumentation | tr -d '\r' | sed -n 's/^instrumentation:\([^ ]*\) (target=com\.mochy\.mochymusic\.debug)$/\1/p' | head -1)"
test -n "$runner"
adb forward tcp:47891 tcp:47891
# The desktop engine uses the real CPAL/ALSA path into a virtual sink.
# No acoustic or physical-speaker claim.
pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=mochy_handoff rate=48000 channels=2
pactl set-default-sink mochy_handoff
cat > "$HOME/.asoundrc" <<'ALSA'
pcm.!default {
    type plug
    slave.pcm "pulse"
    hint { show on description "Mochy PulseAudio virtual playback" }
}
ctl.!default { type pulse }
ALSA
export PULSE_SINK=mochy_handoff
export PULSE_LATENCY_MSEC=20
python3 - <<'PYWAV'
import wave,math,struct
with wave.open('/tmp/mochy-handoff.wav','wb') as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000)
    for _ in range(60):
        frame=bytearray()
        for i in range(48000):
            x=int(12000*math.sin(2*math.pi*440*i/48000))
            frame+=struct.pack('<hh',x,x)
        w.writeframes(frame)
PYWAV
pactl list short sinks
aplay -D default -d 1 /tmp/mochy-handoff.wav
pid=''
cleanup() {
  if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; fi
  adb forward --remove tcp:47891 || true
  for label in baseline candidate; do
    [ ! -f "/tmp/player-$label.log" ] || cat "/tmp/player-$label.log"
  done
}
trap cleanup EXIT
for label in baseline candidate; do
  echo "PLAYER_HANDOFF_BEGIN $label"
  timeout 180s "/tmp/mochy-player-$label" /tmp/mochy-handoff.wav "$label" > "/tmp/player-$label.log" 2>&1 &
  pid=$!
  timeout 210s adb shell am instrument -w -r -e class com.mochyy.mochymusic.link.PlayerHandoffInstrumentedTest "$runner" | tee "/tmp/instrument-$label.log"
  grep -F 'OK (1 test)' "/tmp/instrument-$label.log"
  if grep -E 'FAILURES!!!|INSTRUMENTATION_FAILED|INSTRUMENTATION_ABORTED|shortMsg=' "/tmp/instrument-$label.log"; then exit 1; fi
  wait "$pid"
  pid=''
  grep -F "PLAYER_HANDOFF_PASS variant=$label" "/tmp/player-$label.log"
done
for label in baseline candidate; do grep 'PLAYER_HANDOFF_SUMMARY' "/tmp/player-$label.log"; done
