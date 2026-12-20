# Benchmarks (`yt-rs`)

Host environment for all measurements below: Windows 11, `AMD Ryzen 7 7735HS with Radeon Graphics` (`16` logical cores), `AMD Radeon(TM) 680M` (`2048 MiB` VRAM, `hwdec=auto-safe` -> `d3d11va-copy`), `mpv v0.42.0-269-gafd386480` (`libmpv API 2.7`), `rustc` `--locked` builds. Release packaging: `dist\yt-rs.exe` + `dist\libmpv-2.dll` (`123,267,584` B).

## 1. Reproducible Measurement Protocol
1. **Compile & Test Checks:** Run inside `yt-rs/`:
   - `cargo fmt --check`
   - `cargo check --locked --all-targets`
   - `cargo clippy --locked --all-targets -- -D warnings`
   - `cargo test --locked`
   - `cargo build --release --locked`
2. **Cold-Start Runtime & GPU/Memory Sampling:** Execute `dist\yt-rs.exe` from `$env:TEMP` (polling `PeakWorkingSet64`, `PrivateMemorySize64`, `TotalProcessorTime` every `150 ms`, plus Windows `\GPU Engine(pid_<PID>_*)\Utilization Percentage` and `\GPU Process Memory(pid_<PID>_*)\Local|Shared Usage`):
   - `--probe 5C_HPTJg5ek`, `LXb3EKWsInQ`, `aqz-KE-bpKQ`, `eRsGyueVLvQ`
   - `YT_ROUTE=home`, `YT_ROUTE="search:rust programming"` (`YT_NO_VSYNC=1`, `YT_SHOT`)
   - Playback matrix via `YT_ROUTE=watch:<id>`, `YT_QUALITY=<mode>`, `YT_CODEC=<avc1|vp9|av01>`, `YT_HWDEC=<auto-safe|d3d11va|no>`, `YT_INTERP=1`, `YT_STATS=1`, `YT_TRACE=1`, `YT_NO_VSYNC=1`, `YT_SHOT`
   - Lifecycle scenarios via `YT_BENCH` (`pause/idle`, `seek`, `switch`, `lang`, `shot`, `fullscreen`, `openvid` rapid `A->B->C`, `30s` sustained `4K60`).

*Note: Live YouTube CDN throughput and cold-start `/player` latency vary with network routing (e.g., `2.1 Mbps` vs `92.8 Mbps` during test sessions).*

## 2. Phase 0 Comparison (Pre-Refactor Baseline vs. Post-Refactor Parity)

| Scenario / Metric | Baseline (Pre-Phase 0) | Post-Phase 0 Refactor | Delta / Status |
| --- | --- | --- | --- |
| Release `yt-rs.exe` size | `11,634,688` B | `11,625,472` B | `-9,216` B (`-0.08%`) |
| `cargo clippy --locked` | `0.61s` (`0` warn, warm) | `2.31s` (`0` warn, clean modules) | Pass |
| `cargo test --locked` | `16` passed (`0.15s` exec) | `17` passed (`0.33s` exec, split route+grid test) | Pass |
| `cargo build --release` | `0.55s` (no-op warm) | `14.06s` (full release rebuild) | Pass |
| `--probe 5C_HPTJg5ek` Peak WS / Priv | `130.3 MiB` / `135.9 MiB` (`0.81s` CPU) | `130.6 MiB` / `132.7 MiB` (`0.62s` CPU) | Parity |
| `Home` Peak WS / Priv / Latency | `137.4 MiB` / `134.8 MiB` / `4.69s` (`21` cards) | `127.6 MiB` / `126.2 MiB` / `4.83s` (`17` cards) | Parity |
| `Search` Peak WS / Priv / Latency | `134.6 MiB` / `132.5 MiB` / `4.78s` (`15` cards) | `116.6 MiB` / `123.8 MiB` / `5.50s` (`15` cards) | Parity |
| `Watch 4K30` (`5C_HPTJg5ek`) FPS / `gl_ms` | `30.0 / 30.0 fps`, `0.6 ms` (`drops=2/0`, `cache=19.95s`) | `30.0 / 30.0 fps`, `0.5 ms` (`drops=5/0` post-t=1.07s `0`, `cache=30.03s`) | Parity |
| `Watch 4K30` Peak WS / Priv / CPU | `399.1 MiB` / `475.2 MiB` / `3.25s` | `439.3 MiB` / `541.4 MiB` / `3.02s` (`cache=30s` filled) | Within cache variance |
| `Watch 4K60 HDR` (`LXb3EKWsInQ`) FPS / `gl_ms` | `59.9 / 59.9 fps`, `0.7 ms` (`drops=32/0`, `ao=wasapi opus`) | `60.0 / 59.9 fps`, `0.8 ms` (`drops=23/0` post-t=1.15s `0`, `ao=wasapi opus`) | Parity (`0` steady drops) |
| `Watch 4K60 HDR` Peak WS / Priv / CPU | `669.1 MiB` / `793.1 MiB` / `7.45s` | `642.9 MiB` / `800.2 MiB` / `8.38s` | Parity |

## 3. Phase 1 Comparison (Post-Phase 0 vs. Post-Phase 1 Hardening)

| Scenario / Metric | Post-Phase 0 | Post-Phase 1 Hardening | Delta / Notes |
| --- | --- | --- | --- |
| Release `yt-rs.exe` size | `11,625,472` B | `11,846,656` B | `+221,184` B (`+1.90%`, hardening + bounded IO) |
| `cargo clippy --locked` | `2.31s` (`0` warn) | `2.61s` (`0` warn) | Pass (`0` warnings) |
| `cargo test --locked` | `17` passed (`0.33s`) | `36` passed (`0.58s`, `+19` security/async/HTTP tests) | Pass |
| `cargo build --release` | `14.06s` | `13.87s` | Parity (`-0.19s`) |
| `--probe 5C_HPTJg5ek` Peak WS / Priv / CPU | `130.6 MiB` / `132.7 MiB` (`0.62s`) | `22.5 MiB` / `5.9 MiB` (`0.19s` CPU, `14.34s` wall) | Headless HTTP path (no libmpv/GL init) |
| `Home` Peak WS / Priv / Latency | `127.6 MiB` / `126.2 MiB` / `4.83s` | `130.1 MiB` / `122.9 MiB` / `7.43s` (`36` cards) | Parity (`err=None`) |
| `Search` Peak WS / Priv / Latency | `116.6 MiB` / `123.8 MiB` / `5.50s` | `128.7 MiB` / `121.4 MiB` / `8.78s` (`14` cards) | Parity (`err=None`) |
| `Watch 4K30` (`5C_HPTJg5ek`) FPS / `gl_ms` | `30.0 / 30.0 fps`, `0.5 ms` (`drops=5/0`) | `29.9 / 30.0 fps`, `1.0–1.4 ms` (`drops=7/0` steady `0`, `subs=74`, `comments=20`, `sb=1`) | Parity (`0` steady drops) |
| `Watch 4K30` Peak WS / Priv / CPU | `439.3 MiB` / `541.4 MiB` / `3.02s` | `397.6 MiB` / `480.9 MiB` / `6.38s` | `-41.7 MiB` WS / `-60.5 MiB` Priv |
| `Watch 4K60 HDR` (`LXb3EKWsInQ`) Init / Memory | `642.9 MiB` / `800.2 MiB` | `591.6 MiB` / `671.7 MiB` (`d3d11va-copy`, `vf_fps=59.9`, `net_kbps=3249`, `wasapi opus`) | `-51.3 MiB` WS; steady throughput constrained by host ISP |

## 4. Phase 2 Comparison & Playback Matrix (`yt-rs`)

### 4.1 Baseline Parity (Phase 1 vs. Phase 2)

