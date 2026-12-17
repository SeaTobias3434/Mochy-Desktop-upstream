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

## Iteration checkpoint — 01:38 ART, 17 Dec
- Earlier virtual PCM run [49968690016](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49968690016) passed; n=20 ACK median/p95/max 20.143/20.184/20.197 ms.
- [9098542](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/commit/9098542560fd266f465403b2cbb65717f48a600f): adds virtual PCM sustained-playback, queue and invalid-file recovery checks, CPU/RSS instrumentation, and Windows compile/test jobs.
- [49977005025](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49977005025), job 154048757886: extended PCM matrix in progress.
- [49977004475](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49977004475), jobs 154048755767/native and 154048756330/core: Windows regression in progress.
- 49976791782: core job 154048064070 completed successfully; native 154048063990 and official Android 154048063674 still running.
- 49976791805: patched Android job 154048063410 still building. Verify logs before concluding that the instrumentation suite runs successfully.
- Free Nemotron Ultra was consulted (generation gen-1797481939-tAD9qQmhcLcSVODW21re); its response was truncated. X11 dependency and lifecycle-testing suggestions were independently checked; unverified thresholds were not adopted.

Next iteration: inspect these exact jobs before rerunning or changing the patches. Investigate any failures and distinguish test harness, runner, and application failures. Do not reduce production callback size from these results alone.

### Windows finding, 01:38 ART
- Job [154048756330](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49977004475/job/154048756330) finished with 68 pass, 1 fail, 2 ignored. The failing test, `local::tests::summarizes_discovered_folders_to_top_music_dirs`, compared hard-coded Unix path separators with native Windows path joins. All other core tests passed, so the failure identifies a test-portability defect, not a demonstrated application failure.
- Nemotron free reviewed this finding (gen-1797482340-BLGgv4lntFWrRT0GCq4R). Its suggested function call did not match the real signature; independently corrected it. New `windows-local-path-test.patch` changes only the test fixture and expected paths, with native joins and the same ordered dedup assertion, not product behavior. `git apply --check` passed locally. Updated Windows workflow will rerun all core tests. No assertion was removed or skipped.

## Verified follow-up, 01:39 ART
- [Windows retest 49977426862](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49977426862), commit c97def27400d9a61ef4efc6000ae653823a43053; core job 154050163264, native 154050162920. Queued/in progress, no result yet.
- [Extended PCM run 49977005025](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49977005025/job/154048757886): success, 120 additional trials. All six configurations passed ordinary pause/resume/seek, real next-track queue transition, malformed-file error plus recovery, and sustained virtual PCM. 5 s observation per configuration, no quiet blocks or buffering samples, stable process RSS within each observation. Results:

| Frames | ACK baseline median / p95 / max (ms) | ACK candidate median / p95 / max (ms) | CPU baseline / candidate (%) | RSS baseline / candidate (kB) | candidate callbacks in 5 s |
|---:|---:|---:|---:|---:|---:|
|480|20.142 / 20.215 / 20.330|14.825 / 15.899 / 15.905|3.39 / 3.59|15404 / 15056|753|
|240|14.845 / 15.855 / 15.905|9.544 / 10.609 / 10.613|4.19 / 4.19|14996 / 15124|1506|
|120|13.784 / 14.844 / 14.848|9.513 / 9.545 / 9.618|5.19 / 5.18|14976 / 15048|3012|

The ACK candidate improves median at the same callback size by ~26%, ~36%, ~31% respectively. The 240-frame and 120-frame medians differ by just 0.031 ms, while the latter doubles observed callbacks and consumes ~1 percentage point more probe-process CPU. Prefer 240 as a further test configuration, not a production setting; CPU is a single 5 s observation per configuration in virtual Linux output, not app battery/whole-device CPU or acoustic handoff. No new production tuning applied.

- [Official Android API29 baseline 49976791782](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49976791782/job/154048063674): success, cold starts 1816/1110/831 ms (median 1110, p95/max 1816); eight foreground resumes 98/48/59/53/49/51/71/67 ms (median 56, p95/max 98). Settled PSS 256725 kB before and 251344 kB after; no monotonic increase across the eight resumes, no detected app crash. Welcome-to-terms UI navigation passed, no acceptance. This is the official release baseline, not a patched APK or playback result. Short observations do not establish leak absence.
- Linux core 154048064070: 69 passed, 2 ignored, confirmed. Native Linux and Android patched tests still running. Continue from actual logs rather than rerunning completed suites.
