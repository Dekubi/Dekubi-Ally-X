# Credits

Dekubi X (Dekubi-Ally-X) is maintained by [Dekubi](https://github.com/Dekubi). Most of its engine is the work of the
open-source projects and people below. Each project's license still applies.
Projects without a link are no longer available on GitHub (checked 2026-12-10).

## 0.2.22 source credits

The opt-in kept mip trimming policy adapts Kelvaroq’s card budget trim work via Larp More Better Moonshot (GPL-3.0-or-later).
The Windows CPU startup check and offline shader audit come from Moonshot, including its larp-baker store inflater and shader indexer.
The selectable glass albedo pass comes from Larp More Better 0.8.1 and Beer by Foxhound. Dekubi retains the VODKA raw reflection gate.

The driver timing probe, allocation recovery logic, idle PSO loader, GPU buffer creation guard and background preparation worker are adapted from
[Larp More Better 0.9.0 Moonshot](https://github.com/larp-more-better/larp-more-better)
and its contributors, based on CuddlyBlanket’s larp-frontier (GPL-3.0-or-later).
The texture archive and pack readers include NightHammer1000’s work from skuza-oss/vodka PR #4240 via Moonshot.
Water disturber ordering is adapted from @Phantom #217 via Moonshot, including its loader helpers. Monitor numbering and incremental driver-cache trimming follow Moonshot.
D16_S8 bias scaling comes from Beer via Larp More Better 0.8.1.
Local shadow map isolation comes from skuza-oss/vodka #3392 (vodka-legacy aaa04468) via Moonshot.
Hair tile shadows, sun shadow sharpness, double-precision frustum corners, idle mip trimming and frame generation limits are adapted from Moonshot.
The existing DriveLab cinematic bar patch now accepts Moonshot's aspect and alias controls.
SDL controller retry, mip retry after refused growth and MVFG depth history and shader optimizations come from Larp More Better 0.9.0 Moonshot.
The MVFG shader retains the original ps5-mvfg attribution. Complete-texture protection follows VODKA #4020.
Varied weather is from Beer 0.13.0 by Foxhound and its vendored GPL-3.0-or-later source via Moonshot. The seasonal fix by sov87 remains separately selectable.
Dekubi retains the VODKA buffer table and restricts speculative work to registered buffers.

## 0.2.20 source credits

The engine, launcher, F9 and F10 integration incorporates VODKA 0.9.2 by skuza and contributors (GPL-3.0-or-later), including VI-Ultrawide by outcome. See the source notices and the credits below. Archivo is distributed under the SIL Open Font License. The distribution includes notices for libopus, libdeflate, D3D12 Memory Allocator and NVIDIA Image Scaling.

## Project contributors

| Contributor | Role |
|---|---|
| [Dekubi](https://github.com/Dekubi) | Owner and maintainer |
| Claude (Claude Code, by Anthropic) | Planning, code, ports, tests, documentation |
| Gemini (Antigravity, by Google) | Code review, log and crash analysis, help with 0.1.x ports |
| Ollama (running Alibaba's Qwen) | Local drafts of small scripts and text |

The AI tools' makers do not sponsor or endorse this project.

## Foundations

| Project | Author | License | What it gives Dekubi X |
|---|---|---|---|
| [larp](https://github.com/larpcity/larp) | larpcity, CNF and contributors | GPL-3.0-or-later | The engine since 0.2.1 (0.2.15 includes larp 1.3.0) |
| VIctory | Marvisak and contributors | GPL-3.0-or-later | The project larp is built on: loader, runtime services, D3D12 back end, shader recompiler |

## Ported code and ideas

| Project | Author | License | What it gives Dekubi X |
|---|---|---|---|
| [Darner](https://git.gtahub.st/TrustNo1/Darner) | TrustNo1, tyr0nsur and contributors | GPL-3.0-or-later | NVIDIA profile tool, HDR10 output, Streamline frame generation, mouse camera and map mouse, button prompts, water and AMD fixes |
| [DropItLikeItsHot](https://github.com/RicerBoy/DropItLikeItsHot) | RicerBoy and contributors | GPL-3.0-or-later | DLSS Ray Reconstruction, HDR tone mapping before the HUD, key layout, launcher look, `LARP_D3D_BG_IDLE`, `LARP_SUBRENDER_LPT` (after LarpCeption & GimzzyLarp), `LARP_WATER_CLEAR` (after DelusionFix), `LARP_FMA_SPLIT` |
| VODKA | skuza and contributors | GPL-3.0-or-later | NVIDIA DXCache working-set trim (`LARP_DRIVER_CACHE_TRIM`), 8 GB DLSS-G `eWarnOutOfVRAM` stability fix, compile-worker commit-charge throttle (`LARP_COMPILE_COMMIT_CAP`), `LARP_SHED_DXIL`, send-as-prepared split submissions (`LARP_SEND_AS_PREPARED`, with the author's permission), Frame Warp's input prediction as VODKA 0.7.5 refined it, DirectStorage urgency and staging floor, recording threads by processor, DirectStorage real-time order with polled reads first (`LARP_DSTORAGE_BARRIER_PRIO`; the polled-read rule by @nvdw1, #3791), protected DirectStorage reads (`LARP_DSTORAGE_SHIELD`), DirectStorage retries when Windows is short of resources (@Elijah-J #2619, @VGLALALA / @ddxsuperman #4657), plain reads straight into mip buffers, precise end of frame waits (`LARP_FRAME_WAITABLE_TIMER`), idle scratch chunks freed (`LARP_BIND_SPARE_TRIM`), a cap on idle indirect buffers (`LARP_IDLE_INDIRECT_CAP_MB`), half floats rounded to even (JAXE / MrEikka, ported by @notgoodatstocks), only accepted presents counted (@justlacia), the VKD3D fault-mode warning (Gabriel Girouard), the null queue handle check (@Nik1313132), save read checks (borxR), buffer copies ordered behind shader writes (@lighterme), script picture release (@smasimar), sharpening copy release (@NebulaeTUT), stale reservations, three more split dispatches, overlay windows skipped, ray tracing update check, descriptor heap retry, room for more draw records (`LARP_RECORD_POOL`, @sanleesam #3802), the FSR history reset after a missed frame, the second read of a damaged file record, the size check on streamed releases (borxR), the adaptive frame pacer (`LARP_FRAME_PACING`), the present gate (`LARP_PRESENT_GATE`), more frame batches for the title (`LARP_FRAME_BATCH_POOL`; @notgoodatstocks #4882, first in Vilocity) and a wait when none is free (`LARP_FRAME_BATCH_RECOVERY`; @switchboy #1428, @BigBungus1234 #3402), the script guard for two story mission crashes (`LARP_SCRIPT_GUARD`; the entity search from the LinkoArts fork, the script frame layout from [clancy-larp](https://github.com/ka1qux/clancy-larp) by ka1qux), the Rain Fix (`LARP_RAIN_FIX`; Enlil #1652, rebased by @kGierek #2326), a warm shader list that player settings no longer change, memory given back by Streamline frame generation, buffers destroyed on the release thread, hit guards in the ray query shaders and the local shadow tile fix, light probe buffers after Ultra, the shared-pool overlap limit (`LARP_ALIAS_OVERLAP_LIMIT`), audio memory kept while it is decoded, PlayStation sticks at rest on exactly 0 (after recompdev/tequila), raw mouse input taken back after an overlay, the keyboard gas ramp (@ash), sensitivity and curve for each stick (@60un #2812), the vehicle radial wheel's keys, controller button remapping, the controller speaker (after Chris346logo/dualsense-ps5-parity), the XMA volume step at the end of its bits (@blurzzd #1020), key and light bar hex checks (@Kal0s-design #2074, #2078), a second try at releasing the triggers (@yadavsachinX #4703), the `MB4`, `MB5` and `Bksp` key names and comments kept beside a changed key (@rdj415 #4944, #4949), the pads' effects stopped at vibration strength 0 and while the keyboard is used, wanted stars on a DualSense's player lights, button prompts for controllers read through SDL at start, DualSense effects also with SDL3 in place, lighting tiles past 4096 pixels (@challi1337's #3916, after fablinoo/kelvaroq), lane pairs for group programs with barriers in loops, shadow mask wave body, XeSS status, settings retry and input fixes, translator rules by program: shadow atlas layout (#2806), water resolve, full-resolution reflection filters, cube array and rounded point samples, tiled shadow forms (after VIctory 077f9da by Bruno Magalhães, @frizzynero's Whiskey, megafist-dragon #468 and VGLALALA/vodka-rdna #39) and the group barrier guard for wave-wide branches |
| [vodka-fw](https://github.com/tomk134/vodka-fw) | tomk134 (tomgks#1371) | GPL-3.0-or-later | Frame Warp: mouse and stick prediction, slow-pan fade, 1.9 degree reach, mirrored border |
| MiniXS | Androtim and contributors | GPL-3.0-or-later | In-place `insertq` thunk patching (`LARP_PATCH_INSERTQ`), `LARP_TIGHT_ALIGNMENT`, `LARP_DYNAMIC_VRAM` |
| [hdr-larp](https://github.com/sov87/hdr-larp) | sov87 | GPL-3.0-or-later | HDR tone mapping shaders (`shaders/replace-hdr/`) |
| [RenoDX](https://github.com/clshortfuse/renodx) | clshortfuse | MIT | RenoDRT tone mapping and grading math |
| [ReVIctory](https://github.com/ReTerryDavis/ReVIctory) | ReTerryDavis, staticman256 and contributors | GPL-3.0-or-later | Settings hook, descriptor work |
| [larp-amd](https://github.com/iceboerg00/larp-amd) | iceboerg00 and contributors | GPL-3.0-or-later | AMD pipeline worker limit, small texture category fix, frame generation camera (from MrEikka/jaxe) |
| [VIctory-Hydra](https://github.com/ToLIManl/VIctory-Hydra) | ToLIManl | GPL-3.0-or-later | World detail distance (LOD) hook places |
| [Fritchii](https://github.com/Frizti/Fritchii) | Frizti and contributors | GPL-3.0-or-later | Dynamic FPS (after Dark's built-in patch) and frame generation pacing ideas; base of Dekubi Ally, where SCSKiller comes from |
| [Lichii](https://github.com/zortos293/Lichii) | zortos293 and contributors | GPL-3.0-or-later | The emulator Fritchii builds on, itself based on Eglantine, Eden, yuzu and Sudachi |
| [longroad](https://github.com/Lesloo/longroad), [foxhound](https://github.com/readmet3xt-lab/foxhound) | Lesloo; readmet3xt-lab | GPL-3.0-or-later | NVIDIA float forms in the shader translator |
| VIctory (DexNom) | DexNom | GPL-3.0-or-later | AMD RX 9000 driver crash fix |

## Earlier versions (0.1.x)

The 0.1.x line also built on victory-fork (fxceless),
VItoriaBr (uiliannn), ztrx (Zettrox),
VIctory-NVIDIA (trustno1-coder and contributors) and
mandy (ProjectLeonida), all GPL-3.0-or-later.

## Libraries and bundled files

| Component | Owner | License |
|---|---|---|
| [D3D12 Memory Allocator](https://github.com/GPUOpen-LibrariesAndSDKs/D3D12MemoryAllocator) | Advanced Micro Devices, Inc. | MIT |
| [NVIDIA Image Scaling](https://github.com/NVIDIAGameWorks/NVIDIAImageScaling) | NVIDIA Corporation | MIT |
| [Larp Universal Rain Fix](https://github.com/KetcappDev/Larp-Universal-Rain-Fix) | KetcappDev | MIT, by way of VODKA |
| [reflex2-framewarp-reshade](https://github.com/chasmlol/reflex2-framewarp-reshade) | chasmlol | MIT |
| [SDL3](https://github.com/libsdl-org/SDL) | Sam Lantinga and contributors | zlib |
| XeSS frame generation and XeLL | Intel Corporation | Intel's license, in the package's `xess\` folder |
| DirectX 12 Agility SDK | Microsoft Corporation | Microsoft's redistributable terms |

SDL3, XeSS and the Agility SDK are in the release package, not in this repository. NVIDIA's DLSS
files are in neither: players download them from NVIDIA.

## Reference only

XCL (xcl-dev, ivall and contributors) is GPL-2.0-only, which cannot be combined with
this GPL-3.0 project. The current source uses it only as a behavioural reference. The old `merge/0.1.38` branch still has
two files ported from it (`console_insn.rs` and `console_insn_decode.rs` in `crates/ally-loader/src/`).

## larp community

People larp thanks for code, reviews, debugging and testing that Dekubi X inherits:

- **GPU, shaders, memory and stability:** vanya890, ZerefDragnee1l, Kal0s-design, weidana678-star, snakeed,
  erdtreefaithful, yyc160, kadiratesdev, ambrosia-works, Lakanya, smacket-dev, prikhi, SteamEngineAmur, ExzoTikStyle,
  unluckiestly, mikakod, az1111mb, HolyRoses, DriifterSelf, Logan1h, iws322112, rtho782, kirksw, talfour, Sans0001010,
  owsware, Bud-Open, Mitto
- **AMD:** Dyll-Dot, Skilletz-ttv, Spo7ty, iceboerg00, Bov3rs, Zelbrad, StormicK, MrStuffnStuff
- **Linux, SteamOS and Proton:** cadae, r32601366
- **Controls, ultrawide, UI and translations:** greedtv92, IndianStalker, Kassadd, 860776819, Logard0, Lynat1k,
  Wraithstalker90, H-Bole, Magn-coder, SheppardX, Omnicrash, compl3xity1337
- **Community moderators:** Xinsys, NotPecunia

The original larp commits, with their authors, are in the
[0.2.15 branch history](https://github.com/Dekubi/Dekubi-Ally-X/commits/dekubi-larp/0.2.15).

## VODKA 0.9.2 contributors

From VODKA's own credits (skuza-oss/vodka, GPL-3.0-or-later), whose code this release builds on:

- **VIctory**, by Marvisak and contributors, provides the original Xbox Series compatibility layer. [VIctory](https://github.com/Marvisak/VIctory).
- **XCL**, by ivall and contributors, served as a reference for title behavior. The resulting fixes were written in VIctory's code. [XCL](https://github.com/ivall/xcl).
- **[@frizzynero](https://github.com/nerofrizzy)** (GitHub nerofrizzy) contributed the ideas and implementation behind the shader cache write fallback and opt-in sun-shadow tile packing adapted from [Whiskey v0.1.1](https://github.com/nerofrizzy/Whiskey/releases/tag/v0.1.1).
- **[oVolkra](https://github.com/skuza-oss/vodka/pull/991)** corrected the layout of 3D texture mip levels across depth blocks in VODKA and [LarpCity](https://github.com/larpcity/larp/pull/4123).
- **[wh0am-i](https://github.com/skuza-oss/vodka/pull/1314)** contributed the design for retaining warm pipeline lists across configurations.
- **[borxR](https://github.com/skuza-oss/vodka/pull/1324)** contributed save read size checks.
- **[YCX81](https://github.com/skuza-oss/vodka/pull/1327)** contributed launcher diagnostics for fatal missing imports.
- **[CreativeNa](https://github.com/skuza-oss/vodka/issues/1323)** reported a compiler compatibility problem in two replacement shaders.
- **[VGLALALA](https://github.com/VGLALALA/vodka-rdna/pull/63)** identified five pixel shaders for the optional Radeon discard workaround.
- **[joshdude/PengVIn](https://git.gtahub.st/joshdude/PengVIn)** (GPL-3.0-or-later) provided the basis for Linux PCIe and Resizable BAR diagnostics, log search that ignores ANSI escape sequences, and the sharded texture layout cache.
- **[larp-more-better](https://github.com/larp-more-better/larp-more-better)** (GPL-3.0-or-later): **EmanuelErnesto** provided single-pass mip-0 detiling and direct plain-file DirectStorage reads (larp-more-better PR #219). VODKA also adapted v0.6.3's small-buffer packing, streaming category floors and graphics presets (the latter also from recompdev/tequila v0.3.0, `49973e7`). Later ports include resource cleanup, frame timing and descriptor waits from v0.8.0.
- **ZakME/larp-club-sandwich** (`bc2a7e10`, GPL-3.0-or-later) found and fixed the paint records that ray tracing resolves read past; ported from Larp More Better 0.9.0.
- **[larpalpatin/LarpCeption](https://github.com/larpalpatin/LarpCeption)** v2 (REA's `super4-gpu-only`, `35bfab6`, GPL-3.0-or-later) originated dynamic LPT scheduling with ready-phase hoisting, the lighting splits and the phase 11 scene/water/SSR split. VODKA adapted this work via **[cuddlyblanket/larp-frontier](https://git.gtahub.st/cuddlyblanket/larp-frontier)** and larp-more-better. See [Frontier's credits](https://git.gtahub.st/cuddlyblanket/larp-frontier/src/commit/2d1a38811dfb9806b04db75a51a4eaf5ba389fcc/CREDITS.md).
- **[mythical](https://git.gtahub.st/cuddlyblanket/larp-frontier/commit/96e6ddc141e05df91d8282e8d45e2327834d3d66)** wrote the screen-space reflection ray pre-pass and idle LDS read rules in larpcity/larp #4059 (GPL-3.0-or-later). VODKA adapted the rules in `whole.rs` and `idle_lds_reads.rs` via Frontier, SousaTrashBin/larp (`959b4f0`) and [VGLALALA/vodka-rdna #39](https://github.com/VGLALALA/vodka-rdna/pull/39).
- **[MrEikka/jaxe](https://git.gtahub.st/MrEikka/jaxe)** provided the XeSS frame generation port's source (`crates/jaxe-gpu/src/xefg.rs`, GPL-3.0), cube range checks via ByBogdy and half-float rounding and tests (`735b23a27d`, ported by @notgoodatstocks in #4879).
- **[ka1qux/Clancy](https://github.com/ka1qux/clancy-larp)** provided the translation manifest framework, per-profile output digests and script frame layout. **LinkoArts** contributed the entity search recovery used by the script guard.
- **[megafist-dragon](https://github.com/skuza-oss/vodka/pull/468)** contributed local shadow rules via recompdev/tequila. [Frontier credits affluentlizard](https://git.gtahub.st/cuddlyblanket/larp-frontier/commit/d46b4937e5addbca2390cfe41917d8e7376a2a9c) for its related plain-visibility shadow atlas fix. VODKA packs visibility and class together and uses the filter normalization from [Zedjones](https://github.com/skuza-oss/vodka/pull/4057).
- **[iws322112](https://github.com/larpcity/larp/pull/183)** contributed the facial animation shader adapted via lucasreis1 and vodka-rdna #51.
- **[geektechniquestudios](https://github.com/larpcity/larp/pull/2998)** developed the fog tile bounds fix, ported to VODKA by **[rinsrevenge](https://github.com/skuza-oss/vodka/pull/404)**.
- **Darner**, by TrustNo1 and contributors, provided mouse and keyboard bindings, 1:1 mouse look, map and menu hooks, and post-processing shader/hook strips (`depth_of_field`, `vignette`, `aim_vignette`, `dark_edges`, originally by way of VIda and ZiZc3's VI-Patch) ported from `v2026.12.04.01`. Darner also provided the benchmark baseline. [Darner](https://git.gtahub.st/TrustNo1/Darner).
- **larp (CNF build)** and its contributors provided the direct source base for this fork. Upstream author [roystonfernz21](https://github.com/roystonfernz21).
- **Community Enhanced larp** (`gamingwithhomie/larp`) and its contributors provided several ported correctness, stability, performance, and screen-effect toggles (save recovery, indirect-record validation, BC7 dictionary decoding, GPU buffer sync/readback, `Wait32BitValueX` mask, Chapter 1 hang fix, upload deduplication, VRAM/RT/query optimizations, and PR #591 screen-effect wiring). [gamingwithhomie/larp](https://github.com/gamingwithhomie/larp).
- **VI-Ultrawide**, by outcome, provides ultrawide and any-resolution support with a scaled HUD (v0.1.9, built in as `crates/larp-ultrawide`). [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide).
- **Universal MFG-Unlocker** (`dashdogy/MFG-Unlocker`), downloaded on demand with pinned SHA-256 verification by the launcher and `scripts/get-runtimes.ps1`, unlocks native Streamline DLSS Frame Generation on RTX 20/30/40 GPUs. [dashdogy/MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker).
- **OceanDrive**, by SpaYco and contributors (GPL-3.0), provided async depth-tested geometry / depth-only / shadow / quad-mask PSO compilation, slow PSO stall diagnostics, Series S native TAAU upscaler fallback, and automatic NVIDIA shader-heap profile setup. [OceanDrive](https://oceanport.site/SpaYco/OceanDrive).
- **Upstream `larpcity/larp`** contributors (GPL-3.0-or-later) provided dozens of ported CPU/GPU/DXR/shader/correctness improvements integrated across `v0.3.0`–`v0.4.0` (including `#930`, `#1017`, `#1092`, `#1127`, `#1140`, `#1400`, `#1403`, `#1418`, `#1432`, `#1436`, `#1437`, `#1444`, `#1447`, `#1459`, `#1465`, `#1477`, `#1526`, `#1549`, `#1585`, `#1640`, `#1679`, `#1684`, `#1700`, `#1712`, `#1713`, `#1716`, `#1717`, `#1719`, `#1735`, `#1755`, `#1769`, `#1774`, `#1818`, `#1820`, `#1837`, `#1860`, `#1864`, `#1874`, `#1965`, `#2458`, `#3096`, `#3121`, `#3145`, `#3251`, `#3531`). [larpcity/larp](https://github.com/larpcity/larp).
- **GIMZZY** (`GimzzyLarpSrcV3.0.0`, GPL-3.0-or-later) provided the audio crackling fix suite (MMCSS `"Pro Audio"` + `THREAD_PRIORITY_TIME_CRITICAL`, x86_64 MXCSR FTZ+DAZ denormal flushing, 60 ms XMA decoded-ahead lead buffer, pooled XMA/Opus buffers, non-blocking refill, 50 ms dry-hold), RAM/VRAM leak & settle-hitch cures (`drivercache` NVIDIA DXCache working-set trimmer, `sweepfree`, `cardwait`, placed-view shape ring & descriptor normalization), GPU overlap/RT improvements (`sendprep`, `placeline`, `LARP_RT_FAST_TRACE`), and `larp-shader` passes (`meshexact`, `interphigh`, `f16native`).
- **[Chris346logo/dualsense-ps5-parity](https://github.com/Chris346logo/dualsense-ps5-parity)** 1.3 (GPL-3.0-or-later) provided the DualSense haptics, controller speaker, engine haptics, rumble and trigger work.
- **twinsticks** integrated and extended it for VODKA: Bluetooth haptics, touchpad, light bar, button remapping, prompts that follow the device in use and the low-memory reservation.
- **lobomfz** documented the light bar's effect target and the haptics mix group (VIctory-xmem #273). **vingt-2/dualsense-companion** (MIT), **egormanga/SAxense** and **Nielk1's TriggerEffectGenerator** informed the Bluetooth audio and trigger formats.
- **DropItLikeItsHot** (DILIH, `RicerBoy/DropItLikeItsHot`, GPL-3.0-or-later) provided `LARP_FILLED_LEVELS` (`#764`) and `DILIH_CULL_FIRST` (`cullwatch`), ported as `cullfirst` (`LARP_CULL_FIRST`) to wait for depth-pyramid and culling pipelines.
- **MiniXS** (`Androtim/MiniXS`, GPL-3.0-or-later) and **Boxon** (`CaullenOmdahl/Boxon`, GPL-3.0-or-later) provided the `descriptor::remake` / `with_host_or_pending` fixes (`#469`/`#471`) and 64-way address-striped `watch.rs` + 4 KiB dirty tracking + 2 MiB `cold_skip` + hybrid `frame.rs` spin-sleep + dynamic MMCSS `"Games"` worker boost (`MiniXS #482`).