| Scenario / Metric | Phase 1 | Phase 2 Final | Delta / Notes |
| --- | --- | --- | --- |
| Release `yt-rs.exe` size | `11,846,656` B | `12,180,480` B | `+333,824` B (`+2.82%`, FSM/policy/HDR/audio/controls/Stats) |
| `cargo clippy --locked` | `2.61s` (`0` warn) | `1.37–1.76s` (`0` warn) | Pass (`0` warnings) |
| `cargo test --locked` | `36` passed | `43` passed (`1.21s`) | `+7` playback FSM/policy/failover/control E2E tests |
| `cargo build --release` | `13.87s` | `12.97s` | Fast incremental release build |
| `--probe 5C_HPTJg5ek` Peak WS / Priv / CPU | `22.5 MiB` / `5.9 MiB` (`0.19s`) | `22.6 MiB` / `7.0 MiB` (`0.13s` CPU, `3.82s` wall) | Headless parity |
| `Home` Peak WS / Priv / Latency | `130.1 MiB` / `122.9 MiB` / `7.43s` | `140.0 MiB` / `144.5 MiB` / `4.44s` (`36` cards, `0.11 ms` CPU GL) | Parity (`err=None`) |
| `Search` Peak WS / Priv / Latency | `128.7 MiB` / `121.4 MiB` / `8.78s` | `132.0 MiB` / `132.6 MiB` / `4.29s` (`15` cards, `0.12 ms` CPU GL) | Parity (`err=None`) |
| `Watch 4K30` (`5C_HPTJg5ek`) FPS / GL | `29.9 / 30.0 fps`, `1.0–1.4 ms` GL (`397.6 MiB` WS) | `30.0 / 30.0 fps`, `0.64 ms` CPU GL / `2.04 ms` GPU GL (`418.2 MiB` WS, `2.4%` CPU) | Sub-ms CPU GL; true async GPU timing; `0` steady drops |
| `Watch 4K60 HDR10` (`LXb3EKWsInQ`) | `591.6 MiB` WS (`3.2 Mbps` ISP-capped) | `689.2 MiB` WS, `59.9/59.9 fps`, `0.64 ms` CPU GL / `4.11 ms` GPU GL (`92.8 Mbps` CDN burst) | Sustained 4K60 `p010 -> hable` HDR10 tone-map (`31/0` init drops, `0` steady drops) |

### 4.2 Resolution, Frame Rate, Codec, HDR & Decoder Matrix (`dist\yt-rs.exe`)

| Workload / Video | Resolution & FPS | Codec / PixFmt | Decoder Mode | 1st Frame (ms) | Render / Video FPS | CPU GL / GPU GL (ms) | Steady CPU% | GPU 3D / Dec% | Peak WS / Priv / VRAM (MiB) | Drops (Vo/Dec) | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `aqz-KE-bpKQ` 360p | `640x360 @ 30` | `av1` / `nv12` | `d3d11va-copy` | `3546` | `30.0 / 30.0` | `0.38` / `0.77` | `1.7%` | `-` | `258.3` / `251.5` / `-` | `6 / 0` | Clean 360p HW |
| `5C_HPTJg5ek` 720p | `1280x720 @ 30` | `av1` / `nv12` | `d3d11va-copy` | `4318` | `30.0 / 30.0` | `0.71` / `0.81` | `1.8%` | `9.4%` / `7.2%` | `236.3` / `271.9` / `130.1` loc | `6 / 0` | Clean 720p HW |
| `eRsGyueVLvQ` 24fps (2.35:1) | `1920x818 @ 24` | `av1` / `nv12` | `d3d11va-copy` | `4544` | `24.0 / 24.0` | `0.51` / `1.39` | `1.6%` | `-` | `289.7` / `302.6` / `-` | `4 / 0` | Cinema 24fps |
| `5C_HPTJg5ek` 1080p H.264 | `1920x1080 @ 30` | `h264` / `nv12` | `d3d11va-copy` | `5033` | `30.0 / 30.0` | `0.59` / `0.83` | `1.7%` | `9.7%` / `9.1%` | `293.0` / `337.4` / `156.0` loc | `1 / 0` | Lowest init drops |
| `5C_HPTJg5ek` 1080p VP9 | `1920x1080 @ 30` | `vp9` / `nv12` | `d3d11va-copy` | `3816` | `30.0 / 30.0` | `0.46` / `0.96` | `2.0%` | `11.0%` / `15.4%` | `260.6` / `285.4` / `146.6` loc | `5 / 0` | Clean 1080p VP9 |
| `5C_HPTJg5ek` 1080p AV1 | `1920x1080 @ 30` | `av1` / `nv12` | `d3d11va-copy` | `4439` | `30.0 / 30.0` | `0.84` / `1.01` | `1.7%` | `10.6%` / `13.8%` | `259.1` / `310.7` / `185.6` loc | `6 / 0` | Clean 1080p AV1 |
| `aqz-KE-bpKQ` 1080p60 | `1920x1080 @ 60` | `av1` / `nv12` | `d3d11va-copy` | `5650` | `60.3 / 60.0` | `0.61` / `1.58` | `2.8%` | `-` | `299.1` / `321.6` / `-` | `13 / 0` | Full 60fps |
| `5C_HPTJg5ek` 1440p30 | `2560x1440 @ 30` | `av1` / `nv12` | `d3d11va-copy` | `4017` | `30.0 / 30.0` | `0.51` / `1.27` | `2.1%` | `13.3%` / `24.1%` | `303.5` / `359.8` / `226.5` loc | `5 / 0` | Clean 1440p HW |
| `5C_HPTJg5ek` 2160p30 HW | `3840x2160 @ 30` | `av1` / `nv12` | `d3d11va-copy` | `3212` | `30.0 / 30.0` | `0.64` / `2.04` | `2.4%` | `18.8%` / `51.8%` | `418.2` / `504.8` / `405.0` loc | `5 / 0` | `YT_STATS=1 YT_CAPTIONS=1` |
| `5C_HPTJg5ek` 2160p30 Direct (`YT_HWDEC=d3d11va`) | `3840x2160 @ 30` | `av1` / `yuv420p` | `no` (WGL fail -> SW) | `4910` | `30.0 / 30.0` | `8.09` / `1.74` | `9.2%` | `7.2%` / `0.0%` | `494.2` / `622.8` / `103.4` loc | `6 / 0` | Proves `d3d11va` WGL failure (~3.8x CPU) |
| `5C_HPTJg5ek` 2160p30 SW (`YT_HWDEC=no`) | `3840x2160 @ 30` | `vp9` / `yuv420p` | `no` (SW pref) | `3089` | `30.0 / 30.0` | `0.82` / `2.12` | `4.7%` | `13.3%` / `0.0%` | `513.8` / `553.9` / `103.4` loc | `6 / 0` | `SoftwareOnly` `vp9` saves ~49% CPU vs `av1` SW |
| `5C_HPTJg5ek` 2160p30 Interp (`YT_INTERP=1`) | `3840x2160 @ 30` | `av1` / `nv12` | `d3d11va-copy` | `4264` | `30.0 / 30.0` | `1.09` / `2.05` | `2.0%` | `12.4%` / `31.9%` | `419.4` / `506.1` / `405.0` loc | `5 / 0` | Kept disabled by default (`cpu_gl_ms` +0.45ms) |
| `aqz-KE-bpKQ` 2160p60 SDR | `3840x2160 @ 60` | `av1` / `nv12` | `d3d11va-copy` | `4625` | `60.0 / 60.0` | `1.39` / `2.57` | `3.7%` | `22.2%` / `46.7%` | `426.8` / `532.4` / `421.0` loc | `19 / 0` | Smooth 4K60 SDR |
| `LXb3EKWsInQ` 2160p60 HDR10 | `3840x2160 @ 60` | `av1` / `p010` | `d3d11va-copy` | `3777` | `59.9 / 59.9` | `0.64` / `4.11` | `10.0%` | `38.5%` / `47.9%` | `689.2` / `825.3` / `721.5` loc | `31 / 0` | `bt.2020/pq` -> `hable` 8-bit SDR |

### 4.3 Lifecycle, Interactive Controls & Recovery Measurements

| Test Scenario | Observed Result |
| --- | --- |
| **Paused / Idle Resource Consumption** (`aqz-KE-bpKQ` 1080p60, normal VSync) | Active playing: `1.60%` CPU, `286.3 MiB` WS (`29.7 fps`). Over `4.5s` Paused (`6.6–11.1s`): **`0.063%` CPU (`0.047s` CPU delta)**, `294.2 MiB` WS, **0 trace/render frames**, resuming cleanly at `time_pos=1.67s`. |
| **Seek Latency** (`aqz-KE-bpKQ` 720p60, `3.90s -> 45.0s`) | `BENCH_SETTLED op=seek latency_ms=265 time_pos=45.02` (`265 ms` seek + audio/video restart). |
| **Quality Switch** (`aqz-KE-bpKQ`, `720p -> 360p`) | Switched cleanly to `640x360` (`av01 360p30`, `d3d11va-copy`, `wasapi opus`, `30.0 fps`); settled `BENCH_SETTLED op=switch_360p latency_ms=7000`, and mid-playback switch from `t=48.75s` preserved exact `48.75s` restore position |
| **Audio Language Switch** (`5C_HPTJg5ek` 720p30, default -> `es` -> default) | `lang_es` settled in `3372 ms`; restoring default settled in `3071 ms` while preserving `time_pos=1.27 -> 1.30s` cleanly. |
| **Rapid `A -> B -> C` Video Switching** (`5C_HPTJg5ek -> aqz-KE-bpKQ -> LXb3EKWsInQ`) | Superseded loads cancelled without crash, phantom audio, or false `Playing` phase (`phase=Loading` stayed accurate until settled). |
| **Bounded Error Recovery** (`5C_HPTJg5ek` 360p `av01` edge `403` failure) | Executed all `MAX_RECOVERIES = 3` bounded retries (`rec=3`, `phase=Recovering`) cleanly without infinite loop or crash. |
| **30s Sustained 4K60 SDR** (`aqz-KE-bpKQ` 2160p60) | Over `26s` post-startup window: `1.64%` CPU, `313.7 MiB` WS at exit (`439.8 MiB` peak); accurately entered `phase=Buffering` (`cache=0.00s->0.85s`) without deadlock when ISP throughput dropped to `2.1–3.4 Mbps`. |
| **Screenshots (`TakeScreenshot`) & Visual Inspection** | Saved `396,878 B` (`720p` post-seek) & `74,867 B` (`360p` post-switch) PNG files into `Pictures/yt-rs/`. Inspected PNG captures confirmed crisp 4K30 AV1 & 4K60 HDR10 rendering, captions, buffered bar, and Stats for Nerds overlay with `0` GL errors. |

