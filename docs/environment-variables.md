# CLI Commands & Environment Variables Reference

---

## 1. CLI Subcommands (`larp.exe`)

Use the global `--lang <TAG>` option to choose the display language for a command, for example `larp.exe --lang fr config`. An explicit tag takes precedence over `LARP_LANGUAGE`. Use `auto` for the system language.

| Command | Description |
|---|---|
| `larp.exe run "<game_exe>" --execute [--console series-x\|series-s] [--stream-budget <MB>] [--card-budget <MB>]` | Runs the title (normally invoked via `series-s.cmd` / `series-x.cmd`). `--stream-budget` caps memory for streamed textures and geometry. `--card-budget` caps the GPU memory budget used by the layer at the lower of the requested and system budgets. Each accepts 1 to 1,048,576 MiB and overrides its saved setting. |
| `larp.exe nvprofile-status` | Read-only NVIDIA shader heap probe. Exit 0 means at least 1 GiB, 4 means missing or smaller, 3 means unavailable and 1 means the query failed. |
| `larp.exe nvprofile` (alias `nv-profile`) | **Can write the driver profile.** Requests at least 1 GiB for this application. May require administrator rights. |
| `larp.exe zip-logs` | Bundles the `*.log` and `*.txt` files from `logs/` and `bin/logs/` (kept under those paths in the archive, so two `play.log` files stay apart), `options.ini`, `BUILD.txt`, `controls.ini`, `crashes.log`, `settings.ini`, and the text files beside the compiled pipelines (`static-samplers.txt`, `quad-pipelines.txt`, `drawn-pipelines.txt`, from `LARP_PIPELINE_CACHE_DIR` or `pipelines\` under the cache) into `larp-logs-<timestamp>.zip`. The zip goes to `Larp\logs\` when that folder exists, otherwise to the package root (`Larp\`). Common profile paths in text are masked. Review the archive before sharing. |
| `larp.exe config` | Displays active `LARP_GAME_DIR`, `LARP_CACHE_DIR`, and `LARP_DATA_DIR` paths. |

`larp.exe config` also checks that the cache and data folders are outside the source tree. See [FAQ #12](faq.md#12-where-are-the-cache-and-data-folders-and-can-i-move-them) for moving them.

---

## 2. Environment Variables (`LARP_*`)

The bundled `series-s.cmd` / `series-x.cmd` launchers clear inherited `LARP_*` variables in `Larp\bin\launch.ps1`. To override a variable through those launchers, add it **after the cleanup block** in that script. When invoking `larp.exe run` directly, shell variables are inherited.

### Input, Mouse & DualSense
| Variable | Values | Default | Description |
|---|---|---|---|
| `LARP_CONTROLS` | `auto`, `mnk`, `pad` | `auto` | `mnk` forces PC Mouse & Keyboard mode; `pad` disables Raw Input mouse capture; `auto` uses KB+M until a gamepad is used. |
| `LARP_SDL_PATH` | Folder containing `SDL3.dll` | Folder containing `larp.exe` | Sets where the optional SDL controller backend looks for its DLL. See the [controller guide](controls-and-input.md) for SDL and native DualSense support. |
| `LARP_CONTROLS_INI` | `<path>` | unset (searched) | Explicit `controls.ini` to load. Unset, it is searched at the Larp root and in `data\7952987A\`, beside `larp.exe`, then in the working directory. |
| `LARP_PROMPTS` | `auto`, `playstation`, `keys`, `xbox` | `auto` | In-game button icon style, chosen once at start. `auto` = key caps with `LARP_CONTROLS=mnk` or when no controller is connected, PlayStation symbols if a DualSense/DS4 is connected, otherwise Xbox; `keys` = PC keyboard key caps. |
| `LARP_DS_TRIGGERS` | `0`/`off`, `1`/`on`, `2`, `3` | auto (active while a PS pad is connected, including late-connected pads) | `1` forces the title's native PS5 adaptive triggers (`ps5_trigger`), dynamic light bar, R2 vehicle throttle notch, and PS5 rumble curve (build 1.0.2.1); `0` disables all hooks; `2` fixed strong test; `3` PS5 preset demo. Triggers are automatically released (`0x05`) and motors stopped on exit. |
| `LARP_DS_TRIGGER_STRENGTH` | `strong`, `medium`, `weak`, `off` | `strong` | Live adaptive-trigger force intensity scaling, matching the console trigger effect intensity setting. Also adjustable live in `F10 → Controls`. |
| `LARP_DS_TRIGGER_RUMBLE` | `wall` | dynamic vibration (`0x26`) | Scalar trigger rumble fallback style: default uses dynamic 28–80 Hz vibration (`0x26`); set `wall` for rigid feedback (`0x21`). |
| `LARP_DS_LIGHTBAR` | `#RRGGBB`, `off`, `blue`, `red`, `amber`, `magenta`, `white` | dynamic (title-controlled) | Overrides the DualSense LED lightbar with a fixed color (or `off` to disable the LED); leave unset to follow the title's live PS5 light bar (police lights, character colors). Also adjustable live in `F10 → Controls`. |
| `LARP_DS_TOUCHPAD` | `0`/`off`, `map`, `1`/`on`/`auto`, `split` | `auto` (map pan/pinch + gameplay D-pad swipes) | PlayStation capacitive touchpad features over native HID (DualSense USB `0x01`/BT `0x31` and DualShock 4 USB `0x01`/BT `0x11`). `auto`/`on`: world-map 1-finger pan and 2-finger pinch-zoom (build 1.0.2.1) plus gameplay 4-direction D-pad swipes; `map`: map pan/pinch only; `split`: also maps right-half touchpad clicks to `Menu` while left-half clicks stay `View`; `0`/`off`: disables capacitive gestures (physical click stays `View`). |
| `LARP_DS_HAPTICS` | `0`/`off`, `1`/`on` | auto (starts when a PS pad is connected, including late-connected pads) | Routes the title's `PadHaptics` mixer submix to channels 3–4 (the actuators) of the 4-channel USB DualSense audio endpoint via WASAPI (build 1.0.2.1). Channels 1–2 are zeroed, so the DualSense built-in speaker stays silent. Also toggleable in `F10 → Controls`. |
| `LARP_HAPTICS_GAIN_DB` | float dB | `8.0` | Gain in dB applied to the `PadHaptics` USB actuator stream. Also adjustable live (`0` to `+14 dB`) in `F10 → Controls`. |
| `LARP_HAPTICS_LOG` | `0`, `1` | `0` | Logs `PadHaptics` mixer frame rates, drops, and peak levels every 5 seconds. |
| `LARP_PAD_EFFECTS_LOG` | `0`, `1` | `0` | Logs PS5 R2 vehicle throttle notch state transitions. |

### Display, HDR, Upscaling & Frame Generation
| Variable | Values | Default | Description |
|---|---|---|---|
| `LARP_RESOLUTION` | `<WxH>`, `4k`/`2160p`, `1440p`, `1080p`, `936p`, `720p` | title default | Selects the output size at startup (`3840x2160`, `2560x1440`, `1920x1080`, `1664x936`, `1280x720`; lowers Series X VRAM usage below 4K while auto-patching the UI pool). On retail build 1.0.2.1, `3440x1440` and `5120x1440` enable native ultrawide output. `LARP_NATIVE_OUTPUT` and `LARP_NATIVE_SIZE` take precedence, in that order. |
| `LARP_DISPLAY_MODE` | `windowed`, `borderless` (`fullscreen`/`exclusive`/`borderless-fullscreen` also accepted, all as borderless) | `windowed` | Enters borderless — a frameless window covering its monitor — at startup. `fullscreen` is not a separate exclusive mode: it posts the same borderless switch as `borderless`. |
| `LARP_FRAME_RATE` | `30`, `40`, `60`, or `<1..1000>` | unset (title's own) | Frame-rate cap the title aims for (the frame interval it asks for and the least step of its game clock). Wins over `settings.ini`. |
| `LARP_NO_TEARING` | `1`, `on`, `true` | unset (off) | Disables `DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING` and `DXGI_PRESENT_ALLOW_TEARING` even when the OS/driver supports them. Use when focused borderless/direct-flip presentation shows a tear band; leave unset when relying on VRR. Does not change the frame-rate cap. |
| `LARP_HUD_PLACEMENT` | `centered`, `screen edges` | `centered` | Experimental radar placement on the separate stock 4K UI plane. |
| `LARP_HUD_SCALE` | `50%`, `75%`, `100%`, `125%`, `150%` | `100%` | Experimental radar scale anchored at the lower left. |
| `LARP_EXPERIMENTAL_VIRTUAL_HUD` | `1` | off | Retail b99f876b, explicit resolution. On wide screens try Centered at 100% for the separate 4K UI or Screen edges for a supported uniform canvas. Radar changes are live on the stock plane. Restart to resize a hosted canvas. Dedicated map plane takes priority. |
| `LARP_INDEPENDENT_OUTPUT` | `1` | off | Experimental. Keep explicit output dimensions across scene and UI changes. Auto uses the largest plane dimensions, capped at 1920×1080 for Series S. XeSS frame generation keeps scene sizing. |
| `LARP_STRETCH` | `0`, `1` | unset | Set `0` to fit the scene and HUD inside an ordinary window with black bars when needed. Unset keeps the existing windowed copy. Generated, warped and copy-only paths keep their own sizing. Set `1` to fill the window or borderless monitor. Wine and `LARP_BORDERLESS_STRETCH` can also fill the monitor. Restart required. |
| `LARP_PANEL_CORNER` | `top-left`, `top-right`, `bottom-left`, `bottom-right` | unset | Legacy fallback for `LARP_PANEL_POSITION`. `left` and `right` select the top corners. |
| `LARP_PANEL_OPACITY` | integer percent | unset | Legacy fallback for `LARP_OVERLAY_OPACITY`. Clamped to 40–100% for the current overlay. |
| `LARP_PANEL_POSITION` | `top-left`, `top-right`, `bottom-left`, `bottom-right` | `top-left` | Performance overlay corner. |
| `LARP_MENU_SCALE` | 75–115% | 100% | Scale the centered F10 menu. |
| `LARP_OVERLAY_OPACITY` | 40–100% | 80% | Background opacity for the menu, performance panel and notices. |
| `LARP_PANEL_COLOR` | `theme`, `black`, `plum`, `graphite`, `navy`, `petrol`, `forest`, `wine`, `violet`, `brown`, `midnight` | `theme` | Tint the performance background. The menu and accent colours stay the same. |
| `LARP_PANEL_SMALL_DETAIL` | `on`, `off` | `on` | Show frame time and 1% low alongside FPS in simple mode. |
| `LARP_STICK_DRAG_RANGE` | 0 or 50–5000 counts | 0 | Mouse travel to full tilt. At zero, the optional LeftStickDrag and RightStickDrag bindings use 400 counts. Regular puzzle and manual right-stick modes use weapon wheel sensitivity. `StickDragRange` in bindings.ini takes priority. |
| `LARP_WHEEL_SCROLL_INVERT` | `0`, `1` | off | Reverse gameplay wheel bindings and weapon cycling. Menu scrolling and map zoom are independent. `WheelInvert` in bindings.ini takes priority. |
| `LARP_MAP_MOUSE` | `1`, `wheel`, `0` | `1` | With menu mouse enabled, allow full mouse control of the map, wheel zoom only, or no map mouse input. Wheel mode confines the cursor to the game until unlocked. Touchpad controls are independent. |
| `LARP_MAP_DRAG_SENS` | 0.05–50 | 2.5 | Map pan sensitivity. At 2.5 the map follows a mouse drag at the current scale. |
| `LARP_MAP_DRAG_INVERT` | `0`, `1` | off | Reverse mouse dragging on the map. |
| `LARP_MAP_WHEEL_INVERT` | `0`, `1` | off | Reverse mouse wheel zoom on the map, including trigger fallback. |
| `LARP_ADS_SENS` | 0.1–2 | 1 | Look multiplier while aiming a confirmed weapon on foot. Unknown or unarmed states use normal sensitivity. AdsSensitivity in bindings.ini takes priority. |
| `LARP_MOUSE_CAMERA` | direct, stick | NativeAim setting | Choose the native camera or emulated stick for this run. Requires keyboard and mouse input. |
| `LARP_MOUSE_CAMERA_SENS` | 0.00005–0.05 | AimSensitivity setting | Override native camera radians per count before look multipliers. Final sensitivity stays within the same range. |
| `LARP_MOUSE_SENS` | >0.05 to 32 | 1 | Scale native or stick camera motion independently of the radial wheel. |
| `LARP_MOUSE_INVERT_Y` | 0, 1 | off | Vertical camera inversion when InvertY is absent from bindings.ini. |
| `LARP_KEYBOARD_DRIVING` | 0, 1 | on | Fallback when KeyboardDriving is absent from bindings.ini. |
| `LARP_VEHICLE_AUTO_CENTER` | auto, off, on | auto | Fallback when VehicleAutoCenter is absent from bindings.ini. |
| `LARP_WALK_KEY` | key name | unbound | Fallback when Walk is absent from bindings.ini. One key. Uses the existing walk and manual stick modifier conflict rules. |
| `LARP_WALK_SCALE` | 0.1–0.95 | 0.3 | Walking deflection when WalkScale is absent from bindings.ini. The file still accepts percentages and full deflection. |
| `LARP_MOUSE_SMOOTH` | `off`, `auto`, 0.35–1 | off | Native camera smoothing. Auto reduces filtering during fast motion. `1` selects auto, `1.0` selects raw. Frame Warp bypasses the filter. |
| `LARP_MOUSE_DIAG` | `0`, `1` | off | Local camera timing and physical packet counts, summarized at most once per two seconds of sampling. |
| `LARP_DXC_JOBS` | 1–4 | Cargo limit, up to 4 | Build only. Reduce the number of simultaneous DXC processes used for replacement shaders. Never raises the Cargo limit. |
| `LARP_REFLEX_CPU_SLEEP` | `auto`, `always`, `never` | `auto` | NVAPI pre-tick sleep. Auto can skip sleep when CPU-bound. Pacing required by a driver limit or frame generation takes priority. |
| `LARP_REFLEX_SLEEP` | `0`, `1` | unset | Legacy fallback when `LARP_REFLEX_CPU_SLEEP` is absent. Selects never or always under the same pacing constraints. |
| `LARP_RESIDENCY_PRIORITY` | `0`, `1` | on | Fallback when `LARP_RESIDENCY_ALIAS_POOL` is absent. Disable target residency priority requests without changing paging or the separate idle texture option. |
| `LARP_BYTE_VIEWS` | `0`, `1` | on | Set to 0 to use element-based buffer views where safe. Large views still use byte offsets on devices that support them. |
| `LARP_AGILITY` | `auto`, `0`, `off`, `system` | `auto` | Request the system D3D12 runtime with 0, off or system. Auto prefers the bundled SDK 620. A system runtime may lack required features. No DLL is replaced. |
| `LARP_ALLOW_NO_RT` | `1`, `on`, `true`, `yes` | off | Allow an unsupported gameplay attempt when the selected adapter reports no DXR. Lighting may be missing and the title may stall or crash. Tier 1.0 or an unknown tier warns without blocking startup. Host ray tracing still needs DXR 1.1, including for the empty acceleration structure in `LARP_RT=off` mode. |
| `LARP_COPY_MEMO` | `1`, `on`, `true`, `yes` | off | Try a 64-entry weak cache during draw binding for repeated views of the fed heap after the regular range cache misses. The list, frame, buffer table and staged view generations must still match. |
| `LARP_DITTOSR_PATH` | absolute drive folder | `dittosr` beside the executable | Location of your own `amd_fidelityfx_dx12.dll` and its `dittosr.ini`. Select `LARP_UPSCALER=dittosr` or enable `LARP_FRAME_GENERATOR=ditto` explicitly at startup. A directory alone never opts in. AMD FSR keeps its separate runtime. |
| `LARP_FAST_HEAP_TABLES` | `1`, `on`, `true`, `yes` | off | Reuse a bound view heap’s stride and shift table addresses on the same recording list. Changing heaps or registering or releasing a shader-visible heap forces a fresh lookup. Restart to change. |
| `LARP_FG_BACKEND` | `auto`, `streamline` (`sl`, `dlss_streamline`), `ngx` (`native`, `dlss_ngx`), `off`, `xess`, `fsr`, `mvfg` | `auto` | Startup only. DLSS uses the signed Streamline path by default. Experimental direct NGX uses the local NVIDIA-signed DLSS-G model and NGX capability checks, with one generated frame per real frame at most. `off` excludes the proxy and does not request NGX. A named alternate generator only fills in an unset `LARP_FRAME_GENERATOR`. Set `LARP_FRAME_GENERATION` separately. |
| `LARP_FG_PACE_MADE` | `1`, `on` | off | Use the evaluation fence to adjust when the local 2x presenter shows the real picture. Bounded by one half-interval minus a margin. Does not change Streamline or XeSS presentation. |
| `LARP_KEEP_DRAWN_PIPELINES` | `1`, `on` | off | Request extra graphics pipeline retention for exact previous draw keys, including recorded variants. Uses the physical and commit headroom guard. Does not disable normal preload tiers or request a full replay. |
| `LARP_KEEP_WORLD_LOAD` | `1`, `on` | off | With a render-phase hook, request retention of up to 256 graphics pipelines created after the startup hold until the first render phases finish or ten minutes elapse. Shares the memory guard with extra graphics retention. |
| `LARP_MFG_UNLOCKER_DLL` | legacy | ignored | The old standalone switch does not enable or load a plugin. The Streamline loader warns when it encounters this alias. |
| `LARP_NVIDIA_SHADOW_REPLACE` | `auto`, `0` / `off` / `skip`, `od`, `o3` / `on` / `1` | `auto` | Select the shadow compute replacement for `191ecaed66eea3b1`. Skip disables only this program. `od` requests the guarded path. Enabling the normal path still respects the Blackwell guard. Structured replacements need no sidecar. A required missing or rejected sidecar disables the replacement. |
| `LARP_OPT_COPY_BATCH` | `0`, `off` to disable | on | Share copy-queue lists across upload drains and merge compatible adjacent regions. Off publishes each drain separately and preserves region boundaries after overlap resolution. Prelude routing remains separate. |
| `LARP_OPT_LIST_REUSE` | `0`, `off`, `1`, `on` | local | Default skips redundant clean-spare resets and empty transition lists. Off requests full reset and checks for transitions. On also returns cleared draw states together. Command lists still wait for retirement and the last borrower. |
| `LARP_PIPELINE_BLOBS` | `0`, `off` to disable | on | Read and write compiled pipeline blobs. Windows uses a device-instance, driver and capture specific subdirectory under the existing cache root. Without a reliable Windows identity, disk blob reuse is disabled. Turning this off leaves pipeline creation history available. |
| `LARP_PIPELINE_BLOBS_MEMORY_MB` | MiB | `0` | Optional in-process budget for compiled pipeline blobs when a native Windows adapter or driver cannot be identified. The oldest entries leave first. Zero disables retention. This does not change the writer queue budget. |
| `LARP_QUAD_PREWARM` | `1`, `on` | off | Also queue quad-mask variants of depth-tested, single-sample triangles using D32_FLOAT_S8X24_UINT during startup. Respects the lazy pipeline list and memory guard. |
| `LARP_STACKS_AT_KILL` | `1` | off | Dump other thread stacks once to local stderr on a reported write to zero at a verified watchdog kill site in build 1.0.2.1. Both sites must match. Can delay crash handling. |
| `LARP_STREAMLINE_LOG` | absolute directory | unset | Request verbose Streamline logs in an existing local drive directory. Empty or `0` keeps the normal callback and default level. Does not activate frame generation. |
| `LARP_TITLE_MEMORY` | `process`, `title` | `process` | Choose the usage returned by XMemGetWorkingSetStatistics. Title mode estimates committed private XMem reservations, default blocks and physical pages at most every 250 ms. Excludes direct host allocations. An incomplete query falls back to process commit. |
| `LARP_WARM_MANIFEST` | `off`, `on`, `verify` | `on` | Skip unrequested graphics warm-up work when a matching manifest entry names a blob present on disk. Verify compares the computed blob name with the recorded name. Requires a usable disk blob cache and warm index. |
| `LARP_SHADER_TOAST` | `0`, `1` | on | Show shader compilation warnings and eligible gameplay banners. Disabling keeps startup progress, input holds, memory alerts and performance counters. Restart required. |
| `LARP_ACHIEVEMENTS` | `1` | off | Track numeric achievement progress for supported titles in `offline-achievements-v1.tsv` beside the title settings. No sign-in or network calls. The first minute of initial progress import is quiet. Notices use the performance alert area. Restart required. |
| `LARP_DLSS_RR_SCALE` | `0.33` to `1`, mode name | follow upscaler | Render scale requested for DLSS when Ray Reconstruction is enabled and available. Subject to existing output and memory limits. Otherwise use the normal upscaler scale. |
| `LARP_TEXTURE_BIAS` | `title`, `auto`, `nvidia`, `nvidia-soft`, `nyquist` or `0` to `2` | title | Opt-in render-scale curve for new console samplers with negative secondary bias. Select Sharp. Manual bias and `LARP_MIP_BIAS` take priority. Restart required. |
| `LARP_FG_CAMERA` | `real`, `projection`, `synced` | `real` | Startup. Use the title camera, a fixed camera with the dispatch projection, or the GPU resolve camera (`gpu`). Synced requires a matching submitted depth write, jitter and projection. Missing matches skip generation. Frame Warp keeps the title camera. |
| `LARP_RT_GI_ULTRA` | `1` | off | Experimental startup request for Ultra GI. Requires the verified retail build, setup, destruction, frame-update and settings hooks, repaired ranges, stock probes and grid. Lower manual GI levels win. Without the opt-in and guards, Ultra is capped at High. Raw and legacy full reflections retain priority. |
| `LARP_DARK_TITLE` | `auto`, `1`, `0` | `auto` | Applies Windows 10/11 dark title bar (`auto` follows system theme). |
| `LARP_SKIP_INTRO` | `0`, `1` | `0` | Skips the intro movie at start (the 3840x2160, 450-frame first movie), straight to the menu. No later movie is skipped. |
| `LARP_SKIP_BINK` | `0`, `1`, `all` | `0` | Skips Bink movies: `1` those that play once (logos, intros), `all` the looping ones too (menu backgrounds, which then stay dark). Movies looked up by `GetProcAddress` are not wrapped. |
| `LARP_EXPOSURE` | `-2.0` .. `+2.0` | `0.0` | Live brightness offset in EV (also adjustable live in the `F10` menu). The `F10` menu's choices step by `0.25` between `-1.0` and `+1.0` and by `0.5` beyond; the variable takes any value in range, e.g. `0.1`. |
| `LARP_HDR` | `0`, `1` | `0` | Enables native HDR10 (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`) when Windows HDR is on. |
| `LARP_HDR_MAX_NITS` | `200..10000` | EDID | Overrides display peak luminance reported to the title in HDR10 mode. |
| `LARP_HDR_PAPER_WHITE` | `80..500` | `150` | SDR HUD / UI brightness in nits when `LARP_HDR=1`. |
| `LARP_MFG_UNLOCKER` | DLL path | unset | Existing external plugin path managed by the launcher. Boolean values are not filenames. No built-in native patch, legacy folder scan or guarantee of hardware support. Excluded for direct NGX, disabled proxies and conflicting INT8 frame generation. |
| `LARP_DLSS_LOG` | `0`, `1` | `0` | For `1`, include NVIDIA NGX library log messages in `play.log` at info level (also works in ordinary release builds). |
| `LARP_UPSCALER` | `off`, `dlss`, `fsr`, `xess`, `dekubi-temporal`, `dittosr` (or `0` to `5` respectively) | Auto selects DLSS, then FSR, then the title | Overrides `settings.ini`. Use `off` to leave the title unhooked. DittoSR needs a separate runtime and a restart. |
| `LARP_UPSCALER_SCALE` | `native`, `ultra quality`, `quality`, `balanced`, `performance`, `ultra performance`, or `0.33` .. `1.0` | `performance` (`0.5`) | Render size while DLSS, FSR or DittoSR upscales, each side as a part of the output's: `native` 1, `ultra quality` 0.77, `quality` 0.667, `balanced` 0.58, `performance` 0.5, `ultra performance` 0.333 (any case). Wins over `upscaler_mode` in `settings.ini` (the `F10` row is then fixed). A value it cannot read is warned about in the log and not used. |
| `LARP_SHARPENING` | `off`, or `<0..1>` | `off` (`0`) | Sharpening of the upscaled picture: FSR's own under FSR, NVIDIA Image Scaling's under DLSS, none with the title's own upscaler. |
| `LARP_FRAME_GENERATION` | `off`, `2x`..`6x` (or `0`..`6`) | `off` | Pictures generated between the title's frames: the numbers map `0` off, `1`/`2` → 2x, `3` → 3x, `4` → 4x, `5` → 5x, `6` → 6x. Needs DLSS, FSR or DittoSR upscaling (and see `LARP_FRAME_GENERATOR` for what generates them). |
| `LARP_REFLEX` | `off`, `on`, `boost` | `on` | NVIDIA Reflex low-latency mode: the driver starts each frame's game tick as late as the card can take the frame; `boost` also holds the card at its highest clock. (Distinct from `LARP_REFLEX_SLEEP` below.) |
| `LARP_TEXTURE_DETAIL` | `full`, `1 level down`, `2 levels down` (or `0`, `1`, `2`) | `full` (`0`) | Streamed textures one or two levels coarser than the title asks for, at every distance — for a card whose memory fills. |
| `LARP_FRAME_GENERATOR` | `dlss` (1), `fsr` (2), `xess` (3), `mvfg` (4), `anr` (5), `ditto` (7) | Auto | Select the frame generator separately from the upscaler. DittoSR requires its own runtime, a compatible camera hook and an enabled upscaler. Choose `ditto` with `LARP_FRAME_GENERATION=2x` at startup. A refused request leaves real frames in use. |
| `LARP_FG_HUDLESS` | `0`, `off`, `false`, `no` to disable | on | Frame generation excludes the title's interface (DLSS-G `HUDLess` / FSR `HUDLessColor`) by capturing the frame before the UI composite. Set to `0` only if that capture misbehaves; frame generation then works as before it existed. |
| `LARP_STREAMLINE_DIR` | `<path>` | first holding `sl.interposer.dll` of `<exe>\streamline`, `<exe>\dlss`, `LARP_DLSS_PATH` | Streamline's folder (`LARP_FG_BACKEND=streamline`, or the automatic pick for `LARP_MFG_UNLOCKER`). |
| `LARP_SL_BUFFERS` | `2..8` | `4` | Back buffers of the swap chain while Streamline owns it (Streamline backend only). |
| `LARP_SLFG_NO_CAMERA` | `0`, `1` | `0` | Streamline backend only. `1` gives DLSS-G identity clip-to-clip transforms and a camera at the origin instead of the title's camera, as v1.2.5 to v1.3.0-rc.1 did (#590). For comparing only: with it, a driven car's bumper and wheels can flicker in generated frames (#3838). The log's `Streamline: the first frame with depth and motion vectors tagged` line says `camera=true` when the title's camera is used. |
| `LARP_DLSS_PATH` | `<folder>` | unset (`dlss\` beside `larp.exe` if present; the launchers set `bin\dlss`) | The model folder: where NGX looks for DLSS's models (`nvngx_dlss.dll`, and `nvngx_dlssg.dll` for DLSS frame generation) after `larp.exe`'s own folder. Also one of the folders Streamline is looked for in (`LARP_STREAMLINE_DIR`). When Streamline is used, this folder is also passed to Streamline as a plugin/NGX search path, so `nvngx_dlss.dll` can stay here rather than being copied into the Streamline folder (#1080, #1250). |
| `LARP_DLSS_PRESET` | `A`..`O` (or `0`..`15`; `0` is NGX's default) | `M` | The DLSS model preset asked of NGX (its render-preset hint), e.g. `K`, `L` or `M` for the transformer models (with a recent `nvngx_dlss.dll`). NVIDIA's SDK header marks `A`..`I`, `N` and `O` as removed, deprecated or reverting to the DLL's default, so `J`..`M` are the useful ones. Applies to every quality mode (DLAA to Ultra Performance). Read once at startup, so a change needs a restart. Unset or blank asks `M`; any other value (an unknown letter, a negative number, a number above `15`) also asks `M`, with one warning in the log naming the value. |
| `LARP_FSR_PATH` | `<folder>` | unset (`fsr\` beside `larp.exe`) | Folder holding FSR's `amd_fidelityfx_loader_dx12.dll` for AMD FSR upscaling/frame generation. Unset with no `fsr\` folder beside `larp.exe`, FSR is unavailable. |
| `LARP_FIRST_PERSON` | `0`, `1` | `0` | The title's own first-person view (also the `F10` `first_person` row and `F7` in game). Game build 1.0.2.1 only. |
| `LARP_PERF_OVERLAY` | `mini` or `small` (small panel); `1`, `medium` or any other value (medium panel); `0`, `off` or blank (no panel) | off | Shows the performance panel (frame rate/time and the layer's counters) from the start; `F9` toggles it in game. Case and surrounding spaces are ignored. Set, it fixes the `F10` menu's start panel row. |

### Audio
| Variable | Values | Default | Description |
|---|---|---|---|
| `LARP_DSP_REVERB` | `0`, `1` | `1` | Set `0` to bypass the CPU convolution reverb. Convolution streams pass their dry input through with the DSP command's gain ramp; useful for comparing audio stutter, but changes the sound. |

### Mods, AMD Workarounds, Performance & Diagnostics
| Variable | Values | Default | Description |
|---|---|---|---|
| `LARP_GAME_DIR` | `<folder>` | unset | The user's dump of the title. An empty value is as unset. |
| `LARP_CACHE_DIR` | `<folder>` | unset (`%LOCALAPPDATA%\larp\cache`) | Root for all derived data (translated shaders, pipeline cache, images). An empty value is as unset; the launchers set it next to `larp.exe`. |
| `LARP_DATA_DIR` | `<folder>` | unset (`%LOCALAPPDATA%\larp\data`) | Root for persistent local storage — what titles write and must keep (saves, settings), kept separate from the cache, which may be deleted at any time. An empty value is as unset; the launchers set it next to `larp.exe`. |
| `LARP_NO_MODS` | `0`, `1` | `0` | Skips loading `.dll`/`.asi` files from `mods\` when `1`. |
| `LARP_HOST_NAME` | `<file name>` (e.g. `host.exe`) | unset | From the start of `run --execute` until the mods are loaded (a `winmm.dll` proxy beside `larp.exe`, MFG Unlocker, `mods\`; a library loaded early, such as NVIDIA's, can pull the proxy in on its own), the process' main module goes by this file name, in the same folder, for mods that only start in a host program they know (`GetModuleFileNameW(NULL)` in their `DllMain`). Put back right after, so larp's own path is unchanged. `winmm.dll` is delay-loaded, so a proxy beside `larp.exe` is loaded by full path at that point instead of at process start; the log and the run summary name the `winmm.dll` in use. |
| `LARP_AMD_GLASS_PREPASS` | `0`, `1` | `0` | Keeps breakable-glass shader `cad3ecfdcdcf2a7d` on AMD GPUs when `1` (skipped by default on AMD to prevent `amdxc64` crash). |
| `LARP_LEAVE_OUT` | `<hash1>,<hash2>` (optional `0x` prefix) | unset | Comma-separated 16-hex-char shader hashes whose pipelines should be skipped. Invalid non-empty entries are ignored and logged. |
| `LARP_PRELOAD_THREADS` | `low`, `medium`/`med`, `high`, `max`/`full`, `<1..32>` | by processors and memory | Worker thread count for background shader/pipeline compilation. Unset: 75% of the logical processors (2 to 24), and one per logical processor (2 to 24) while the game is held at its menu for the first compilation; both capped by installed memory (4 workers up to 16 GB, 6 up to 24 GB, 12 up to 32 GB, 16 up to 64 GB, 24 above). The named modes scale with the logical processors: `low` ¼ (min 1), `medium` ½ (min 2), `high` ¾ (clamped 2–24), `max` all (clamped 2–32); a number is clamped 1–32. A value here sets one count for both phases and is **not** memory-capped. `LARP_PRELOAD_CPU` is read as a fallback when this is unset. Each worker adds about 0.5 GB to `larp.exe` while compiling. |
| `LARP_PIPELINE_HOLD_PRIORITY` | `below`, `normal` | `below` | Priority of the compilation workers while the game is held at its menu. `normal` competes with everything else running on the PC for the whole first compilation, for a gain of about 3% in the one measured pair of runs; after the hold the workers are always below normal. |
| `LARP_PRELOAD` | `0`, `1` | `0` | Pipeline preload run: makes the pipelines earlier runs listed, saves the list and blobs, then exits before any input, so the next start's menu hold is short. `LARP_PRELOAD_FLUSH_S` (default `120`) is the longest wait for the blob writer before exiting; the run leaves as soon as every blob is written. |
| `LARP_WORKER_STACK_MB` | `0`, `<1..1024>` | `64` under Wine, Rust default elsewhere | Stack size of the pipeline worker threads. Under Wine, vkd3d-proton's DXIL to SPIR-V translation can recurse past the 2 MiB default. Reserved, not committed. `0` = Rust default (2 MiB). |
| `LARP_GUARD_HOT` | `<ms>`, `0` | `20` under Wine, `0` elsewhere | A guarded memory block the title writes again within this time of its guarding stays unguarded that long and is re-copied at each refresh instead. Fewer write faults and protection changes, which are far more costly under Wine. `0` = off. |
| `LARP_WINE_NO_SPARSE` | `0`, `1` | `1` under Wine, `0` elsewhere | No reserved (tiled) buffers: ray tracing structure memory, the positions pool and streamed geometry buffers are made whole. Works around an NVIDIA driver GPU VA mapping failure under Proton + vkd3d-proton (`intermapRegisterDmaMapping: Failed to insert new mapping node`) that took the whole PC down. `0` = keep reserved buffers. |
| `LARP_PIPELINE_CACHE_DIR` | `<folder>` | unset (`pipelines\` under `LARP_CACHE_DIR`) | Folder for the compiled pipeline cache only (`blobs-windows-v1-*`, `created-pipelines.bin`, `created-shaders.bin`, `quad-pipelines.txt`), e.g. on another drive; everything else stays under `LARP_CACHE_DIR`. Created if missing. Also `pipeline_cache_dir = <folder>` in `data\<title id>\settings.ini`; the variable wins over the file. A folder that cannot be created (or is inside the larp source tree) is reported with one warning and the default is used. Moving the folder does not move existing files: copy them, or the pipelines are compiled again. |
| `LARP_QUAD_VARIANT_WAIT` | `1` | off | A draw waits for its quad mask variant being made, as before. Off: drawn with its base pipeline until the workers have made it (a few frames, the first time), instead of the title's thread making it (up to seconds). |
| `LARP_KEEP_GRAPHICS_PIPELINES` | `0`, `1` | `0` (off) | Keeps warmed graphics pipelines in system RAM to reduce first-use hitches. Enable only with **64 GB or more of installed system RAM** and sufficient Windows commit headroom. The page file and memory committed by other processes affect that headroom. The log reports current commit and the limit at startup, warns below 64 GiB of startup headroom, and checks every 30 seconds for headroom below 8 GiB during play. Set `keep_graphics_pipelines = on` under `[layer]` in `data\<title id>\settings.ini` for a persistent setting. The environment variable takes precedence when set. Restart to apply. |
| `LARP_LANGUAGE` | `auto`, `en`, `de`, `fr`, `es`, `it`, `pl`, `pt-BR`, `ru`, `tr`, `zh-CN`, `zh-TW` | `auto` (OS UI) | UI/overlay/CLI language (also switchable live in the `F10` menu or via `--lang`). |
| `LARP_LOG` | `<filter>` (e.g. `larp_loader=trace,info`) | unset (`info` in release builds; `info,larp=debug` in diagnostics builds) | Tracing log filter for `play.log`; falls back to `RUST_LOG` when unset. In a release build the filter is capped at info level however it is set. |
| `LARP_WAIT_SPIN_US` | Integer microseconds, capped at 200 | `50` up to 16 logical CPUs, else `0` (off) | Polls briefly before blocking on title single-object waits with a nonzero timeout. Alertable waits bypass polling. A longer spin uses more CPU and can extend a finite wait. |
| `LARP_DSTORAGE_WORKERS` | `<1..64>` (clamped) | logical processors (`available_parallelism()`, 4 if undetermined), capped by installed memory (`4` up to 16 GiB, `6` up to 24 GiB, `12` up to 32 GiB, `16` up to 64 GiB, `24` above, `8` if unknown) | Worker thread count for DirectStorage decompression (unset default shares RAM safely alongside concurrent pipeline compilation and staging buffers; explicit values are not RAM-capped). |
| `LARP_DSTORAGE_BARRIER_PRIO` | `0` / `1` | `1` | Streaming reads of the real-time queues start in the order submitted, and a read the title already waits for goes first (at most three in a row). `0` takes turns between the queues as before. |
| `LARP_RECORD_POOL` | Records (at most 40000); `0` | `40000` | Room for the title's draw records (its own: 20,000), whose running out ended the game. Uses memory the title has already committed. `0` leaves the title's pool and its crash as they are. |
| `LARP_FRAME_PACING` | `0` / `1` | `0` | Evens out alternating short and long frames when the game runs below its cap; may cost a few percent of FPS. Steps aside for the player's own even pacing and for frame generation. |
| `LARP_PRESENT_GATE` | `0` / `1` | `1` | The frame-rate limiter finishes its wait right before the picture is shown, so the copy before it no longer shifts it. Never waits longer than the limiter would. Steps aside for frame generation, Frame Warp and Reflex (on by default on NVIDIA cards, so it does nothing there unless Reflex is off). |
| `LARP_DSTORAGE_PRIORITY` | `0` / `1` | `1` | Up to four DirectStorage workers rise to the title's priority for urgent reads. `0` keeps them all below it. |
| `LARP_DSTORAGE_SHIELD` | `0` / `1` | `1` | The first two DirectStorage workers run whole urgent reads above the title, for at most 60 ms outside file reads in any 100 ms. Off with `LARP_DSTORAGE_PRIORITY=0` too. |
| `LARP_FRAME_WAITABLE_TIMER` | `0` / `1` | `1` | Spins the last 0.6 ms of a frame wait so a frame begins on its tick. `0` sleeps all of it. |
| `LARP_BIND_SPARE_TRIM` | `0` / `1` | `1` | Frees list scratch chunks no list needed for 600 frames (120 with the card near its target). `0` keeps up to 128 MiB for the run. |
| `LARP_IDLE_INDIRECT_CAP_MB` | MB | `16` / `32` | The most memory idle host lists keep in indirect argument buffers over 64 KiB (rare; smaller ones are not counted): 16 on a card with a budget under 10 GB, else 32. `0`: no limit. |
| `LARP_DSTORAGE_STAGING_MB` | `<16..512>` (clamped) | At least `64` from 14 GB of RAM and `96` from 20 GB, else the title's requested size | DirectStorage staging buffer size in MiB for fast NVMe drives. |
| `LARP_TITLE_WATCHDOG` | `0` | unset (left alone) | `0` tells the title's 30 s watchdog to quit (1.0.2.1 only), so a long stall is not ended as a crash at `+0x23cf683`. A real hang then stays a hang. |
| `LARP_GPU_TIMING` | `0`, `1` (and the other words `LARP_D3D12_DEBUG` takes) | `0` | `1` turns late submission off, in every build: each submission is sent to the card, waited for and copied back before the next one is prepared, which is slower but keeps the title and the card in step (for telling whether a fault needs late submission). In a diagnostics build each list is also run and timed on its own, and slow ones are logged with their commands. `0` and the other off words leave late submission on. |
| `LARP_MEMORY_ORPHANS` | `0`, `1` | `0` | Experimental (#468): releases the host copies of buffers the game has freed that only the address table of memory-reading shaders still holds, once idle for 8 frames, instead of keeping them until all 1,023 numbers are in use. Not yet checked in play; the `memory:` lines in the log (once a minute) show what it lets go. |
| `LARP_HOST_RAM_FLOOR_MB` | `<MiB>`, `0` | `768` | Least free physical RAM (MiB) for making a new card-side shadow copy; below it copies stay on the host instead. `0` = off. Uploads that return host memory are never gated. |
| `LARP_NO_ADVISOR` | `0`, `1` | `0` | Silences the startup RAM speed warning. |
| `LARP_D3D12_DEBUG` | `0`, `1` (also `off`/`false`/`no`/empty and `on`/`true`/`yes`; case and surrounding whitespace ignored; any other value turns it on with a warning) | `0` | Enables the Windows D3D12 debug layer (requires Graphics Tools optional feature). The offline translator's own device (`larp translate`, `larp-shader`) still turns the layer on for any value, `0` included, until #1443. |
| `LARP_D3D12_DRED` | `0`, `1` (and the other words `LARP_D3D12_DEBUG` takes) | `0` | Device-removed data: on a device removal the log names the command each list stopped at and the faulting GPU address. Small CPU cost. |
| `LARP_NAME_OBJECTS` | `0`, `1` (and the other words `LARP_D3D12_DEBUG` takes) | `0` | Names the host's D3D12 objects, for a report taken outside larp such as NVIDIA Nsight's crash-dump monitor (under vkd3d-proton the names reach the driver only with `debug_utils` in `VKD3D_CONFIG`). `LARP_D3D12_DRED` names them too. |
| `LARP_RT_WHOLE` | `0`, `1` (and the other words `LARP_D3D12_DEBUG` takes) | `0` | Makes ray tracing's structure memory and the positions' pool whole buffers even where the device has tiled resources, for a frame capture whose replay maps the buffers itself. Under Wine `LARP_WINE_NO_SPARSE` already does this. |
| `LARP_CAPTURE_WORLD` | `0`, `1` (and the other words `LARP_D3D12_DEBUG` takes) | `0` | With `LARP_CAPTURE=<folder>` (presented frames saved as PNG files): also saves every 16th frame until the first frame of 500 draws or more, then the 2nd, 6th, 30th and 80th frame after it and every 8th (`LARP_CAPTURE_WORLD_EVERY=<n>`: every nth). |
| `LARP_DUMP_TARGETS` | `0`, `1` (and the other words `LARP_D3D12_DEBUG` takes) | `0` | Diagnostics builds, with `LARP_CAPTURE=<folder>`: dumps the render targets of every frame `LARP_CAPTURE_FRAMES` lists, not only of a frame asked for with the capture key or a file named `now` in the folder. |
| `LARP_PIX` | `0`, `1` (and the other words `LARP_D3D12_DEBUG` takes) | `0` | Loads Microsoft PIX's capture libraries (`WinPixGpuCapturer.dll` and `WinPixTimingCapturer.dll` of the newest version under `%ProgramFiles%\Microsoft PIX`) before the device is made, so PIX can attach to the running process. Compiled pipelines kept on disk are kept apart from those of runs without it. |
| `LARP_PIX_MARKERS` | `0`, `off`, `false`, `no`, `1`, `on`, `true`, `yes`, `log`, `all` (case and surrounding whitespace ignored; unknown values warn and fall back to default) | auto (forwards when PIX is attached via `LARP_PIX` or PIX launch, off otherwise) | Controls decoding and forwarding of Xbox `SetMarker`/`BeginEvent`/`EndEvent`/`InsertGpuMarker` calls to the host D3D12 list/queue. When unset or empty, `LARP_PIX` (or launching under PIX with `WinPixGpuCapturer.dll` / `WinPixTimingCapturer.dll` attached) forwards markers by default. `1`/`on`/`true`/`yes` forces forwarding without PIX attached (useful for RenderDoc/Nsight or manual profiling), `log` logs marker names via `tracing` without forwarding, `all` both forwards and logs, and `0`/`off`/`false`/`no` disables decoding and forwarding even when PIX is attached. Single-atomic check in release builds when off. |
| `LARP_SHADER_OPT` | Decimal or `0x` hex bitmask | All passes | Selects cleanup passes on translated shaders. Use `0` to disable all passes when isolating a translation problem. |
| `LARP_SHADER_LOOP_LIMIT` | Positive 32-bit integer, decimal or `0x` hex | Per-stage limits | Diagnostics builds can override the translated loop iteration limit. Unset, invalid, `0` or `1048576` selects the stage defaults (128 for pixel, 256 for vertex or mesh, 4096 for compute). |
| `LARP_LOOP_REPORT` | `1` to enable, `0` to disable | Off | In a diagnostics build, logs the shader hash and loop offset when a translated loop hits its iteration limit. Any set value other than the literal `0` enables it. |
| `LARP_MESH_EDGE_FLAGS` | `1` to enable | Off | Reads each mesh primitive corner as a 9-bit vertex index plus an edge flag. By default all 10 bits form the index. |
| `LARP_DXIL` | Path to `dxil.dll` | Newest installed x64 Windows SDK validator, then DLL search path | Overrides the validator library used by `larp.exe translate <path> --validate`. |
| `LARP_CLASSIFIER_UINT` | `0`, `1` | on for AMD | Shadow tile classifiers read their packed flags as R32_UINT. On NVIDIA this loses tiled shadows (seen on an RTX 5060). |
| `LARP_CUBE_ARRAYS` | `0` | on | `0` samples the cube arrays a few programs read as 2D arrays, as before. |
| `LARP_ROUNDED_POINT_SAMPLES` | `0` | on | `0` leaves out the rounding of point samples in the shadow and atlas programs (square shadows on RTX 50). |
| `LARP_SUN_TILE_PACK` | `0` | on | `0` leaves out the sun tile packing fix. |
| `LARP_WATER_TAPS` | `1` | off | Fewer samples in the water resolve. |
| `LARP_PAIRED_SHADOWS` | `0` | on | `0` runs two cascade shadow programs and the local shadow classifier in their older forms instead of lane pairs. |
| `LARP_LOCAL_WAVE_BODY` | `0` | on | `0` runs the three programs that build the shadow masks in their older form. |
| `LARP_DS_SDL` | `1` | off | `1` lets SDL read DualShock 4 and DualSense pads itself; their trigger effects, light bar, haptics and speaker are then not sent. |
| `LARP_SHADER_REPLACE` | `<folder>`, `0` | `bin\shader-replace` | Folder of replacement shaders; `0` runs every shader as translated (no folder needed). For bisecting `0x887A0005`. |
| `LARP_HOST_FLOAT` | `0`/`off`, `1`/`on`, bitmask `1..7` | `0` (off) | Opt-in NVIDIA-only float lowering fast-paths (`1` / `on` enables `0b111`; bit `0` = native `FMax`/`FMin`, bit `1` = `legacy_mul` normal non-zero constant shortcut, bit `2` = `med3` clamp for two non-NaN constants). Gated strictly to DXGI `VendorId == 0x10de` at runtime (no-op on AMD/Intel) and folded into `shader_cache.rs` `build()` so `=0` and `=1` shader caches stay isolated. |
| `LARP_HOST_NVIDIA` | `1`/`on`/`true`, `0`/unset | unset (`false`) | Manual CLI-only override for offline `larp translate` (e.g. testing `LARP_HOST_MAX_WAVE=32` with `LARP_HOST_FLOAT=1` without a live GPU). Not a runtime GPU-detection substitute; `larp-gpu` always checks DXGI `VendorId == 0x10de`. |
| `LARP_OWNERLESS_VIEWS` | `<n>`, `0` | `1048576` | How many view-table entries with no resource to free them are kept. A placed view that no longer fits a shape record becomes one, and nothing else frees it: about 15,000 a second once the shapes are full, 16.7 GB after 70 minutes, and the frame time doubles. `0` keeps them all, as before. The oldest past the cap are dropped. A slot still naming a dropped entry reads as no view until the title writes that slot again. Every five minutes the log has a `views' table:` line with the shapes used, these entries kept, and how many placed views found the shapes full since the last line; a warning marks when the shapes first fill and when the cap is first reached. |
| `LARP_KEPT_MIPS_MB` | `<MiB>` | one twenty-fourth of the card's target, bounded between 128 and 512 MiB | Overrides the ceiling for unused mip textures. `0` disables the cache. The card's budget can still cause earlier eviction. A smaller cache may reread textures when an area is revisited. |
| `LARP_OPT_VIEW_MIRROR` | `0`/`off` to disable (takes effect on restart) | on | Skips redundant `null_for` D3D12 calls via per-slot `null_kind`, shadows `strides` to avoid no-op WC GPU memory flushes, and uses a lock-free `is_buffer` bitset in `HostHeap::note_buffer` (on top of the striped `HostHeap::made`). |
| `LARP_OPT_RELEASE_HELD` | `0`/`off` to disable (takes effect on restart) | on | Skips contending on `RELEASING` during speculative `queue::release_held` calls (`try_lock` + `RECHECK` handoff), and drops completed release-only COM uploads/shadows on a bounded low-priority `larp-reaper` thread. |
| `LARP_AUDIO_LOCK` | `1` to enable, `0`/`off` to disable | off | Locks APU heap pages (XMA input and rings) in the process's working set, up to 1 GiB, so a long session that has paged most of larp's committed memory out does not make a burst of new voices wait on those pages and miss the mixer's deadline. |
| `LARP_FSR_AUTO_EXPOSURE` | `0`, `off`, `false`, `no` to disable | title / FSR default | Experimental AMD FSR-only override: clears `FFX_UPSCALE_ENABLE_AUTO_EXPOSURE` when creating the FSR context. Unset preserves the title's flags. Ignored by DLSS and DittoSR. |
| `LARP_FSR_PRE_EXPOSURE` | positive finite float (e.g. `0.25`) | title default | Experimental AMD FSR-only override for `DispatchUpscale::pre_exposure`. Invalid, zero, negative, NaN and infinite values are ignored. Ignored by DLSS and DittoSR. |
| `LARP_TEXTURE_AT_CACHE` | `1`, `on`, `true`, `yes` to enable | `0` (off) | Caches up to 16,384 canonicalized `(address, desc)` lookups per thread in `resource::texture_at`. Repeated hits avoid the `PLACED_TEXTURES` mutex at a cost of up to ~1 MiB per recording thread. Tested on RTX 5090 under Linux (Proton / vkd3d-proton) and native Windows D3D12. The Windows run showed no consistent 1% low improvement in a GPU-bound scene. [Windows measurements](https://github.com/gamingwithhomie/larp/pull/1279#issuecomment-7464163000) |
| `LARP_ANTILAG2` | `0`, `1` | `0` | AMD Radeon Anti-Lag 2 (AMD driver only): the driver paces each frame's start just before the title reads input. Off while frame generation runs. |
$L

### Added in 0.2.22

Most come from Larp More Better 0.9.0. Those marked off have not been measured here yet. Diagnostic and developer switches are listed in `docs/plans/0.2.22-moonshot-switches.tsv`.

| Variable | Values | Default | Description |
|---|---|---|---|
| `LARP_CVV` | `0`, `1` | off | Experimental NVIDIA CPU-visible buffers on native Windows. Requires an expanded BAR over 256 MiB. Native GPU upload support takes priority. The launcher and F10 use `cvv`. |
| `LARP_DESCRIPTOR_STRIPES` | `0`, `1`, `2` | unset | Legacy descriptor lock mappings. Mode 0 selects 64 low-bit locks, 1 hashes into up to 1024 and 2 into up to 16384. Leave unset for the current mapping (up to 4096). `LARP_VIEW_STRIPES=0` forces a single lock. |
| `LARP_DEPTH_OF_FIELD` | `0`, `1` | game | Set to 0 to suppress depth-of-field blur. The legacy `LARP_DOF` alias applies only if the current variable is absent. |
| `LARP_HAGS_HINT` | `0`, `1` | on | On native Windows, use the current adapter scheduling state to explain Streamline result 4. Read-only. |
| `LARP_GROUP_KNOWN_SHADERS` | `0`, `1` | off | Summarize missing DXIL warnings for 29 listed compute programs. Draws that depend on them are still dropped. |
| `LARP_LARGE_PAGES` | `0`, `1`, `auto` | off | Play or direct CLI execution requests one 256 MiB mimalloc arena. Requires a token with Lock pages in memory, 2 MiB pages, at least 23 GiB RAM and 4.25 GiB free physical and commit headroom. Explicit mimalloc large page variables win. Excludes guest memory. |
| `LARP_LMB_MELEE` | `0`, `1` | off | Add X to primary mouse clicks when confirmed unarmed on foot in build 1.0.2.1. `LmbMelee` in bindings.ini takes priority. |
| `LARP_FLIGHT_MOUSE` | `0`, `1` | off | Route aircraft pilot mouse movement to pitch and roll. `FlightMouse` in bindings.ini takes priority. |
| `LARP_TRAINER` | `0`, `1` | off | Enable the in-process Z-ROX controller page. Navigation buttons stay with the open menu until it closes or its heartbeat expires. `DARNER_TRAINER=1` also enables it. |
| `LARP_FRAME_CAP` | `auto`, `10`-`1000` | unset | Most shown frames a second, generated frames counted. `auto` stays just under the display's refresh rate. |
| `LARP_UNFOCUSED_FPS` | `1`-`1000` | unset | Most frames a second while the game's window is in the background. |
| `LARP_SYNC_INTERVAL` | `auto`, `0`-`4` | `auto` | Vertical blanks each present waits for, in place of what VSync would pick. |
| `LARP_F11_SCREENSHOT` | `1` | off | F11 saves a picture the way photo mode does. |
| `LARP_HDR_AUTO` | `1` | off | With HDR asked for, turns Windows HDR on for the game's monitor when it is off. |
| `LARP_REFLEX_MIN_QUEUE` | `1` | off | Asks the NVIDIA driver for the shortest render queue. Not used behind Streamline. |
| `LARP_MENU_FG_PAUSE` | `1` | off | Streamline makes no frames while a menu or the map shows. |
| `LARP_DLSS_JITTER_32` | `0`, `1` | unset | `1`: at least 32 jitter phases (NVIDIA's advice for Ray Reconstruction); `0`: at least 16. |
| `LARP_DLSS_JITTER_SEQ` | `r2` | Halton | The jitter sequence. `r2` never repeats. |
| `LARP_RR_RAW_GLASS_ALBEDO` | `0`, `1` | `1` | Darkens the room's colour behind reflecting glass in Ray Reconstruction's guides. |
| `LARP_SHADOW_WAIT` | `1` | off | A shadow draw waits for its pipeline instead of being left out while it is made. |
| `LARP_PIPELINE_WAIT_MS` | milliseconds | unset | Most time a frame's draws wait, together, for graphics pipelines being made. Later draws are left out until theirs is ready, for about 3 s at most (30 s at very low frame rates). |
| `LARP_AMD_LEAVE_OUT` | `off` | on | Leaves out the explosion pipeline that resets RDNA 3 and 4 cards. |
| `LARP_GATHER_BARRIERS` | `0`, `1` | not on NVIDIA | Full barriers around two ray tracing gathers: `1` on every card, `0` on none. |
| `LARP_RT_PAINT_BOUNDED` | `0`, `1` | `1` | Bounds the paint table that ray tracing resolves read. |
| `LARP_RT_HOLD_FRAMES` | frames | `0` | Drops traced work in a new world's first frames, for RDNA 2 cards that hang there. |
| `LARP_RT_SPARE_SLABS` | `0`-`32` | `0` | Empty ray tracing buffers kept for the next structures. |
| `LARP_VRAM_TRIM` | `1` | off | Lets unused kept textures go earlier as video memory fills up, in five steps from 70% of the budget. |
| `LARP_CARD_BUDGET_PERCENT` | `50`-`95` | unset | Most of the card's own memory the game may plan with. |
| `LARP_KEPT_MIP_TTL_S` | seconds | unset | Kept textures unused for this long are let go. |
| `LARP_KEPT_AGAIN` | `1` | off | Protects kept textures that were asked for again soon after they were dropped. |
| `LARP_CARD_POOL` | `1` | off | Small video memory buffers share 4 MiB heaps. |
| `LARP_BUFFER_AHEAD` | `report`, `1` | off | Makes a buffer's copy when the game writes its view, before the first draw needs it. |
| `LARP_TEX_UPLOAD_BOUND_MB` | `64`-`1024` | built in | Most texture upload bytes that wait for a submission. |
| `LARP_OPT_FEED_KEEP_UPLOAD` | `1` | off | Keeps large upload buffers for the next pieces, for cards without Resizable BAR. |
| `LARP_ALLOCATOR_TRIM` | `1` | off | Releases command allocators that grew in a heavy frame, to give RAM back. |
| `LARP_XMEM_LAZY_COMMIT` | `1` | off | Counts the game's pages against Windows' commit limit when they are mapped, not when they are reserved. |
| `LARP_WC_KEEP` | `2`-`256` MiB | off | Keeps freed ranges of upload memory for reuse. |
| `LARP_COMMIT_GIVE_BACK` | `0`, `1` | `1` | When Windows refuses memory, frees what can go and tries once more. |
| `LARP_DSTORAGE_LOW_IO_PRIO` | `1` | off | Texture detail is read at low disk priority, so other reads go first. |
| `LARP_DSTORAGE_STATUS_WAIT` | `1` | off | The game's streaming thread sleeps until a read finishes (1 ms at most) instead of asking again and again. |
| `LARP_DSTORAGE_CACHE_TWO_HIT` | `1` | off | A disk cache more than 60% full takes only what was asked for twice. |
| `LARP_CONSTANTS_ONCE` | `1` | off | Constants used again in the same command list are uploaded once. |
| `LARP_JOB_FUTEX` | `1` | off | The game's job workers sleep in Windows instead of polling. |
| `LARP_JOIN_WAKE` | `report`, `1`, `all` | off | Wakes sleeping workers when the main thread waits for their work. |
| `LARP_PATCH_WAITS` | `1` | off | Replaces the console's `monitorx`/`mwaitx` waits. |
| `LARP_GPU_RECORD_POOL` | `1` | off | Twice the room for the game's GPU records, for scenes with many people. |
| `LARP_TREES_ABOVE_RETAIL` | `1` | off | Lets tree quality go above the game's own level, where trees can vanish. |
| `LARP_TREE_DISTANCE_FIX` | `1` | off | Corrects the distances of high tree quality, and lets it go above the game's own level. |
| `LARP_THIN_LIGHT_ABOVE_RETAIL` | `1` | off | Lets light through thin surfaces go above the game's own level, where faces can show coloured noise. |
| `LARP_AUDIO_51_REMAP` | `0`, `1` | `1` | Sends the side channels to the back speakers on Windows 5.1 outputs that have those. |
| `LARP_AUDIO_DEVICE_MS` | up to `200` | unset | Shortest sound buffer in milliseconds, against crackling. |
| `LARP_AUDIO_PACER_HIRES` | `1` | off | Times the sound threads with a high-resolution timer. |
| `LARP_IME_DETACH` | `0`, `1` | `1` | Keeps Chinese, Japanese and Korean input methods off the game's window. |
| `LARP_EXIT_GAME` | `0`, `1` | `1` | Shows the pause menu's own Exit Game row. |
| `LARP_PROMPT_HANDBRAKE` | `1` | off | The handbrake key also answers on-screen prompts for its button. |
| `LARP_PAD_FIRST_PERSON` | `stick_clicks`, `square_dpad_down` | off | A button chord that switches first person. |
| `LARP_PAD_PARTIAL_TRIGGER` | `auto`, `1` | off | Steady part pressure for pads whose triggers are only on or off: hold the trigger, press both sticks, then D-pad up or down. `auto`: the right trigger only, and never on a pad that reports part presses. |
