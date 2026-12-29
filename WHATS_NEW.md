# What's New

## 0.2.22

- Offline achievements (`LARP_ACHIEVEMENTS=1`, off by default) track local numeric progress with the clean-room 55-entry catalog and optional `achievements-catalog.tsv` overrides, viewable in F10 → Display and read-only in the launcher (Display → Offline achievement history). Configure unlock notices with `LARP_ACHIEVEMENTS_TOASTS` (`auto`/`on`/`off`) and optional synthesized or `.wav` unlock chimes with `LARP_ACHIEVEMENTS_SOUND` (off by default).
- Guarded opt-in RT/FG controls: `LARP_FG_CAMERA` (`real`, `projection`, `synced`), `LARP_RT_GI_ULTRA`, `LARP_RT_ULTRA` (denoiser presets with stock restoration), `LARP_RR_FULL_RATE` (opaque reflection grid/resolve selection), `LARP_RR_HIT_FILTER` (`nearest`, `bilateral3`, `legacy`), `LARP_RR_TOKSVIG` (with unfiltered fallback), and `LARP_RT_LIVE_CHUNKED` (4 MiB submitted-only BLAS bucket caching preserving `LiveCache` scoping).
- Opt-in display, pacing, and streaming switches: `LARP_UI_HALF=1` (1080p host copies for 4K interface targets on sharing cards with 1080p output), `LARP_FRAME_PACING_FPS` and `LARP_FRAME_PACING=static|cap` (preserving VODKA's adaptive blocking-flip pacer as default), `LARP_SCREENSHOTS` custom folder override, `LARP_RECORDER_WORKERS` / `LARP_SUBRENDER_CAP`, and opt-in `LARP_SEED_PIPELINES=1` / `LARP_SEED_PIPELINES_DIR` read-only fallback for `drawn-pipelines.txt` and `quad-pipelines.txt`.
- Signed Streamline remains the default DLSS frame-generation path (`LARP_FG_BACKEND=streamline`), with opt-in experimental 2x direct NGX (`LARP_FG_BACKEND=ngx`), DittoSR upscaler slot 5 and generator slot 7, and Windows device/driver/PIX-scoped pipeline blobs (`LARP_PIPELINE_BLOBS`, `LARP_PIPELINE_BLOBS_MEMORY_MB`).
- Opt-in loader and HLE switches: `LARP_TLS_ELIDE=1` and `LARP_TLS_KEEP_INDEX=1` (staged transactional TLS rewriting, default off) and `LARP_SYSDEP_SPIN_ITERS` (0..=4096, default 16) for `LARP_JOB_FUTEX=1` address waits.
- If Windows refuses a GPU buffer or alias heap allocation due to memory pressure, Dekubi can release unused heaps and retry once. Disable with `LARP_COMMIT_GIVE_BACK=0`.
- On 1.0.2.1, try `LARP_WATER_DISTURBER_ORDER=probe` to log water pass ordering or `=1` to test the foam and ripple fix. Default is off.
- `LARP_MONITOR` accepts a Windows device name or a primary-first number when `LARP_DISPLAY` is unset. `LARP_RAM_TRIM=1` uses smaller driver-cache trimming steps and skips work during pipeline compilation.
- D16 depth with stencil now scales the constant depth bias when translated to D24. Native D24 stays unchanged. Set `LARP_D16_BIAS=0` for comparison.
- On 1.0.2.1, adjust sun shadow sharpness in Picture or F10. Select 100% for original softness. Hair now casts tiled sun shadows on Low. Use `LARP_HAIR_TILE_SHADOWS=off` for original behavior.
- Auxiliary clears of a recurring local shadow map can use private depth storage. Set `LARP_LOCAL_SHADOW_ISOLATION=0` to disable this.
- Try `LARP_F64_FRUSTUM=1` for double-precision culling corners. Use `LARP_NO_LETTERBOX=auto` or its alias `LARP_ULTRAWIDE_LETTERBOX=auto` to remove cinematic bars on configured ultrawide outputs.
- `LARP_KEPT_MIP_TTL_S` enables gradual eviction of idle retained mips after the selected seconds. Leave unset for normal retention.
- Set `LARP_FG_MIN_FPS` to limit generated frames per real frame. Optional `LARP_FG_TARGET` lowers the refresh rate used in that calculation. Neither option guarantees a minimum FPS.
- MVFG limits compatible depth history copies to the motion vector grid. Replaced history textures stay alive through GPU completion.
- The Windows core checks required CPU instructions and OS vector state on startup. Tuned builds can now explain missing features before gameplay.
- Raw reflections keep glass albedo attenuation by default. Use `LARP_RR_RAW_GLASS_ALBEDO=0` to keep the room albedo unchanged under glass.
- The background texture worker can trim idle retained mips in pressure tiers with `LARP_VRAM_TRIM=1`. This is opt-in. The separate idle timeout also runs on the default worker.
- Developers can inspect a local shader archive with the `shader-audit` example. It reports container metadata and compares optional hot and runtime catalogs.
- A failed 2D texture upgrade can retry the missing levels on the next request. SDL retries opening a connected controller with delays from half a second to eight seconds.
- On supported 1.0.2.1 builds, `LARP_WEATHER=varied` selects Moonshot varied weather. Choose low, medium, high or extreme with `LARP_WEATHER_VARIANCE`. Use `fix` or `off` for seasonal fixes or original weather. Unset keeps your existing setting.
- Pipeline logs now separate slow disk reads and validation from slow driver calls at 100 ms. Set `LARP_PSO_DRIVER_PROBE=1` to include process page faults and thread user time.
- Experimental Moonshot idle PSO loading is available with `LARP_PSO_IDLE_HYDRATE=1` on systems reporting more than 32 GiB RAM. It attempts up to 2,048 warmed pipelines and stops on a slow attempt. It is off by default.
- The `larp-formats` example `texture-check` checks .ttpf layouts and .txp indexes offline. It does not verify texture payloads or install packs.
- Concurrent requests for the same GPU buffer now share creation work. Set `LARP_ONE_MAKER=0` to disable it. Moonshot background buffer preparation is experimental and opt-in with `LARP_BUFFER_AHEAD=1`. Use `report` for timing only.
- PC Setup verifies both HDR shaders and the NVIDIA variant. To restore missing files, choose Repair missing shaders and select shader-replace from a clean extraction of this version. Move any modified files you want to keep outside the pack first.
- Neural Rendering and Frame Warp open a local file picker. For RTX 50, import your licensed NVIDIA-signed nvngx_dlssnr.dll 310.9.16 or the matching standalone NR v0.10.11 ZIP. The launcher verifies the selected file. A verified file still requires compatible hardware, drivers and NGX.
- ANR-FG and LSFG prepare their optical-flow pipeline on a worker. While it starts, the game continues presenting real frames. The launcher and in-game selection stay unchanged.
- Startup gives priority to previously used shadow pipelines that stalled world entry or driving. Automatic lazy loading can prepare up to 32 additional matching pipelines when RAM and graphics memory allow.
- Dekubi Temporal releases obsolete history when output size changes and resets after missing inputs. Frame generation uses inline storage for common depth and motion transitions.
- Local frame captures include title frame intervals and release-build presentation counters for the layer's own pacer. Vendor-managed frame generation needs separate measurement.

## 0.2.21

- Open **Dekubi X.exe** for the full launcher. Windows falls back to the native dialog if it cannot start **larp-launcher.exe**. Run `"Dekubi X.exe" launcher` to open the native dialog directly.
- Check for updates from the launcher. Windows verifies the selected GitHub archive against its published SHA-256 and size before unpacking it. No update runs at startup.
- In **Mods**, select a trusted F5 DLL separately from native mods. Save your Dekubi Online nickname in `%LOCALAPPDATA%\DekubiX\online.cfg` (or your custom `DEKUBI_HOME`). Press **F5** in game to host or join. No connection starts when you save.
- ANR-FG reuses compiled bytecode after the first run and recompiles damaged cache entries. F9 now shows temporal input and output sizes. Temporal scaling applies mip bias, and HUDless frames stay reserved until GPU work retires.
- The Linux package uses a native launcher and the Windows core through Proton or Wine. Its scripts are adapted from VODKA 0.9.2, including XiRIseven and LarpCity's work. Run `bash linux/setup.sh --check` to check local prerequisites.

## 0.2.20

- Open **larp-launcher.exe** for graphics profiles, shader preparation, runtime installation, controller setup and diagnostics. **Dekubi X.exe** keeps the native launcher and its verified update flow.
- Use **F10** for live settings, **F9** for performance and **F5** for Mods and Dekubi Online. Both settings and Mods share the emerald overlay.
- Frame Warp tracks the camera that consumed the input. Frame IDs advance before idle skips. Texture detail defaults to Auto and explicit levels take priority over pressure adjustments.
- The renderer includes the 0.9.2 changes to bindings, lighting, shader translation, memory management and frame generation. Send-as-prepared stays in report mode by default.
- Optional runtimes are separate. Get Runtimes downloads the ones their makers offer; the Frame Warp and neural rendering DLLs are only checked, not downloaded. The VIrage benchmark needs its original checked archive in benchmark-tools. Third-party mod binaries and unlicensed neural rendering DLLs are excluded.
- **Credits:** the engine, the new launcher and the menus build on VODKA 0.9.2 by skuza and contributors (GPL-3.0-or-later); see `CREDITS.md`.

## 0.2.19

Test build, not played through yet.
- **Fewer crashes:** room for twice as many of the game's draw records, whose running out ended the game
  (`LARP_RECORD_POOL=0` for the old way); releasing a script picture and a moment of short memory no longer end it.
- **Ray tracing and picture:** an object's ray tracing data is only updated in place when its shape still matches, copies
  wait for the shaders that write them, and three more large effects run in parts instead of being cut off.
- **Streaming:** the reads the game waits for come first, and reads Windows had no room for are tried again.
- **VRAM:** idle working memory and the sharpening copy are given back when unused.
- **Frame rate:** your frame-rate cap stays when the game asks for 60. New and off by default: `LARP_FRAME_PACING=1`
  evens out alternating short and long frames below the cap, and may cost a few percent of FPS.
- **FSR:** starts its history anew after a missed frame, against brief ghosting.
- **Saves, settings and input:** damaged saves are refused instead of read, a settings file that is locked for a moment
  is written again, and mouse buttons no longer stick when the window misses the release.
- **Credits:** most of this comes from VODKA 0.7.1 to 0.9.2 (GPL-3.0); see `CREDITS.md`.

## 0.2.18

Test build, with everything of the 0.2.17 test build.
- **Reflex 2 (Frame Warp) follows your hand better:** it now predicts mouse and right stick up to the moment the
  frame is shown, turns the picture at most 1.9 degrees (was 12) and mirrors the edges, so turns should shake and
  smear less. Generated frames no longer slide sideways far from the middle of the map. `LARP_FRAME_WARP_PREDICT=0`
  brings the old behaviour back.
- **Fast driving:** game data that has waited is read at the game's own priority, with more room for reads in flight
  (64 to 96 MB from 16 GB of RAM; `LARP_DSTORAGE_PRIORITY=0`, `LARP_DSTORAGE_STAGING_MB=32` for the old way).
- **6-core processors:** 6 recording threads instead of 8 (`LARP_SUBRENDER_WORKERS=8` for the old way).
- **From 0.2.17:** Frame Warp starts from the mouse the game itself read, the streaming budget grows into free VRAM,
  a faster (fat LTO) build.

## 0.2.16

Full CPU, memory, VRAM, shader, upscaler, launcher, and F10 overlay update. **The first start rebuilds the shader cache once** (for the new NVIDIA float fast path, FMA shadow fix, and vectorized SRV loads); later starts are normal.
- **Fixes after review and first play tests:** Reflex 2 + Frame Generation no longer warps generated frames while the mouse is still (fixes the FPS drop), Frame Warp frees its VRAM on resize, an explicit Texture detail (`full` too) is no longer lowered by Dynamic VRAM, the window filter works under Frame Generation, and `LARP_PATCH_INSERTQ` is actually on.
- **New upscalers & 16-mode Window Filter (Launcher + F10 overlay):**
  - **Intel XeSS 2.0.2 DX12** (`xess`, choice 5; runs on NVIDIA, AMD, and Intel SM 6.4+ GPUs) with Intel-signed `libxess.dll` and Intel license bundled.
  - **Dekubi temporal** (`dekubi-temporal`, choice 6; built-in HLSL compute temporal super-resolution + HDR-safe spectral sharpening, runs on any D3D12 GPU with zero external DLLs).
  - **16-mode live Window Filter** (`DEKUBI_WINDOW_FILTER`, Launcher Display tab + F10 Picture tab): Bilinear (default zero-copy fast path), Nearest, Bicubic, Gaussian, ScaleFX, FSR 1, Lanczos, Spline1, Area, MMPX, RCAS, CAS, Hermite, xBRZ, Jinc, and Dekubi spatial.
- **Lower CPU overhead & fewer hitches:** `LARP_WAIT_SPIN_US` defaults to `50` us on ≤8-core CPUs (explicit setting wins); D3D12 background shader recompilation disabled by default (`LARP_D3D12_BACKGROUND`) with idle-priority fallback (`LARP_D3D_BG_IDLE`); title busy-wait fences sleep via `WaitOnAddress` (`LARP_OPT_FENCE_WAIT`, 25 ms timeout); console `insertq` instructions patch in-place (`LARP_PATCH_INSERTQ`); streaming thread parks instead of spinning when the stream budget is full (`LARP_PAGER_PARK`); card clock only runs when needed (`LARP_CARD_CLOCK`); fed-heap copies run unlocked without per-call clock overhead (`LARP_HEAPFEED_UNLOCKED`, `LARP_TRIM`); 256K descriptor streaming history eliminates aiming/zoom full-heap stalls (`larp #4910`); pipeline workers cap at 2 in play (`LARP_WORKERS_IN_PLAY_CAP`); RT counters in VRAM (`LARP_RT_COUNTS`); opt-in recording-thread priority boost (`LARP_OPT_RECORD_PRIORITY`) and even frame pacing (`LARP_EVEN_PACING`).
- **8 GB VRAM & 16 GB RAM stability:** D3D12 Tight Alignment for placed textures (`LARP_TIGHT_ALIGNMENT`); empty card buffer heaps released near VRAM budget (`LARP_HEAPS_GIVE_BACK`); alias-pool heaps tagged Critical residency (`LARP_RESIDENCY_ALIAS_POOL`); small host copies packed 4 per 256 KiB heap on <10 GB AMD cards (`LARP_PACK_COPIES`); opt-in placed render targets (`LARP_COMMITTED_RT_PLACED_TEST=1`) and opt-in dynamic VRAM mip drop for Auto Texture Detail (`LARP_DYNAMIC_VRAM=1`); translated DXIL blobs shed after warmup (`LARP_SHED_DXIL`) and pipeline catalog mmap'd (`LARP_CATALOG_MMAP`); cold NVIDIA DXCache trimmed from RAM (`LARP_DRIVER_CACHE_TRIM`); ≤16.5 GB RAM PCs default to Series S on Auto; DLSS Frame Generation stays on past ~7 GB VRAM (`eWarnOutOfVRAM`).
- **Shader speed, AMD coherency & shadow fix:** NVIDIA native float fast paths (`LARP_HOST_FLOAT`) on by default, `LARP_FMA_SPLIT` fixes 16×16 / X-cross shadow blocks on NVIDIA, `LARP_SMEM_VEC` vectorizes multi-dword SRV buffer loads, `LARP_JOIN_EDGES` collapses empty CFG edge blocks (up to 2× fewer AMD VGPRs), and `LARP_COHERENT_VIEWS` marks UAV views globally coherent on AMD GPUs.
- **Launcher & F10 overlay controls:** NVIDIA Reflex now offers **Off / Reflex On / Reflex On + Boost / Reflex 2 (Frame Warp) / Reflex 2 + Boost** in both the launcher (Upscaling tab) and F10 > Picture (`LARP_FRAME_WARP`, NGX Feature 15 with user-supplied `nvngx_latewarp.dll` in `dlss\`); Smooth frame pacing (`LARP_EVEN_PACING`), Dynamic VRAM Auto mip drop (`LARP_DYNAMIC_VRAM`), and Boost recording threads (`LARP_OPT_RECORD_PRIORITY`) are also exposed in the launcher (with Smooth frame pacing and Dynamic VRAM live-toggleable in F10 > Picture).
- **Diagnostics, packaging & crash safety:** opt-in built-in CPU sampler (`LARP_CPU_SAMPLE`), per-minute `session watch` (`LARP_SESSION_WATCH`), 1 s upload sweep cadence (`LARP_SWEEP_SETTLE`), recursive crash-report guard, signed AMD FidelityFX SDK v2.4.0 DX12 DLLs in `fsr\`, signed Intel XeSS `libxess.dll`, and `Get NVIDIA DLSS.cmd` now also fetches Ray Reconstruction DLLs (`nvngx_dlssd.dll`, `sl.dlss_d.dll`).

## 0.2.15

All of upstream larp 1.3.0 is now in (the rest of what 0.2.14 left out). **The first start rebuilds the shader
cache once** (takes longer than usual); later starts are normal.
- **Faster loading and streaming:** game archives read about 4x faster on SSD/NVMe (hard drives keep reading one
  at a time).
- **Lower CPU load per frame:** descriptor tables are cleaned a quarter at a time, outside the submit lock.
- **Less shader recompiling and stutter:** shader cache keys only change when the code a shader uses changes.
- **NVIDIA:** frame generation (DLSS-G) gets the game's camera again; stale sampler data in the pipeline cache is
  skipped; an opt-in `LARP_HOST_FLOAT=1` float fast path. The shader replacement no longer starts the GPU early.
- **Graphics fixes:** draw lists rebuilt whole when the list before them is short, and a vertex range overflow fix.
- **Object detail distance** (`lod_scale`) is now held for the whole session instead of being reset by the game.
- **Aircraft (Classic PC keys):** W / S throttle, A / D rudder, I J K L pitch and roll (numpad still works). An
  unedited `controls.ini` moves to the new keys by itself.
- **Mods:** an `.asi` next to `ViceHook.dll` is left to ViceHook (no more error 126 or double load).
- **Better logs:** the log starts with the build, system and graphics card; zip-logs also takes the pipeline notes;
  a clear message when the FSR / DLSS runtime for frame generation is missing; a warning when frame generation
  makes frames larger than the monitor.

## 0.2.14

- **Smoother tiled shadow edges on NVIDIA** (no more stair steps; upstream larp 1.3.0 fix).
- **Shader heap hint fixed:** the start-up advice now prints a command that runs as shown, with this exe's full path.
- **Better crash and GPU logs** for bug reports (faulting instruction, placed-view table fill, audio start-up).

## 0.2.13

- **New launcher layout:** a sidebar of pages (Game, Display, Upscaling, HDR, Mods, Controls), each showing its setting.
- **Automatic updates:** a newer release installs itself after a 10-second countdown (*Cancel update* stops it).
- **Mods tab in the F10 / F1 menu:** the Mod Menu / Cheats page is the last tab; LB / RB move between tabs.
- **New keyboard keys:** V melee, X holster, Y phone, G objective, `.` or `/` radio; in a vehicle H horn,
  L headlights, Q refuel at a pump.

## 0.2.12

- **DLSS Ray Reconstruction** (launcher: Upscaling > Ray Reconstruction, Quality or Performance; F10: upscaler
  `dlss-rr`). Cleaner ray-traced reflections and lighting. Needs NVIDIA's `nvngx_dlssd.dll` in a `dlss` folder
  beside `Larp.exe` (with `nvngx_dlss.dll`); without it, normal DLSS is used. Off by default.
- **HDR tone mapping before the HUD** (launcher: HDR / RenoDX > HDR10 + RenoDRT). The picture is tone mapped to
  your display's peak while the HUD stays untouched. Needs Windows HDR on (Win + Alt + B). Off by default.
- **RenoDX HDR** now rolls off at your display's peak brightness unless you set one.
- **Phone photos are no longer black**, and textures still loading show grey instead of flashing green.

## 0.2.11

- **Reflections no longer break into 4x4 blocks** (screen-space reflections, upstream fix).
- **Less CPU work per frame** in buffer tracking and readback copies (upstream fixes).
- **Steadier start-up:** a pipeline cache written by another run at the same time counts as found, and the log
  says which shader-replacement folder was used.
- `LARP_DSP_REVERB=0` turns off the CPU reverb if audio stutters (changes the sound; on by default).

## 0.2.10

- **Faster cheats in the world.** A Cheats tab click now takes effect in about 0.15 s instead of 1 s.
- **Steadier god mode and other always-on cheats.** Refills (health, ammo, wanted level and so on) now run
  every 0.12 s in the world, not only every few seconds.
- **Less streaming churn when the card is nearly full.** The stream budget no longer keeps shrinking when
  that frees no video memory, and small streamed pages no longer go past the budget.

## 0.2.9

- **Cheats work in the world again.** Cheats tab clicks now take effect while you play (they used to
  wait forever once the world had loaded when SunshineMenu was also loaded), and the weapon, outfit
  and item lists fill again (empty since 0.2.3).
- **Dekubi Online sends your position in the world** and shows the other players.
- Works with SunshineMenu loaded; `DEKUBI_SCRIPT_HOOK=0` turns the new hook off.

## 0.2.8

- **Stream budget: No limit.** Full texture streaming detail (the game's own budget). On 8 GB cards it
  holds back by itself when the card gets within about 400 MB of full, so textures thin instead of
  the game running out of video memory. Best with Series S; Series X on 8 GB should stay on Default.
- **larp 1.2.6 fixes.** GPU stability fixes, alternative movement keys, DualSense / DualShock 4
  touchpad, better flight controls on keyboard, audio fixes (XMA, Opus, spatial sound fallback),
  safer logs (your profile folder is hidden in zip-logs), and an Italian translation.

## 0.2.7

- **Dekubi Online: rooms no longer close by themselves.** A host who opened a room before being in the
  world (or whose position could not be read) sent nothing, and the server dropped them after a minute,
  closing the room. Now a small keep-alive is sent until the position is there.
- **Dekubi Online: the real reason in F5.** When the server ends a session, F5 says why: "room full",
  "no such room (wrong/old code)", "dropped: silent for a minute" or "dropped: too many messages".
- **Dekubi Online: log line** when our position starts or stops being sent, with the reason.
- **SunshineMenu-Larp beta** (new `storymenu.dll`, with its GPL-3.0 license) is the bundled copy.

## 0.2.6

- **More streaming detail on 8 GB cards.** The small texture categories (map, interface and similar,
  16, 8, 16 and 1 MB) keep the game's own budget instead of being halved with the rest of the
  streaming pool on cards under 10 GB. This also fixes the in-game TV showing flat green.
- **Precompile after an update.** The first Play of a new Dekubi X version precompiles shaders once,
  even with Precompile shaders off, so an update doesn't stall the game while it builds new pipelines.
- **AMD.** At most 8 pipeline workers by default (AMD's shader compiler could crash under heavy
  parallel load); `LARP_PRELOAD_THREADS` still overrides it.
- **Logs.** The 5-second memory line also shows the process's own RAM and committed memory.

## 0.2.5

- **Update now.** When the launcher finds a newer Dekubi X, an **Update now** button appears next
  to Pagefile. Nothing happens until you click it. It downloads the new zip from Dekubi's GitHub
  release, checks its size and SHA-256 against the release's `SHA256SUMS.txt` (any mismatch: nothing
  is changed), unpacks it beside your folder, swaps it in and restarts the launcher. Your files that
  are not in the zip stay (logs, `online.cfg`, the DLSS files); saves and settings are in
  `%LOCALAPPDATA%\DekubiX` and are not touched. If the swap fails, the old version is put back. The
  old folder (`<folder>.old-<version>`) is kept until the launcher's next start after that.
  The first update this can install is the one after 0.2.5: 0.2.4 and older cannot update themselves.
- **Series X warning on 8 GB cards.** Picking Series X on a card with 8 GB or less shows "Series X on
  8 GB VRAM may crash (use Series S)" in the launcher: its memory needs overflow the card (missing
  textures, then a driver crash). Series X is not blocked.

## 0.2.4

- **larp 1.2.5 fixes.** 82 upstream fixes from larp 1.2.5-rc.1 that do not touch Dekubi's own code:
  vehicle headlights on Xbox X, safer save-container recovery, a `settings.ini` that is not UTF-8 is
  no longer wiped, readback memory counted, sparse-texture and copy-queue ordering, pipeline cache
  retry on stale files, a failed XMA audio decoder is reported instead of silent voices, stricter
  checks of game file headers, peak GPU memory in frame reports, and small CPU savings.
- **larp 1.2.5 graphics fixes.** Frame generation (Streamline/DLSS-FG) no longer smears or ghosts
  and resets cleanly on camera cuts, and picks the right GPU on two-GPU PCs; `LARP_KEPT_MIPS_MB` works
  even when Windows reports no video memory budget; fewer GPU errors from malformed barriers; a
  readback race and an oversized rectangle draw fixed; correct driver memory sizes; faster first-time
  shader builds.

## 0.2.3

- **Dekubi Online (first test build).** Play together over the internet through Dekubi's own server
  (no port forwarding, no IP addresses shown to other players). In the F5 menu: **ONLINE: HOST ROOM**
  (left/right: public or private; the 8-character room code goes to your clipboard), **ONLINE: JOIN
  CODE FROM CLIPBOARD**, **ONLINE: LEAVE ROOM**. Other players appear in your world and move with them.
  Set your name with `DEKUBI_ONLINE_NICK` (otherwise "Player"). Not synced yet: animations, vehicles,
  time/weather, NPCs and traffic (coming in later updates). SunshineMenu multiplayer is unchanged.

## 0.2.2

- **No more 4 fps when another program takes video memory.** When Windows lowers the game's
  share of the card's memory mid-run (a browser, Discord, an overlay), the streamed-texture budget
  now drops with it, so the game frees memory instead of being paged out to RAM; it climbs back
  as memory frees up. Log line: "streamed memory: pool budget follows the card's budget".

## 0.2.1

Dekubi X moves onto the larp codebase (`larp-*` crates, based on larp/larpcity).

- **Launcher.** Double-clicking `Dekubi X.exe` (or `larp launcher`) opens the dark-emerald launcher:
  console, resolution, upscaling, frame generation and its type (DLSS-G / MFG, FSR-FG, MVFG,
  XeSS-FG, ANR-FG, LSFG), five toggles (precompile shaders, load mods, borderless, skip intro
  movie, skip logo movies), a Last Run summary, a Pagefile shortcut, Locate game and Mod DLL.
  Every other `larp` command works as before.
- **Saves stay put.** Started as `Dekubi X.exe` with `LARP_DATA_DIR` unset, data is read from
  `%LOCALAPPDATA%\DekubiX\data` (nothing is moved or copied).
- **Update notice.** The launcher tells you when a newer release (pre-releases included) is out on
  GitHub; it never downloads or installs anything. Off with `DEKUBI_UPDATE_CHECK=0`.
- **SCSKiller** runs automatically before the title starts (`DEKUBI_SCS_AUTO=0` skips it).
- **Icon and name.** `Dekubi X.exe` carries the Dekubi X icon (also on the launcher window); the launcher, the game window caption and `--help` / `--version` say "Dekubi X" when run under that name (`Larp.exe` / `larp.exe` keep `larp`).
- **Less CPU time (AMD and Intel alike).** From upstream larp (2026-12-07): mimalloc as the allocator, warmer pipeline catalog with cached root signatures, a faster present path, deduplicated state calls, and no empty command-list submits.
- **Launcher.** New "Dynamic FPS" checkbox and "HDR / RenoDX" choice (Off, RenoDX SDR, RenoDX HDR, Native HDR10).
- Portable package: `tools\dekubi\package.ps1`.

Not in this release: Native Rust recomps, Ray tracing and Dynamic FPS toggles, the F1 menu's
"More settings" window and Mod Menu / Cheats (F5); these belong to Dekubi-Ally-X only.