## 5. Phase 3 Comparison & Adaptive Networking Matrix (`dist\yt-rs.exe`)

Final Phase 3 binary: `dist\yt-rs.exe` (`12,289,536` B), `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings), `cargo test --locked` (`53 passed; 0 failed`).

### 5.1 Phase 2 Baseline vs. Phase 3 `ytchunk://` vs. Native `libmpv` HTTPS (`YT_NO_CHUNK=1`)

| Workload / Mode | 1st Frame (ms) | Seek Latency (`120s`) | Cache (s) | Sustained Throughput / Est BW | Steady CPU% | Peak WS / Priv (MiB) | Drops (Vo/Dec) | Signed URL Leaks | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `1080p60` Phase 2 baseline (`ytchunk://`) | `4201` | `1711 ms` | `30.02` | `~9.6 Mbps` steady (`unsplit 2 MiB`) | `2.6%` | `311.2` / `-` | `-` | `0` | Slow startup from `2 MiB` initial chunk |
| `1080p60` Phase 3 `YT_NO_CHUNK=1` (Native HTTPS) | `2168` | `2804 ms` | `0.33–1.33` | `3.1–3.4 Mbps` (`throttled`) | `2.26%` | `256.7` / `330.7` | `13 / 0` | `4` (`stderr`) | Raw `sig=` URLs logged by `libmpv` |
| `1080p60` Phase 3 `ytchunk://` (`Balanced`) | **`2366`** | **`732 ms`** (`3.8x` faster) | **`30.00`** | **`56.3–77.7 Mbps`** (`48–78 ms` RTT) | `3.12%` | `297.8` / `379.4` | `11 / 0` (`0` steady) | **`0`** | `DL/Cons/Disc = 34.64/20.66/0.00 MiB`, `227/28` hits/miss |
| `2160p60 HDR10` Phase 2 baseline (`ytchunk://`) | `5083` | `-` | `0.43–0.68` | `19.8–21.8 Mbps` (`stalled`) | `-` | `637.1` / `-` | `18 / 0` | `0` | Single-inflight bottleneck |
| `2160p60 HDR10` Phase 3 `ytchunk://` (`Balanced`) | **`2146`** | `-` | **`21.71`** | **`92.2–123.6 Mbps`** (`66–110 ms` RTT) | `11.05%` | `674.4` / `818.1` | **`1 / 0`** | **`0`** | `59.9/59.9 fps`, `DL/Cons = 126.75/103.56 MiB`, `0` rebuf (`YT_NO_VSYNC=1`) |
| `2160p30` Phase 3 `YT_NO_CHUNK=1` (Native HTTPS) | `2763` | `-` | `0.03–2.10` | `3.2–3.3 Mbps` (`rebuf=2/5.7s`) | `0.81%` | `398.3` / `494.2` | `5 / 0` | `4` (`stderr`) | CDN single-connection throttle -> `Buffering` |
| `2160p30` Phase 3 `ytchunk://` (`Stats` clean run) | `-` | `-` | **`30.03`** | **`75.3 Mbps`** (`79 ms` RTT) | `1.99%` | `442.2` / `538.8` | `5 / 0` | **`0`** | `100%` cached (`30.27/18.16 MiB`), `0` retries/refreshes/rebuffers |

*Note: On another `2160p60 HDR10 YT_NO_CHUNK=1` run (`p3_2160p60hdr_native`), YouTube rejected anonymous native HTTPS immediately and Phase 3 cleanly bounded retries (`refreshes=3 -> phase=Error`, `12` native URL stderr lines, `0.02%` CPU).*

### 5.2 `BufferProfile` Resource Budgets (`5C_HPTJg5ek` `2160p30 AV1` `10.3 Mbps`)

| Profile (`YT_BUFFER`) | 1st Frame (ms) | HTTP Buffer (`V+A / Cap MiB`) | Adaptive Chunks (`V/A KiB`) | `mpv` Cache (s) | Total Downloaded / Consumed (`MiB`) | Hits / Misses | Peak WS / Priv (MiB) | Rebuffers |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Balanced` (`default`, `13s` run) | `-` | `29.21 + 1.06 / 48` | `1024 / 256` (`24` tail) | `30.03` | `30.27 / 18.16` | `127 / 18` | `442.2 / 538.8` | `0 (0.0s)` |
| `Low Latency` (`low`) | `3105` | `16.00 + 1.06 / 20` | `1024 / 256` | `30.03` | `26.25 / 18.22` | `130 / 17` | `416.6 / 513.9` | `0 (0.0s)` |
| `Memory Saver` (`memory`) | `3039` | **`9.00 + 0.94 / 12`** | `512 / 128` | `30.03` | **`22.62 / 18.22`** (`-25%` DL) | `128 / 28` | **`398.8 / 495.7`** (`-43 MiB`) | `0 (0.0s)` |
| `Unstable Network` (`unstable`) | **`2014`** | `29.21 + 1.06 / 64` | `729–1024 / 256` | `30.03` | `30.52 / 18.41` | `135 / 14` | `406.5 / 504.1` | `0 (0.0s)` |

### 5.3 Scheduling, Cancellation, Recovery & Live Lifecycle Checks (`dist\yt-rs.exe`)

| Scenario | Observed Result |
| --- | --- |
| **30s Sustained 4K60 SDR** (`aqz-KE-bpKQ`, VSync on) | `2354 ms` 1st frame; `59.9 / 60.0 fps` over `30s`, `cache=30.00s`, `6/0` drops, **`0` rebuffers (`0.0s`)**, `est_kbps=76.6–126.7 Mbps`, `DL/Cons/Disc = 89.00/64.29/0.00 MiB`, `3.13%` steady CPU, `0.48–0.94 ms` CPU GL, `1.61–3.73 ms` GPU GL, `486.9 MiB` Peak WS. |
| **Paused Prefetch Freeze** (`aqz-KE-bpKQ` 1080p60, paused `t=7..16s`) | Held flat at **`dl_mb=16.10` (`+0.00 MiB` downloaded while paused)**, `act=0/0`, `cache=30.00s`, **`0.05%` steady CPU** (`0.062s` CPU over `8.12s`), `0` render frames. |
| **Rapid Multi-Seek** (`45s -> 180s -> 95s -> 260s` in 3s) | Coalesced cleanly onto `t=260.00s` (`BENCH_SETTLED op=seek latency_ms=3860`), `cache=30.00s`, `60.0 fps`, `2.6%` CPU, zero stalled workers. |
| **Rapid `A -> B -> C` Video Switching** (`5C_HPTJg5ek -> aqz-KE-bpKQ -> LXb3EKWsInQ`) | Cancelled superseded workers immediately (`disc_mb=14.90 MiB` accounted) and settled smoothly into `4K60 HDR10` (`59.9/59.9 fps`, `cache=19.00s`, **`0/0` drops**, `110.96/95.59 MiB` DL/Cons, `0` rebuffers). |
| **Bounded Quick-Recovery on Persistent Mid-Stream `403`** (`5C_HPTJg5ek` edge 403 at `12.25 MiB`) | `forbidden_latched` blocked ffmpeg seek/retry loops; `quick_recoveries` capped URL refreshes cleanly (`refreshes=3, retries=7`) and transitioned deterministically to `phase=Error` (stopping the pre-fix `refreshes=8+` loop). |
| **HLS Live / Manifest Bypass** (`YT_QUALITY=hls` on `5C_HPTJg5ek`) | Cleanly bypassed `ytchunk://` (`dl_mb=0.00`, `act=0/0`, `0` chunk allocations) and passed the `.m3u8` URL directly to `libmpv`'s `ffmpeg` curl demuxer. |
| **CLI Probe & Stats for Nerds Screenshot** (`--probe 5C_HPTJg5ek`, `YT_STATS=1`) | `--probe` returned exit `0` (`22` video / `45` audio streams, HTTP `206` probe OK); inspected `p3_stats.png` showed crisp `3840x2160` video + complete Phase 3 network/buffer telemetry with zero URL/credential leakage. |

