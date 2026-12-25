# Credits

Dekubi X (Dekubi-Ally-X) is maintained by [Dekubi](https://github.com/Dekubi). Most of its engine is the work of the
open-source projects and people below. Each project's license still applies.
Projects without a link are no longer available on GitHub (checked 2026-12-10).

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
