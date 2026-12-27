# Low-end graphics
Settings → Customisation → Graphics profile:
- Auto (default): Light on desktop integrated/virtual/software GPUs, desktops with at most four logical CPUs available, or Windows with at most 8 GiB usable physical RAM; Full otherwise.
- Light: preserves the Bento layout and saved preferences, disables glass/element blur, lyrics bloom, animations, video/animated covers and auto-advance, replaces the warped player background with a preblurred static image, removes costly player reflection blur and caps continuous animation at ~30 FPS. Image uploads are spread over more frames.
- Full: previous visual preferences and quality. Audio settings are independent.

## Validation
On the earlier build, a preliminary comparison of equivalent saved visual settings (not the new profile code) used a CPU Vulkan renderer (llvmpipe, four software render threads), 60 frames at 1366×768, Settings/Appearance:
| Setting | Mean frame | Render passes |
|---|---:|---:|
| Existing defaults | 48.44 ms | 5 |
| Existing effects disabled | 25.09 ms | 1 |

This is a software-rendering proxy, not a benchmark of an i7-3612QM or HD 4000. The modified source requires compilation and a new benchmark.

From PowerShell at the repository root, build and run:
```powershell
cargo test --locked --manifest-path native/Cargo.toml --all-targets
cargo build --locked --manifest-path native/Cargo.toml --bin mochy-native
./scripts/test-low-graphics.ps1 -Executable native/target/debug/mochy-native.exe -Frames 120 -CpuThreads 4 -PrivateMemoryLimitMiB 2048 -RequireWindows10 -Require30Fps
```
Run again with `-Software` to test fallback rendering. The script limits the app to four available logical processors and caps its process commit at 2 GiB with a Windows Job Object (not six GiB of whole-system RAM). It saves isolated data and logs p50, p95, p99, maximum frame times, slow frames, peak working set and render passes. It validates the profile choice and reduction in render passes, and optionally fails if p95 exceeds 33.3 ms in Light mode.

On the target laptop, also test real playback, lyrics, scrolling and resizing while watching CPU, memory and GPU usage. Older Intel drivers may not support the existing DX12/Vulkan renderer. Light graphics does not add a new graphics backend and cannot guarantee smooth playback on an unsupported adapter. Software-rendered or VM results do not establish physical-hardware performance.

GitHub-hosted Windows Server CI exercises a four-logical-CPU, 2 GiB process-commit, WARP proxy. For actual Windows 10, register a self-hosted x64 runner with the windows-10 label and manually dispatch Bento Windows verification with windows10=true. The job checks the OS and requires a 33.3 ms p95.