## 6. Phase 4 Baseline vs. Optimization & Browser Comparison

Host profiling via `bench/profile_p4.ps1` & `bench/profile_edge.ps1` (PDH `GPU Engine`, `GPU Process Memory`, `Energy Meter(RAPL_Package0_PKG)`, WMI `Win32_Process`, `Win32_VideoController`: `1920x1200 @ 60 Hz`, Driver `32.0.21030.11004`; ETW `wpr.exe` returned `0xc5585011` non-elevated).

### 6.1 Release Binary & LTO Profile Trade-off (`cargo build --release --locked`)

| Configuration | `yt-rs.exe` Size | Delta vs Phase 3 | External `.pdb` | Notes |
| --- | --- | --- | --- | --- |
| Phase 3 default (`codegen-units=16`, no LTO, unstripped) | `12,289,536` B | Baseline | Present | Fast incremental link |
| Phase 4 `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"` | `11,932,672` B | `-356,864` B (`-2.90%`) | `4,403,200` B | `~57.6s` clean link; `panic = "unwind"` preserved |
| Phase 4 `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"` (active) | **`11,068,416` B** | **`-1,221,120` B (`-9.94%`)** | `2,863,104` B | `221.3s` clean link; `dist\` total with `libmpv-2.dll`: `134,336,000` B (`128.11 MiB`) |

### 6.2 Startup, Idle RAM, GPU Memory & UI Frame Pacing (Phase 3 Baseline vs Phase 4)

| Scenario | Build | HwndMs / FirstUiMs | Steady CPU% | Peak WS (MiB) | Peak Priv (MiB) | GPU Local / Shared (MiB) | Threads / Handles | `ui_med_ms` / Samples (`14s`) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `idle_home` | Phase 3 Baseline | `478` / `-` | `0.01%` | `151.5` | `152.0` | `52.2` / `17.0` | `54` / `588` | `0.36 ms` (`57`, Step 2) |
| `idle_home` | **Phase 4 (`fat`)** | `560` / **`3 ms`** | **`0.00%`** | **`122.4`** (`-19.2%`) | **`114.9`** (`-24.4%`) | **`36.1`** (`-30.8%`) / `17.0` | **`25`** (`-53.7%`) / **`486`** | **`0.18 ms`** (`45`, `p4_opt`) |
| `idle_search_warm` | Phase 3 Baseline | `158` / `-` | `0.01%` | `116.8` | `130.1` | `44.1` / `17.0` | `47` / `553` | `-` |
| `idle_search_warm` | **Phase 4 (`fat`/`thin`)** | **`156`** / **`3 ms`** | **`0.00%`** | **`97.0–101.1`** | **`101.2–102.0`** | **`36.1`** / `17.0` | **`23`** (`-51.1%`) / **`468–478`** | **`0.28 ms`** (**`18`**) |
| `home_minimized` | Phase 3 Baseline | `156` / `-` | `0.00%` | `125.7` | `141.9` | `52.2` / `17.0` | `52` / `586` | Killed (`-1`) |
| `home_minimized` | **Phase 4 (`fat`/`thin`)** | `159` / **`3 ms`** | `0.06%` (`0.00%` thin) | **`99.5–100.9`** | **`100.4–101.7`** | **`36.1`** / `17.0` | **`23–25`** / **`475–493`** | **`0.27 ms`** (`31`, exit `0`) |

### 6.3 Phase 3 Playback Baseline vs. Microsoft Edge Process Tree

| Workload / App | Procs | Threads / Handles | Steady CPU% | Peak WS (MiB) | Peak Priv (MiB) | GPU Local / Shared (MiB) | RAPL Pkg W (`Net Delta`) | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Microsoft Edge (`aqz-KE-bpKQ` tab, `22s`) | `20` | `429` / `9442` | `10.31%` | `1620.8` | `1158.8` | `111.1` / `25.8` | `31.01 W` (`+6.49 W`, `24.52 W` idle) | Full isolated browser tree |
| `yt-rs` P3 `paused_1080p60` | `1` | `73–77` / `1254–1274` | `0.00–0.04%` | `281.5–283.1` | `341.9–345.7` | `181.8–189.6` / `92.3–96.1` | `13.59–14.11 W` (`+4.18–4.49 W`) | GPU 3D `1.4%` |
| `yt-rs` P3 `minimized_1080p60` | `1` | `71–72` / `1262–1264` | `0.47–0.51%` | `277.1–277.7` | `342.7–343.7` | `186.7–187.1` / `96.1` | `17.07–19.63 W` (`+7.97–9.70 W`) | P3 rendered hidden GL (`6.4%` GPU 3D) |
| `yt-rs` P3 `play_1080p60` (`2977 ms` 1st) | `1` | `70` / `1260` | `~5.89s` CPU | `268.8` | `334.5` | `186.6` / `96.1` | `23.91 W` (`+13.98 W`, `9.93 W` idle) | `59.9 fps`, `0.56/0.79` CPU GL, `0.94/1.14` GPU GL |
| `yt-rs` P3 `play_2160p60hdr` (`2474 ms` 1st) | `1` | `73` / `1244` | `~18.48s` CPU | `692.8` | `856.1` | `741.7` / `551.7` | `33.57 W` (`+23.64 W`, `9.93 W` idle) | `59.9 fps`, `1.22/1.60` CPU GL, `3.91/6.40` GPU GL |
| `yt-rs` P4 `long_idle_home_60s` (`fat`) | `1` | `26` (`18` steady) / `483` (`473` steady) | `0.00%` | `122.1` (`113.6` steady) | `119.6` | `36.1` / `17.0` | `21.49 W` (`+2.80 W`, `18.69 W` idle) | `60s` Home zero-leak stability (`ui_med=0.24 ms`, `p99=1.06 ms`, `386` samples) |

*Live Phase 4 playback (`/player`) re-benchmarking (`play_1080p60`, `play_2160p60hdr`, `minimized_1080p60`, `hidden_1080p60`, `hwdec` variants, `PowerMode` watts, `60s` playback stability) remained blocked on this IP by YouTube's anonymous anti-bot gate (`playabilityStatus LOGIN_REQUIRED: Sign in to confirm you're not a bot`) and was not fabricated.*

## 7. Phase 5 storage verification

### Large local library

The deterministic fixture contains 12,000 history records, a 12,000-item playlist, and 3,000 subscriptions. The checkpointed database was 3,092,480 bytes (2.95 MiB). Times below are repository calls from the Windows development test profile, using 31 samples per query. The test also ran a real worker with a headless egui page at offset 11,000, exported all 12,000 history and playlist records, cleared the cache, and verified all library counts on restart.

| Query | p50 | p95 |
| --- | ---: | ---: |
| Recent history, 50 records | 0.303 ms | 0.406 ms |
| Playlist, 100 records at offset 11,000 | 1.246 ms | 1.576 ms |
| Full 12,000-video queue, IDs only | 12.376 ms | 13.255 ms |
| All 3,000 subscriptions | 9.043 ms | 9.572 ms |

The loopback thumbnail test measured one disk hit on the one warm request, after the cold request made one HTTP call. Corrupting the disk file caused one refetch and repaired it. The `no-store` response produced no disk file. This fixture exercises cache behavior. A production hit rate depends on the images served and the browsing workload.

### Windows desktop and live playback

Run the storage suite using the release binary and an isolated staging directory. The warm case reuses the cold case's portable data. A cold case starts with an empty data root. It does not require evicting the Windows file cache.

```powershell
cargo build --release --locked
$env:TEMP = Join-Path (Get-Location).Path 'target\phase5-test-temp'
New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null
.\bench\profile_p4.ps1 -ExePath (Join-Path (Get-Location).Path 'target\release\yt-rs.exe') -Tag p5_final -Suite storage
.\bench\verify_storage_ui.ps1 -ExePath .\target\release\yt-rs.exe
cargo test --locked large_local_library_pages_and_survives_cache_clear_and_restart -- --nocapture
```

The [final Windows process sample](bench/results/p5_final_storage.csv) used the release build with network access. All six runs exited with code 0. The Watch process reported its playback error in the UI and trace before exiting.

| Workload | Window / first UI | DB initialization | Median UI frame | Steady / peak working set | Steady CPU | Peak threads |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Phase 4 cold Home, 14 s | 560 / 3 ms | — | 0.18 ms | — / 122.4 MiB | 0.00% | 25 |
| Phase 5 cold Home, 14 s | 692 / 4 ms | 28.382 ms | 0.37 ms | 117.3 / 123.2 MiB | 0.00% | 28 |
| Phase 4 Home, 60 s | 498 / 5 ms | — | 0.24 ms | 113.8 / 122.1 MiB | 0.00% | 26 |
| Phase 5 warm Home, 60 s | 159 / 4 ms | 10.183 ms | 0.29 ms | 102.4 / 105.8 MiB | 0.00% | 26 |
| Phase 5 Local History | 168 / 3 ms | 11.627 ms | 0.31 ms | 84.4 / 84.8 MiB | 0.00% | 19 |
| Phase 5 Playlists | 157 / 4 ms | 11.647 ms | 0.29 ms | 80.3 / 84.7 MiB | 0.11% | 19 |
| Phase 5 Storage | 178 / 4 ms | 21.590 ms | 0.43 ms | 81.5 / 86.1 MiB | 0.05% | 19 |

