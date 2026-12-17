# Mochy experimental regression evidence — 2026-12-17

All modifications stay on test/link-audio-probe. No release or upstream merge.

## Verified results

- [Virtual PCM matrix, 87a2b16](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49969479510): 6 configurations × 20 trials; ordinary pause, resume and seek passed in each configuration.
- ACK (milliseconds), same device, **not** acoustic end-to-end handoff. Fixed callback sizes are test-only.

| Frames | Baseline median / p95 / max | Candidate median / p95 / max |
|---:|---:|---:|
|480|20.109 / 20.129 / 20.129|14.819 / 14.828 / 14.832|
|240|14.826 / 14.875 / 15.881|9.533 / 10.596 / 10.596|
|120|13.767 / 14.828 / 14.846|9.523 / 9.541 / 9.545|

Keep production buffer selection unchanged until callback overhead, sustained PCM and OS compatibility are verified. The 240- and 120-frame medians are effectively equal at this precision.

- [General regression](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49970120199): core 69 passed, 2 ignored; native 144 passed, 1 ignored; native build succeeded. Linux UI failed on missing libxkbcommon-x11.so in CI, not an established product bug. Official Android 10.3.1 API29: 3 cold starts (1983, 1398, 1364 ms) and 3 resumes (122, 118, 201 ms), no app crash. During onboarding PSS snapshots 147117 and 301787 kB are not enough to infer a memory leak.
- [Patched Android](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49968689461): compiled and booted API29. No full Link transfer verified.

## New candidate / running tests
- [676d059](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/commit/676d0598f904441b1a7fd1bbe01db1dad60fd76a): recover X11 CI dependencies; longer lifecycle/PSS sampling; real local Media3 queue/seek/ACK instrumentation and upstream unit tests on API29. The real player-component test is not a full service, network or two-device handoff.
- [Native + baseline](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49976791782)
- [Patched Android instrumentation](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49976791805)
- Additional steady virtual PCM / CPU / RSS / queue / error recovery checks and Windows candidate regression are implemented in this next commit. Do not mark as passing until logs confirm each test.

## Still needed
Full app music queue and streaming under real network disruption, paired bidirectional handoff, hardware/driver-specific tests, audible endpoint measurements. Debug and release APK lifecycle metrics are not direct performance comparisons.
