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

## 02:30 ART follow-up, 17 Dec

- Windows retest [49977426862](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49977426862) **success**: core job 154050163264 70 passed / 2 ignored (69 unit + 1 integration); native job 154050162920 134 passed / 1 ignored, executable build succeeded. No Windows GUI or hardware audio claim.
- Linux native [154048063990](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49976791782/job/154048063990) **success**: 144 pass / 1 ignored, debug executable starts visible within 2 s on software Vulkan, survives four window resizes. RSS 194072 to 188116 kB, process lifetime-average CPU 82.5% to 43.6% during brief software rendering/startup (not steady-state hardware CPU or a before/after optimization).
- Android patched [49976791805](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49976791805/job/154048063410): debug app and instrumentation APKs built; API29 smoke and **15/15 instrumentation tests passed**, including actual Media3 playback, invalid/stale pause requests, confirmed pause snapshot, stable playhead, queue index, seek, resume, and upstream playlist-access checks. Cold launch 4523/5029/5320 ms (median 5029, max 5320); resume 95/87/84/75/81/73/65/59 ms (median 78, max 95); PSS settled start 338608 kB, settled after eight resumes 305128 kB. Different build mode from official release; no direct performance comparison. Instrumentation uses local fixtures and actual player but not full network/Link handoff.
- The same Android workflow **failed** overall: 440 JVM tests, 433 pass, seven failures: CrossmixTest:437, ModuleSecurityTest:295, SkinParserTest:530, AgslTranspilerTest:171, ShareKaraokeAndCardOnlyTest (three initialization-related failures). No assertion weakened. To distinguish pre-existing failures from experiment regressions, run new pristine pinned upstream baseline with XML diagnostics, same variant, JDK and SDK; do not change those modules before comparing.
- Desktop new suspected race: StreamBuffer::abandon clears storage under mutex, but in-flight producer set_total and push can subsequently allocate or append under that same mutex. New test patch demonstrates the order deterministically and verifies failed streams and next independent stream; fix patch checks dropped under mutex, preserving normal downloads. Both patches pass git apply --check locally. New workflow runs actual native stream.rs via small Symphonia-pinned Rust harness on Linux and Windows, requires baseline reproduce both named tests, and candidate run all buffer tests. These are component-level regressions, not a real remote-network or audio-endpoint result. Do not call fixed until CI verifies.
- OpenRouter requested only nvidia/nemotron-3-ultra-550b-a55b:free with anonymized minimal descriptions. Response timed out (HTTP 200 headers, no complete body); continued with ChatGPT, no other external model. No use of paid model.

### 02:36 ART verified Desktop fix, Android retry, new network component tests
- [fd385f5](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/commit/fd385f54df77154598a0cf587c804eef8d568bc7): [49984685149](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49984685149) succeeded on Ubuntu job 154073824435 and Windows job 154073825030. Both reproduced late push (22 stale bytes) and late set_total (8,388,608 bytes allocated after abandonment) on original code. After the guard both platforms passed all seven tests, including read/wait, abandon, file access, partial failure and independent valid stream. This confirms narrow resource/cancellation defect and corrective patch, not app-wide memory savings. Fix remains experimental.
- Android pristine [49984685151](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49984685151/job/154073824627) failed BEFORE tests: Maven Central HTTP 429 resolving Kotlin Gradle plugins BOM. No XML produced. Added bounded retry for 429/503 only, never for ordinary test failure. The seven prior JVM failures remain unresolved/unclassified.
- New Desktop HTTP experiment compiles actual production take_answer and unwanted functions plus StreamBuffer from the checkout. Actual local TCP/HTTP with reqwest creates wrong-offset 206, truncated response followed by resumed range, 200 fallback and changed-total cases. Minimal patch rejects only parseable misaligned 206 start, preserves existing fallback/unknown header behavior. Requires baseline reproduce exact mutation before candidate tests. Not full device discovery/reconnection or acoustic playback. Patch application verified before CI.
- New Android API29 instrumentation runs actual ChunkedStreamDataSource with OkHttp and local socket fixture; first test exact range sequence/data, second actual early TCP close plus recovery/reopen with exact bytes, third Media3 real WAV playback and seek using range data source. The synthetic hostname is rewritten before any network request to 127.0.0.1; no remote calls or network-security policy changes. Existing instrumentation not rerun. New tests not yet compiled or executed. No claim of full app service, real LAN devices, or audible handoff.

## Execution IDs, 02:37 ART
- Commit [c054c62](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/commit/c054c621794d28198fa3490d4555b4f0ecd07897): [Desktop HTTP 49985185198](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49985185198) job 154075456987, [Android HTTP API29 49985185174](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49985185174) job 154075456991, [Android pristine retry 49985185039](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49985185039) job 154075456741. All running when recorded.
- Follow-up harness review: production unwanted() stops if the producer owns the only Arc. Real playback retains another Arc. The initial standalone HTTP fixture omitted that owner, so it could not reach the intended network response reader. Correct the fixture only, retain a second Arc during all requests, rerun Desktop HTTP, and do not treat the initial runner as evidence of product behavior.
- Initial Desktop HTTP job 154075456987 finished failure in reproduction step (test itself returned OK because unwanted() stopped before reading). The first attempt demonstrates a fixture defect, not correct behavior. Corrected retest [49985285789](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49985285789), job 154075793305, commit [150dfde](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/commit/150dfde79369296ee966024e5bbe73e3ed3ba0f6) retains a player-owner Arc and requires positive partial bytes before transport close.
- Verified 02:39 ART: corrected Desktop [49985285789](https://github.com/SeaTobias3434/Mochy-Desktop-upstream/actions/runs/49985285789/job/154075793305) **success**. Actual production reader on original code accepted wrong offset and mutated position/length 3→6. Candidate rejected it; real prematurely-closed body resumed from positive received offset with exact bytes, HTTP 200 fallback skipped preexisting prefix, mismatch of declared total stopped without splicing. All 8 tests passed (4 network and 4 original buffer). Separate cancellation suite above passed 7 tests on both OSs. Next: integrate both narrow patches into full experimental native candidate and check builds/regressions; do not yet claim hardware or complete app Link stability.
- Android pristine retry and new API29 HTTP instrumentation still running at 02:39. Check their logs as first priority in next iteration, especially the security test failure and Gradle infra. Do not re-run completed tests without reason.