The Phase 4 60-second working set uses the CSV run average. These are single runs with different feed loads. Phase 4 logged 386 UI samples in its 60-second Home run and Phase 5 logged 40 in the warm run. Treat the steady working sets as observations for those runs. The cold native window appeared 132 ms later in the Phase 5 sample. Global settings took 0.114 ms to load on cold Home, and profile settings took 0.155 ms. The final executable is 14,268,928 bytes, up 3,200,512 bytes from Phase 4.

The empty local routes recorded 13 root-process write operations and 16.3 KiB of process I/O writes per run. Home recorded 250 cold and 132 warm root write operations, which include writes to handles such as stdout and do not identify physical disk writes. Home's end-thread sample and per-process write-byte counter were unavailable in these runs. Peak thread counts came from valid live samples.

The [native UI check](bench/verify_storage_ui.ps1) seeds fake library data with Python's standard-library SQLite driver in a disposable portable directory. The packaged binary rendered History, Playlists, Subscriptions, and Storage and preserved 12,000 history records, 12,000 playlist items, 3,000 subscriptions, and zero history rows for the second profile across restarts. The native fixture database was 3,608,576 bytes. The populated routes painted their first UI in 2–3 ms, with median frame times of 0.31–0.46 ms. The final 1240×760 Storage capture showed the profile selector and sign-in button on the wrapped navigation row. Screenshots and per-route traces are under `target/phase5-native-check/`.

The anonymous Watch run initialized libmpv in 232 ms. YouTube returned `playabilityStatus LOGIN_REQUIRED` before the first video frame. The direct probe independently returned the same upstream error.

### Signed-in playback follow-up

The packaged Windows build opened a separate portable library and used the app's saved sign-in. Both runs used `aqz-KE-bpKQ` and exited with code 0.

| Actual playback mode | First video frame | Position at exit | Playback observations |
| --- | ---: | ---: | --- |
| 3840×2160 AV1 at 60 fps source rate, hardware decode | 3.554 s | 26.42 s | 27 playing samples. The final sample reported zero rebuffers, 227 dropped frames, and zero decoder drops. |
| 1920×1080 AV1 at 60 fps source rate, hardware decode | 7.164 s | 25.97 s | 15 playing samples. The final playing sample reported five retries and three stream refreshes. The run logged HTTP 403. |

The first run selected 4K despite the launch quality argument. The second pinned 1080p60 in the temporary profile before launch and confirmed the actual frame size. The 1080p60 run averaged 42.54 rendered fps across playing samples after eight seconds of media time. From 12 seconds of wall time to the final resource sample, it averaged 1.34% host-normalized CPU and a 255.5 MiB working set. The peak sampled working set was 272.4 MiB.

Reopening the temporary SQLite database confirmed that the first run persisted watch history and resume at 26.43 seconds with completion unset. These runs verify signed-in playback and progress persistence. Sustained 60 fps, playback GPU utilization, and physical storage I/O during playback remain open.

## 8. Phase 6 verification

The Windows smoke suite stages the release executable and libmpv and uses an isolated portable library. The browse suite explicitly skips saved sign-in and covers cold and warm startup, public search, debounced suggestions, filtered search, a channel handle, public playlists, and the queue route. The playback suite uses the saved account if available and opens a timestamped YouTube link. Both suites collect application traces and sampled process working set and CPU.

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
.\bench\verify_phase6.ps1 -ExePath .\target\release\yt-rs.exe -Suite browse
.\bench\verify_phase6.ps1 -ExePath .\target\release\yt-rs.exe -Suite playback
```

The 91-test suite includes URL origin validation (`/embed/`, `/v/`, `/e/`, `/c/`, `/user/`, Unicode handles), official/sanitized chapters & rich description tokens, channel `About`/`Posts`/`feedFilterChipBarRenderer`/Mixes, mock HTTP RYD/DeArrow/SponsorBlock/LiveChat/account confirmation, stale & repeated continuations, SQLite v1→v2 migration & persistent queue restore, `RepeatMode` cycles, unavailable skip loop guards, 12-route search snapshot & scroll restoration, offline anonymized search fallback, private session enrichment suppression, local content filters/`UndoHideFilter`, and ordered playlist import with profile isolation. Phase 4's large-feed/120-comment UI test and Phase 5's 12,000-entry library test continue to pass.

### Final Phase 6 release build & Windows live verification (`2026-12-14`, `yt-rs/dist/yt-rs.exe`: `15,844,864` B; `libmpv-2.dll`: `123,267,584` B)

| Case | Exit | First UI (ms) | Peak WS (MiB) | Steady WS (MiB) | Steady CPU (%) | Observed Result & Trace Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `home_cold` (`home`) | `0` | `5` | `131.8` | `126.6` | `0.03` | `videos=36 links=11 tabs=2`, `ui_med=0.18 ms (p95=0.38)` |
| `home_warm` (`home`, 60s) | `0` | `4` | `105.4` | `102.6` | `0.01` | `videos=36 links=11 tabs=2`, `ui_med=0.26 ms (p95=0.55)` |
| `search` (`rust programming`) | `0` | `5` | `105.0` | `103.8` | `0.02` | `videos=46 -> 70`, `TRACE_SUGGESTIONS count=6`, `ui_med=0.19 ms` |
| `filtered_search` (`channels`) | `0` | `5` | `103.7` | `103.7` | `0.00` | `links=20` channel results, `ui_med=0.20 ms` |
| `channel` (`@YouTube`) | `0` | `5` | `103.5` | `103.5` | `0.00` | `videos=66 tabs=7`, `ui_med=0.14 ms` |
| `vanity_c` (`/c/LinusTechTips`) | `0` | `4` | — | — | — | Resolved via `navigation/resolve_url`; `videos=97 links=24 tabs=9 more=true`, `ui_med=0.23 ms` |
| `playlist` (`PLZHQOb...`) | `0` | `4` | `102.2` | `99.9` | `0.02` | Loaded `videos=16`; `more:5` logged `[yt-rs error] YouTube returned an unrecognized continuation` on finite playlist's trailing recommendation token |
| `long_playlist` (`UUBR8...`) | `0` | `4` | `113.1` | `102.3` | `0.16` | Paginated `videos=100 -> 200 -> 300`, `ui_med=0.22 ms` |
| `queue` (`home + enqueue`) | `0` | `5` | `116.0` | — | — | `ui_med=0.30 ms`, clean exit |
| `timestamp_watch` (`youtu.be/aqz-KE-bpKQ?t=35s`, 30s) | `0` | `23` | `499.7` | `489.2` | `3.69` | `FirstFrame=3037 ms`, `3840x2160 av1 d3d11va-copy nv12 wasapi opus`, `render_fps=60.0 ui_fps=60.0 vf_fps=60.0`, `cpu_gl_med=0.81 ms`, `gpu_gl_med=2.22 ms`, `avsync=+0.0ms`, `drops=1/0`, `rebuf=0/0.0s`, `dl=88.19 MiB` / `cons=63.53 MiB` |
| `short_vid` (`youtube.com/shorts/aqz-KE-bpKQ?t=5`) | `0` | `4` | — | — | — | `TRACE_MPV_INIT=200 ms`, `FirstFrame=3867 ms`, `3840x2160 av1 2160p60 d3d11va-copy`, WASAPI restart `@5.00s` |

## Phase 9 Windows measurements, 2026-12-15

### Comparison method

The pre-redesign executable was 16,784,896 bytes. The first Phase 9 candidate was 17,046,528 bytes. Both used the same pinned libmpv DLL on the same Windows x64 machine. Run bench/profile_p4.ps1 with -Suite core, an isolated YT_DATA_DIR, YT_SIGNED_OUT=1 and separate -Tag values. Local CSV files are in target/p9-results. The historical tag "final" identifies the first candidate, before collection dragging, settings search, icon reuse and optional mini video.

First UI measures the first egui pass inside the app. Window time measures the first process window handle observed by the harness. Neither measures network readiness. Steady samples start at six seconds, CPU is normalized across logical processors and WS is mean working set. Each suite has nine processes. All 18 exited with code zero. One older run overlapped compilation. Network responses and hardware power states can vary.

| Workload | Build | Window ms | First UI ms | Steady CPU % | WS MiB | UI median / p95 ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Home, 36 videos and 11 links | Before | 931 | 5 | 0.00 | 127.0 | 0.24 / 0.53 |
| Home, 36 videos and 11 links | First candidate | 579 | 6 | 0.01 | 136.0 | 0.22 / 0.44 |
| Search, 47 videos and 1 link | Before | 170 | 8 | 0.02 | 98.7 | 0.27 / 0.57 |
| Search, 47 videos and 1 link | First candidate | 166 | 6 | 0.05 | 107.2 | 0.25 / 0.51 |

The Phase 4 record reports a 11,068,416-byte executable, 3-4 ms first UI and a 122.4 MiB Home peak. That build predates the persistent library and desktop features. Its live playback was blocked. Here the first candidate peaked at 148.6 MiB on Home. The 9.0 MiB steady Home increase over the immediate baseline warrants repeat sampling.

### Playback and frame pacing

The original 1080p60 case actually rendered 3840x2160 and the HDR run hit HTTP 403. Comparing those rows as identical video workloads would be misleading. After fixing launch preferences, both requested resolutions were confirmed via TRACE_FIRST_FRAME. Both used AV1 and d3d11va-copy with WASAPI Opus, and logged zero rebuffer events. The GPU decode counter reported 0% despite the active decoder. Treat decode utilization as unresolved.

| First candidate | First frame ms | CPU % | WS MiB | GPU 3D % | Local GPU MiB | Render fps | Drops | UI median / p95 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| 1920x1080 60 nv12 | 3643 | 2.24 | 287.1 | 10.7 | 184.6 | 51.4 | 137/0 | 1.37 / 2.73 |
| 3840x2160 60 p010 | 3259 | 6.04 | 654.0 | 40.5 | 717.8 | 51.5 | 146/0 | 2.13 / 6.16 |

Paused 1080p measured 0.01% CPU and 264.8 MiB. Browsing with video hidden measured 0.58% and 280.5 MiB. Its 593/0 drops include intentionally suppressed presentation. The lifecycle case switched videos, selected 360p, entered and exited fullscreen, sought to 60 s and closed at 64.97 s.

### Matched 4K60 diagnostic

Four signed-out 19-second runs used fresh data directories, aqz-KE-bpKQ, Auto, 3840x2160 AV1 nv12, d3d11va-copy and zero rebuffer events. The release linker was active during this diagnostic. CPU samples start around eight seconds. FPS is the last trace sample. Drops are cumulative. Logs are under target/p9-matched.

| Build | Vsync | First frame ms | CPU % | Render fps | UI fps | Drops | UI median / p95 ms |
| --- | --- | ---: | ---: | ---: | ---: | --- | ---: |
| Before | Default | 3092 | 3.326 | 49.9 | 49.9 | 133/0 | 1.52 / 5.74 |
| First candidate | Default | 3455 | 3.709 | 50.3 | 50.3 | 163/0 | 1.45 / 6.17 |
| First candidate | YT_NO_VSYNC=1 | 3357 | 6.192 | 59.9 | 137.8 | 25/0 | 0.95 / 2.34 |
| Before | YT_NO_VSYNC=1 | 2569 | 5.250 | 60.0 | 144.0 | 2/0 | 0.96 / 2.58 |

Both executables showed similar pacing under default sync. Disabling sync doubled UI work and increased CPU while restoring the final frame rate. Keep the default for now. The data support further investigation of display scheduling and power conditions. A single short run per condition cannot establish sustained parity or isolate driver behavior.

### Second candidate with optional embedded video

The 17,065,472-byte executable includes settings search, shared tray icon, optional mini video and collection dragging. The release9_core.csv suite used the same pinned DLL after compilation finished. Windows reported an AMD Radeon 680M, a 1920x1200 display at 60 Hz and the Balanced power plan. The nine processes exited successfully. Test compilation started during the latter portion of this suite, after the playing runs.

| Workload | First UI ms | First frame ms | Steady CPU % | WS MiB | Local GPU MiB | Drops |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Home | 8 | - | 0.00 | 136.3 | 36.1 | - |
| Search | 7 | - | 0.00 | 107.9 | 36.1 | - |
| Minimized Home | 6 | - | 0.00 | 106.8 | 36.1 | - |
| 1080p60 | 7 | 3616 | 2.37 | 287.2 | 185.6 | 115/0 |
| 2160p60 p010 | 8 | 2887 | 5.81 | 696.3 | 725.7 | 190/0 |
| Paused 1080p | 8 | 3159 | 0.00 | 266.4 | 182.1 | 12/0 |
| Minimized 1080p | 7 | 3235 | 2.59 | 277.0 | 183.1 | 96/0 |
| Background 1080p | 8 | 2906 | 0.65 | 276.5 | 186.1 | 493/0 |
| Video, quality, fullscreen and seek | 8 | 2925 | 1.82 | 255.2 | 170.5 | 0/0 |

The lifecycle log recorded 720p30 at 2,925 ms and 720p60 at 7,173 ms after switching. The CSV retains only the latter timestamp. Playback ended the sample at 360p30 and 64.97 seconds after a seek to 60. Both 60 fps test videos decoded via d3d11va-copy. The 1080p and 4K cases averaged 51.9 and 51.0 rendered fps, with UI median/p95 of 1.41/2.73 ms and 2.06/5.96 ms respectively. Home and Search median/p95 were 0.23/0.44 ms and 0.25/0.46 ms. Zero CPU values are rounded. GPU decode usage and battery consumption remain unverified.

### Mini-player and native PiP

The second candidate ran three signed-out 22-second 1080p60 AV1 cases. For the first two, navigation switched to Music at six seconds. The third launched with --pip. CPU measurement starts around eight seconds. WS is the last sample and FPS is the last trace sample. Another build was linking during this comparison.

| Presentation | CPU % | WS MiB | Render fps | UI median / p95 ms |
| --- | ---: | ---: | ---: | ---: |
| Controls only | 0.681 | 284.0 | 0.0 | 1.21 / 31.91 |
| Embedded video | 2.066 | 278.8 | 50.0 | 1.30 / 2.91 |
| Native PiP | 2.559 | 277.6 | 49.8 | 4.99 / 23.65 |

The UI distributions include startup and the transition. The controls-only run suppressed video presentation and reached 1.0 UI fps. Embedded video cost 1.385 additional CPU percentage points in this sample. This supports keeping video opt-in. A separate scroll experiment encountered CDN 403 responses during 4K playback. The narrow-window rerun at 1080p loaded 20 comments.

### Post-fix release and portable archive

The optimized executable measures 17,070,080 bytes, up 285,184 bytes (1.70%) from the immediate baseline. The 54,886,146-byte ZIP and 41,711,038-byte installer use the same staged executable. The six staged files total 140,366,988 bytes. Installed disk usage requires a clean-machine test.

The staged executable rendered 3840x2160 AV1 via d3d11va-copy in 3,929 ms. At five seconds of media it reported 49.8 fps, 65/0 drops, zero rebuffer events and WASAPI Opus. This short screenshot run overlapped package compression.

Two sequential launches from one fresh portable extraction used the same video and 1080p60 setting. Both exited with code zero. Safe mode plus private mode selected software H.264 in 5,016 ms with a 5 ms first UI. The database had zero history, resume and search rows. Normal launch selected AV1 d3d11va-copy in 3,421 ms with a 7 ms first UI. The database then held one history row, one resume row and zero searches. Normal playback reached 12.32 s with 51.5 fps, 115/0 drops and zero rebuffer events. The different codecs preclude a direct performance comparison.

## FixPhase 4 — Linux sandbox UI measurements (2026-12-17)

Environment: Linux sandbox (no root), `Xvfb` 1280x800, Mesa llvmpipe software
EGL (`libEGL` unpacked from Debian `libegl1`/`libegl-mesa0` into user space),
release build with a local GTK/webkit pkg-config + stub-library shim. These
numbers are **not comparable** with the historical Windows hardware-accelerated
measurements above; they compare the same workload on the same software
renderer before/after the FixPhase 4 motion changes.

Workload: launch to Music fallback feed with live network (36 cards, thumbnails
decoding), `YT_TRACE=1`, clean app close after 30 s (`YT_BENCH="close:30"`),
`TRACE_PERF_SUMMARY` frame statistics.

| Build | Samples | UI median ms | UI p95 ms | UI p99 ms |
| --- | ---: | ---: | ---: | ---: |
| Baseline (`72ec6c1`) | 57 | 0.18 | 0.60 | 1.65 |
| FixPhase 4 (morphs, fades, theater animation) | 64 | 0.18 | 0.73 | 5.53 |

The median UI frame cost is unchanged (`0.18 ms`). The p95/p99 tails overlap
within run-to-run noise of software rendering plus live network thumbnail
arrival (sample counts differ because repaint demand differs per run); the
morph/fade system adds no measurable median cost and stops requesting repaints
once settled (`eased_progress` bounds the repaint window to the 150 ms
animation). Animated transitions (route fade, theater, skeleton fade) repaint
only during their 150 ms window by design.

Startup: `TRACE_FIRST_UI elapsed_ms=3 route=feed` (unchanged from baseline).
Playback on this host IP is gated by YouTube's anonymous `LOGIN_REQUIRED`
anti-bot challenge (pre-existing, documented in KNOWN_ISSUES), so watch-page
measurements captured the error/retry path rather than live decode.


## Windows 60-second AV1 and VSync comparison (2026-12-19)

Reused the [verified Windows release](dist/windows-fp1-reverify-3656ade5e5ba/yt-rs.exe), SHA-256 `69f9e43842ec6fdef41342360ef771913484bb369fb8705c80613f629d2fc38e`. The EXE embeds Git base `3656ade5e5ba5224` and includes the corrective source edits now committed at `ff6655e35ac3a29bb5a7304e5ca8ceb5dfe23440`. The 79 build inputs matched their recorded SHA-256 fingerprint `c37b6cd1ad1182ad1beef0559d8b2b96eac7c86c6b998915a06014f71bb2494d`. The staged libmpv matched the recorded pin.

Windows 11 26H2 build 26300.10253, 1920x1200 at 60 Hz, 16 logical CPUs, AC power, Windows Balanced plan with the Max Performance overlay, and the app's Balanced power and buffer settings. No Cargo, rustc, MSVC compiler or linker process was present at launch or during the measurement samples. Runs were sequential in fresh signed-out portable profiles, using the same window geometry and a 35s URL start. Each matched pair used the same video, quality, codec selector and default chunked transport. The 1080p SDR pair used `aqz-KE-bpKQ` with NV12. The 4K HDR pair used `LXb3EKWsInQ` with P010. All qualifying runs used AV1, `d3d11va-copy` and WASAPI Opus.

The measurement window started after six consecutive stable one-second samples at the requested size and source cadence. The next full 60 seconds ran through the first trace sample at or after the deadline. FPS columns use interval-weighted averages. Drops are renderer/decoder counter changes during that window. CPU is process usage normalized across logical CPUs. RAM is sampled process working set. GPU percentages are per-process 3D and AMD driver-reported Video Codec 0 engine usage. The separate Video Decode 1 counter read 0% despite confirmed hardware decoding, so it does not establish decoder utilization. All qualifying windows reported zero rebuffer events, zero seconds rebuffering and zero decoder drops. [Samples and aggregate](target/windows-playback-bench-3656ade5e5ba/summary.json) and [runner](target/windows-playback-bench-3656ade5e5ba/run.py)

| Video | VSync | Window s | Render / UI FPS | Render / decoder drops | CPU | GPU 3D / Video Codec 0 | RAM mean / peak MiB | Min. buffer s | Evidence |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 1080p60 SDR | On | 60.11 | 59.9 / 59.9 | 4/0 | 1.83% | 14.9% / 28.7% | 288.4 / 304.6 | 30.00 | [Trace](target/windows-playback-bench-3656ade5e5ba/av1-1080-on/playback.log) |
| 1080p60 SDR | Off | 60.22 | 60.0 / 136.3 | 0/0 | 2.99% | 20.1% / 28.5% | 291.9 / 307.1 | 30.00 | [Trace](target/windows-playback-bench-3656ade5e5ba/av1-1080-off-clean/playback.log) |
| 4K60 HDR | On | 60.53 | 59.7 / 59.8 | 13/0 | 5.88% | 51.1% / 61.5% | 704.2 / 712.5 | 21.07 | [Trace](target/windows-playback-bench-3656ade5e5ba/av1-4k-on-hdr/playback.log) |
| 4K60 HDR | Off | 60.21 | 59.4 / 168.4 | 35/0 | 11.20% | 66.4% / 60.6% | 680.9 / 690.5 | 21.14 | [Trace](target/windows-playback-bench-3656ade5e5ba/av1-4k-off-hdr-repeat/playback.log) |
| 4K60 SDR, native HTTPS | On | 60.32 | 59.9 / 59.9 | 4/0 | 3.21% | 31.0% / 59.8% | 469.5 / 491.0 | 11.43 | [Trace](target/windows-playback-bench-3656ade5e5ba/av1-4k-on-native/playback.log) |

The first four rows are the matched VSync comparisons. The native HTTPS 4K SDR row is a supplemental baseline. It reached 59.9 FPS with VSync on, close to Phase 6's ~60 FPS on the same SDR video. The Phase 9 matched 4K SDR diagnostic showed 49.9-50.3 FPS with default VSync. This run did not reproduce that sustained ~50 FPS result. The 4K HDR pair held 59.7/59.4 render FPS with sync on/off. VSync off raised UI FPS from 59.8 to 168.4, CPU from 5.88% to 11.20%, and GPU 3D usage from 51.1% to 66.4%. HDR renderer drops rose from 13 to 35, and the lowest one-second render sample fell from 56.6 to 39.8 FPS. This is a measured pacing and resource cost of disabling VSync on this host. The 1080p matched pair also showed extra UI work and CPU with VSync off. Historical run windows, transport and host load differed, so the reported results do not establish which code change or host condition produced Phase 9 pacing.

**Startup and fallback evidence.** Both default-transport 4K SDR attempts reported HTTP 403 and dropped to 1080p. Native HTTPS yielded the qualifying 4K SDR VSync-on row. Its VSync-off attempts also fell back after load errors. The first HDR VSync-off attempt fell back after HTTP 403. The second completed the matched HDR run. The initial 1080p VSync-off pass completed after a startup refresh switched audio to AAC. The table uses the clean AV1/Opus rerun. These observations confirm a 4K startup/recovery issue in this sample. Its relationship to a particular build or VSync setting is unconfirmed. [4K SDR VSync on](target/windows-playback-bench-3656ade5e5ba/av1-4k-on/playback.log), [4K SDR VSync off](target/windows-playback-bench-3656ade5e5ba/av1-4k-off/playback.log), [HDR first attempt](target/windows-playback-bench-3656ade5e5ba/av1-4k-off-hdr/playback.log), [1080p startup refresh](target/windows-playback-bench-3656ade5e5ba/av1-1080-off/playback.log)

### Manual verification

1. Open Big Buck Bunny (`aqz-KE-bpKQ`) at 35 seconds in the [verified EXE](dist/windows-fp1-reverify-3656ade5e5ba/yt-rs.exe). Select 2160p60 and open Stats for Nerds. Check for 3840x2160, AV1 and hardware decoding throughout a minute of stable playback. A change to 1920x1080 following a recovery reproduces the observed fallback.
2. For HDR pacing, open `LXb3EKWsInQ` at 35 seconds at 2160p60. Use a 60 Hz display on AC power, keep the window visible and leave compilation idle. Start from PowerShell with `YT_TRACE=1`, `YT_QUALITY=2160p60` and `YT_CODEC=av01`. In the first launch leave `YT_NO_VSYNC` unset. Close the app, set `YT_NO_VSYNC=1`, and repeat using the same window and quality.
3. After playback stabilizes, compare 60 seconds of `render_fps`, `ui_fps` and the change in `drops`. Watch for extra render drops or short FPS dips with sync disabled. Confirm `rebuf` and the decoder-drop counter stay at zero.

**VERDICT: PASS** for completing the four matched measurement windows. The 4K startup fallback and added HDR pacing cost with VSync off were observed.

## Integrated FP4.3 and FP4.4 Windows benchmarks (2026-12-20)

### Manual quality-switch latency

Compared the verified [FP4.3-only EXE](dist/windows-fp43-e624e50/yt-rs.exe), SHA-256 `d65eb27d7ba18fb2177ffb1aff4c24552bd7a74d0c54fb4f0f779afd9a981eb6`, with the [fresh merged EXE](dist/windows-fp43-fp44-merged-e624e50/yt-rs.exe), SHA-256 `ebff86ac7f774ec68dd470b96b96f33e82fe295700b5588f24d845b716cc58c6`. Both used the pinned libmpv, public `aqz-KE-bpKQ` at 35s, AV1, identical portable-profile settings, VSync on, Windows Balanced power plan and the same live CDN transport. The player runs were serial. The first qualifying pair used 21s and 40s from launch, and the matched repeat gave initial loading more time with commands at 36s and 58s. The actual position at selection differed because initial loading and buffering on the live CDN varied. Timings have approximately one-second trace sampling resolution.

The first-motion column uses the first trace sample at the requested decoded dimensions with rendered frames near the logged selection position. Sustained motion requires a second advancing sample at that resolution in Playing. Window captures verify the previous frame and the subsequent scene progression. A transient first-motion sample can precede rebuffering. No `BENCH_SETTLED` line determines these timings.

| Matched run | Switch | Baseline first / sustained (s) | Merged first / sustained (s) | Merged minus baseline, sustained (s) |
| --- | --- | ---: | ---: | ---: |
| 1 | 2160p to 1080p | 9.90 / 9.90 | 6.16 / 6.16 | -3.74 |
| 1 | 1080p to 2160p | 6.33 / 10.40 | 10.65 / 13.91 | +3.51 |
| Extended startup | 2160p to 1080p | 6.86 / 6.86 | 4.72 / 4.72 | -2.14 |
| Extended startup | 1080p to 2160p | 12.59 / 12.59 | 13.29 / 20.45 | +7.86 |

Both measured 1080p switches were faster on the merged build. Both returns to 2160p were slower by the sustained metric and encountered buffering in the merged build. The available CDN throughput and starting buffers varied, so these samples do not isolate the size of a code-path change. The second original pair is excluded because the merged EXE remained without a decoded startup frame for 60s. Its baseline reached 1080p in 5.00s and 2160p in 5.51s. The extended-startup pair is the replacement comparison. [Initial baseline](target/windows-fp43-fp44-merged-e624e50/baseline-switch-1/evaluation.json), [initial merged](target/windows-fp43-fp44-merged-e624e50/merged-switch-1/evaluation.json), [extended baseline](target/windows-fp43-fp44-merged-e624e50/baseline-switch-margin/evaluation.json), [extended merged](target/windows-fp43-fp44-merged-e624e50/merged-switch-margin/evaluation.json), [excluded merged run](target/windows-fp43-fp44-merged-e624e50/merged-switch-2/trace.log)

Both merged captures retained a video scene and the timeline through each verified switch. The matching baseline captures showed the loading thumbnail. In the extended 4K return the merged viewport retained the preceding scene for roughly 20s before visibly progressing. [Baseline visual evidence](target/windows-fp43-fp44-merged-e624e50/baseline-switch-margin/extended-switches.png), [merged visual evidence](target/windows-fp43-fp44-merged-e624e50/merged-switch-margin/extended-switches.png)

**Paused switch.** In the extended-startup pair the baseline resumed moving 1080p video 1.01s after explicit Resume and advanced from 51.17s. The merged trial was already recovering from an HTTP 403 before Pause, and remained at 37.15s with no decoded 1080p for the 16s observed after Resume. This run supplies a stalled paused-switch observation without a comparable merged latency. [Baseline samples](target/windows-fp43-fp44-merged-e624e50/baseline-switch-paused-margin/evaluation.json), [merged samples](target/windows-fp43-fp44-merged-e624e50/merged-switch-paused-margin/evaluation.json), [merged frames](target/windows-fp43-fp44-merged-e624e50/merged-switch-paused-margin/pause-switch.png)

### Auto quality and controlled media delivery

The test relay limited aggregate downstream media tunnel traffic to 4.00 Mbps per process, with no system-wide network change. Measured per-second traffic includes transport overhead and can be below the limit when the player already has a full buffer. Starting with the same SDR fixture at 35s, both builds requested 2160p automatically and chose 1080p on low upstream throughput before the cap began at 28s. The baseline downgrade decision was at 19.47s and the merged decision at 21.27s. The 90s cap measurements averaged 2.77 and 2.94 Mbps and peaked at 4.24 and 4.19 Mbps in one-second bins. Both finished the cap with around 30s of buffer, continued at 1080p for more than 46s after release, and changed quality zero times in that post-cap interval. Those two runs provide post-release stability observations but cannot attribute the downgrade to the imposed cap. [Baseline metrics](target/windows-fp43-fp44-merged-e624e50/baseline-abr-cap/evaluation.json), [merged metrics](target/windows-fp43-fp44-merged-e624e50/merged-abr-cap/evaluation.json), [merged relay](target/windows-fp43-fp44-merged-e624e50/merged-abr-cap/result.json)

In the SDR refusal controls, the baseline chose 720p before the timed 4 Mbps cap, averaged 2.94 Mbps in the capped window before the refusal, and received zero bytes for the 13s refusal. Two reload attempts followed. The first post-recovery moving video was still 720p. It later upgraded to 1080p once full bandwidth returned. The merged EXE hit HTTP 403 during startup, 33.6s before the imposed refusal. There was no decoded frame or post-refusal media delivery to measure. The SDR pair does not verify the starvation-window change. [Baseline metrics](target/windows-fp43-fp44-merged-e624e50/baseline-abr-refusal/evaluation.json), [merged trace](target/windows-fp43-fp44-merged-e624e50/merged-abr-refusal/trace.log), [merged relay](target/windows-fp43-fp44-merged-e624e50/merged-abr-refusal/result.json)

The merged SDR manual control requested 2160p60, but its first decoded frame was 1920x1080 H.264 from an HLS stream. The relay averaged 3.39 Mbps during the cap, peaked at 4.19 Mbps, and the trace recorded three rebuffer events totaling 8.1s. The ABR label stayed `off` throughout. Startup fallback prevented verification that an already-playing manual 4K stream holds its tier under the cap. [Manual SDR trace](target/windows-fp43-fp44-merged-e624e50/merged-abr-manual/trace.log), [relay](target/windows-fp43-fp44-merged-e624e50/merged-abr-manual/result.json)

The matched HDR cap repeat waited for moving 3840x2160 video before applying the configured limit. Each build decoded an initial AV1 4K frame, then experienced startup buffering and selected a lower tier before it produced a qualifying Playing sample. The baseline selected 720p at 14.02s and the merged EXE selected 1080p at 14.78s. Both control runs ended after the 50s trigger deadline without applying the cap. The timed SDR pair and this repeat leave the controlled cap response from established 4K **UNTESTED**. [Baseline HDR metrics](target/windows-fp43-fp44-merged-e624e50/baseline-abr-cap-triggered/evaluation.json), [merged HDR metrics](target/windows-fp43-fp44-merged-e624e50/merged-abr-cap-triggered/evaluation.json), [merged relay](target/windows-fp43-fp44-merged-e624e50/merged-abr-cap-triggered/result.json)

The alternate HDR refusal baseline began the cap at 11.60s, decided to move from 2160p to 720p at 13.81s, then refused media between 18.61s and 31.63s with zero delivered bytes. It registered up to two recovery attempts and 2.8s of rebuffering, but stayed in Recovering through 78.27s while cache remained empty after restoration. The merged EXE chose 720p during startup at 16.74s and later encountered a live HTTP 403 at 32.33s. Its controlled refusal never started. The alternate manual 2160p60 test reached only 1080p HLS with ABR off and never opened its cap window. [Baseline HDR refusal](target/windows-fp43-fp44-merged-e624e50/baseline-abr-refusal-triggered/evaluation.json), [merged HDR refusal](target/windows-fp43-fp44-merged-e624e50/merged-abr-refusal-triggered/evaluation.json), [manual HDR control](target/windows-fp43-fp44-merged-e624e50/merged-abr-manual-triggered/evaluation.json)

### Shared 60-second 4K60 check

Windows 11 build `26300.10253`, 1920x1200 at 60 Hz, 16 logical CPUs, VSync enabled, and Windows Balanced. The first HDR attempt ran on AC and opened 1080p H.264 HLS, which did not qualify. The native HTTPS retry used SDR `aqz-KE-bpKQ` at 35s and was on battery with power overlay `961cc777-2547-4f9d-8174-7d86181b8a7a` at the start and end. The retry ran without concurrent compilation, another test player, or screen recording. The 60.26s window advanced from media 49.90s to 110.15s at 3840x2160 AV1 with `d3d11va-copy`, NV12 and WASAPI Opus. The two startup rebuffer events totaling 0.9s occurred before the measurement window. [Initial attempt](target/windows-fp43-fp44-merged-e624e50/av1-4k-on/playback.log), [qualifying trace](target/windows-fp43-fp44-merged-e624e50/av1-4k-on-native-retry/playback.log), [sampled environment and counters](target/windows-fp43-fp44-merged-e624e50/av1-4k-on-native-retry/samples.json)

| Window | Render / UI FPS | Render range FPS | Render / decoder drops | CPU | Working set mean / peak | GPU 3D / Video Codec 0 | Rebuffer | Min. buffer |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 60.26s | 59.84 / 59.88 | 57.1–60.4 | 9 / 0 | 3.61% | 463.7 / 488.5 MiB | 29.6% / 65.3% | 0 events / 0.0s | 4.30s |

The native run passes the steady 4K60 check. Its render and UI averages were close to the prior native SDR window's 59.9 FPS. The earlier window ran on AC and recorded four renderer drops. The changed power state and variable delivery prevent attributing the change in drops to this build. [Aggregated measurements](target/windows-fp43-fp44-merged-e624e50/summary.json)

**VERDICT: FAIL** for the required quality-switch latency in both directions. The steady 4K60 check passed. Controlled ABR acceptance remains untested.
