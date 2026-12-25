//! The title's graphics settings the layer offers the player (the
//! settings file and the menu over the game, `larp_hle::settings`):
//! where each lies in the title's settings block, its type, the values
//! offered, and when a change reaches the picture.
//!
//! The block (0x6F8 bytes) is the one `frame_settings_mgr_apply` takes
//! and makes current: a profile part at +0x10 and the system part at
//! +0x450, whose graphics part is at +0x460, its advanced graphics part
//! at +0x4E0 and its video part at +0x628. Offsets here are of the
//! block, as read in the title's code.

/// The size of a settings block.
pub const BLOCK_SIZE: usize = 0x6F8;

/// How a field is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One byte, 0 or 1.
    Bool,
    U32,
    I32,
    F32,
}

/// What an option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A field of the title's settings block, at this offset.
    Field {
        at: usize,
        kind: Kind,
    },
    /// The render size while an upscaler of ours answers the title's, as
    /// a part of the output size (`apps/larp` `fsr_render_size`).
    UpscalerScale,
    /// The driver's low latency mode (`larp_gpu::reflex` + `larp_gpu::latewarp`):
    /// 0 off, 1 on, 2 on with boost, 3 Reflex 2 (Frame Warp), 4 Reflex 2 + boost.
    Reflex,
    /// AMD Radeon Anti-Lag 2 (`larp_gpu::antilag`): 0 off, 1 on.
    AntiLag2,
    /// What answers the title's upscaler (`larp_gpu::dlss`): 0 the
    /// title's own, 1 DLSS, 2 FSR.
    Upscaler,
    /// The upscaled picture's sharpening (`larp_gpu::sharpen`): 0 off
    /// to 1.
    Sharpening,
    /// Live exposure brightness offset in EV (`larp_gpu::planes`): -2.0 to +2.0.
    Exposure,
    HudPlacement,
    HudScale,
    /// Live window scaling filter (`DEKUBI_WINDOW_FILTER`, 0..=15).
    WindowFilter,
    /// Live smooth frame pacing (`LARP_EVEN_PACING`): 0 off, 1 on.
    EvenPacing,
    /// The phone and police radio on a DualSense's speaker: 0 off, 1 there alone, 2 on the main output too.
    ControllerSpeaker,
    /// The wanted stars on a DualSense's player lights: 0 off, 1 on.
    WantedStars,
    /// What a button of the player's pad presses in play, counted from 1: `set` is on foot,
    /// driving, a boat or an aircraft, `button` its place in the choices.
    Remap { set: u8, button: u8 },
    /// How strong a stick of the player's pad is in play: 1 as it comes.
    StickSensitivity { right: bool },
    /// The curve of a stick of the player's pad in play: 0 as it comes, 1 softer near its rest.
    StickCurve { right: bool },
    /// Milliseconds the keyboard's gas key takes to full throttle (0: at once).
    GasRamp,
    /// Missing rain in free roam brought back (`apps/larp` `rain`): 0 off, 1 on.
    RainFix,
    /// How much of the upscaler bias the title gives its textures is kept
    /// (`larp_gpu::ask_texture_sharpness`): 0 all, 1 one level less, 2 none.
    TextureSharpness,
    /// Whether the title's anisotropic samplers filter at 16x
    /// (`larp_gpu::ask_aniso16`): 0 its own level, 1 at 16x.
    AnisotropicFiltering,
    /// Live dynamic VRAM mip drop for Auto texture detail (`LARP_DYNAMIC_VRAM`): 0 off, 1 on.
    DynamicVram,
    /// The pictures frame generation makes to each of the title's frames
    /// (`larp_gpu::dlssfg`): 0 none, 1 to 5.
    FrameGeneration,
    /// What generates them (`larp_gpu::dlssfg`): 1 DLSS, 2 FSR.
    FrameGenerator,
    /// The levels below the title's choice every streamed texture is asked
    /// for (`larp_gpu::cardmem` `ask_texture_drop`): 0 to 2.
    TextureDetail,
    /// Opt-in NVAPI CPU-Visible VRAM (CVV) for NVIDIA GPUs with Resizable BAR /
    /// expanded BAR1 (> 256 MiB) when D3D12 `GPU_UPLOAD` is unavailable: 0 off, 1 on.
    NvapiCvv,
    /// The title's first-person view (`larp_hle::firstperson`): 0 off,
    /// 1 on.
    FirstPerson,
    /// One setting of the HDR tone mapping before the interface
    /// (`larp_gpu::tonemap`, hdr-larp's): `field` its dword
    /// (`larp_gpu::tonemap::Field`), the tone mapper's with -1 for off.
    HdrTonemap {
        field: u8,
    },
    /// Display language for the layer's menu, overlay and advisor
    /// (`larp_core::i18n`): index into `LANGUAGE_TAGS`, or `None` for auto.
    Language,
    /// A size, two u32 fields of the title's settings block: the width at
    /// `width_at`, the height at `height_at`. Its choices' values are
    /// [`size`]'s.
    OutputSize {
        width_at: usize,
        height_at: usize,
    },
}

impl Target {
    /// The text of what the layer does with one of its own options left
    /// at default; `None` for a field of the title's, whose default is the
    /// title's value.
    pub const fn layer_default(self) -> Option<&'static str> {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => None,
            Target::Upscaler => Some("DLSS where the card has it, else FSR"),
            Target::UpscalerScale => Some("performance"),
            Target::Sharpening => Some("off"),
            Target::Exposure => Some("0.0 EV"),
            Target::WindowFilter => Some("bilinear"),
            Target::EvenPacing => Some("off"),
            Target::GasRamp => Some("off"),
            Target::ControllerSpeaker => Some("off"),
            Target::WantedStars => Some("off"),
            Target::Remap { set: 0, .. } => Some("unchanged"),
            Target::Remap { .. } => Some("as on foot"),
            Target::StickSensitivity { .. } => Some("100%"),
            Target::StickCurve { .. } => Some("linear"),
            Target::RainFix => Some("as the launcher"),
            Target::TextureSharpness => Some("sharp"),
            Target::AnisotropicFiltering => Some("on"),
            Target::DynamicVram => Some("off"),
            Target::HudPlacement => Some("centered"),
            Target::HudScale => Some("100%"),
            Target::Reflex => Some("on"),
            Target::AntiLag2 => Some("off"),
            Target::FrameGeneration => Some("off"),
            Target::FrameGenerator => Some("DLSS where the card has it, else FSR"),
            // Auto: full, lowered by Dynamic VRAM only when that is on (an explicit choice is kept).
            Target::TextureDetail => Some("auto (full)"),
            Target::NvapiCvv => Some("off"),
            Target::HdrTonemap { field: 0 } => Some("off"),
            Target::HdrTonemap { field: 1 } => Some("display"),
            Target::HdrTonemap { .. } => Some("hdr-larp's reference"),
            Target::Language => Some("auto"),
            Target::FirstPerson => Some("off"),
        }
    }

    /// Whether it sets fields of the title's settings block (else it is one
    /// of the layer's own options).
    pub const fn in_block(self) -> bool {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => true,
            Target::UpscalerScale
            | Target::Reflex
            | Target::AntiLag2
            | Target::Upscaler
            | Target::Sharpening
            | Target::HudPlacement
            | Target::HudScale
            | Target::Exposure
            | Target::WindowFilter
            | Target::EvenPacing
            | Target::GasRamp
            | Target::ControllerSpeaker
            | Target::WantedStars
            | Target::Remap { .. }
            | Target::StickSensitivity { .. }
            | Target::StickCurve { .. }
            | Target::RainFix
            | Target::TextureSharpness
            | Target::AnisotropicFiltering
            | Target::DynamicVram
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::NvapiCvv
            | Target::HdrTonemap { .. }
            | Target::FirstPerson
            | Target::Language => false,
        }
    }
}

/// A size as one number, a [`Choice`]'s value for [`Target::OutputSize`]:
/// width x 65536 + height. Both sides are below 65536, so the number is
/// below 2^32 and an f64 holds it exactly; [`size_of`] gives the two back.
pub const fn size(width: u32, height: u32) -> f64 {
    (width as u64 * 65536 + height as u64) as f64
}

/// The width and the height of a number made by [`size`].
pub fn size_of(v: f64) -> (u32, u32) {
    let n = v as u64;
    ((n >> 16) as u32, (n & 0xFFFF) as u32)
}

/// When a changed value reaches the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// While it runs: the title does not list the field among those
    /// whose change needs a restart (`frame_settings_needs_restart_cmp`),
    /// and the change goes the way the title's own changes go (its
    /// settings manager's set, then its commit at the manager's update).
    Now,
    /// While it runs, by the title's frame reset: the title lists the
    /// field among those whose change it keeps apart
    /// (`frame_settings_needs_restart_cmp`). Its settings manager's set
    /// puts such a change into its restart-pending block and asks for a
    /// frame reset; at the next frame boundary the render thread commits
    /// the block, gives the alias pool back, runs the 48 callbacks that
    /// make the targets, pools and passes again from the current
    /// settings, and builds the pool anew (the frame reset).
    /// The change goes to the same set as one that takes
    /// effect at once.
    Reset,
    /// At the next start, for the reason given: the field's only reader
    /// runs once.
    Start(&'static str),
}

/// The page of the menu and the section of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Fields whose effect was read in the title's code, and the layer's
    /// own option.
    Picture,
    /// Fields the title reads whose effect on this host is not known.
    Untested,
}

/// One value offered: its text in the file and the menu, and the number
/// stored (as the field's kind; for one of the layer's own options, as its
/// [`Target`] says).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub text: &'static str,
    pub value: f64,
}

/// One option of the file and the menu.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// The file's key (ours, not the title's).
    pub key: &'static str,
    pub page: Page,
    pub label: &'static str,
    /// What it does, in one line.
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [Choice],
    pub when: When,
    /// An environment variable that sets the same thing and wins over
    /// the file.
    pub env: Option<&'static str>,
}

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
/// The title's quality levels (its enum table 0x146D70D18 also has
/// Custom 4 and Special 5, which are not offered).
const QUALITY: &[Choice] = &[
    c("low", 0.0),
    c("medium", 1.0),
    c("high", 2.0),
    c("ultra", 3.0),
];

const fn field(at: usize, kind: Kind) -> Target {
    Target::Field { at, kind }
}

const fn untested(
    key: &'static str,
    label: &'static str,
    about: &'static str,
    at: usize,
    kind: Kind,
    choices: &'static [Choice],
    when: When,
) -> Setting {
    Setting {
        key,
        page: Page::Untested,
        label,
        about,
        target: field(at, kind),
        choices,
        when,
        env: None,
    }
}

/// Keys of options renamed so that the file's key spells the menu's label
/// (old key, current key). A settings file with an old key still loads: the
/// line is read, and saved again, under the current key.
pub const RENAMED_KEYS: &[(&str, &str)] = &[
    ("lod_scale", "object_detail_distance"),
    ("tex_lod_scale_global", "texture_distance_all"),
    ("tex_lod_scale_mat_high", "texture_distance_high_mat"),
    ("tex_lod_scale_mat_med", "texture_distance_medium_mat"),
    ("tex_lod_scale_mat_low", "texture_distance_low_mat"),
    ("tex_lod_scale_buildings", "texture_distance_buildings"),
    ("tex_lod_scale_objects", "texture_distance_objects"),
    ("tex_lod_scale_hd", "texture_distance_hd_models"),
    ("tex_lod_scale_orphan_hd", "texture_distance_lone_hd"),
    ("tex_lod_scale_lod", "texture_distance_distant"),
    ("tex_lod_scale_slod1", "texture_distance_far_1"),
    ("tex_lod_scale_slod2", "texture_distance_far_2"),
    ("tex_lod_scale_slod3", "texture_distance_far_3"),
    ("tex_lod_scale_slod4", "texture_distance_far_4"),
    ("max_tex_upgrades_per_frame", "texture_upgrades_a_frame"),
    ("decoration_resolution_shift", "decoration_texture_shift"),
    ("manual_mip_bias", "texture_level_bias"),
    ("ped_max_texture_quality", "people_texture_limit"),
    ("ped_prop_max_texture_quality", "people_props_texture_limit"),
    ("vehicle_max_texture_quality", "vehicle_texture_limit"),
    ("weapon_max_texture_quality", "weapon_texture_limit"),
];

/// The current key of a renamed option's old key; none for any other key.
pub fn renamed_key(key: &str) -> Option<&'static str> {
    RENAMED_KEYS
        .iter()
        .find(|(old, _)| *old == key)
        .map(|&(_, new)| new)
}

const PAD_BUTTONS: &[Choice] = &[
    c("Cross / A", 1.0),
    c("Circle / B", 2.0),
    c("Square / X", 3.0),
    c("Triangle / Y", 4.0),
    c("L1 / LB", 5.0),
    c("R1 / RB", 6.0),
    c("L2 / LT", 7.0),
    c("R2 / RT", 8.0),
    c("L3 / LS", 9.0),
    c("R3 / RS", 10.0),
    c("D-Pad Up", 11.0),
    c("D-Pad Down", 12.0),
    c("D-Pad Left", 13.0),
    c("D-Pad Right", 14.0),
    c("Options / Menu", 15.0),
    c("Create / View", 16.0),
];

const fn remap(key: &'static str, label: &'static str, set: u8, button: u8) -> Setting {
    Setting {
        key,
        page: Page::Picture,
        label,
        about: if set == 0 {
            "What this controller button presses in play; menus keep it as it is. The button prompts still show the game's own."
        } else {
            "What this controller button presses in this seat. Until one of its buttons is changed, the seat follows On foot; after that, the unchanged ones are themselves."
        },
        target: Target::Remap { set, button },
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    }
}

const STICK_SCALES: &[Choice] = &[
    c("25%", 0.25),
    c("50%", 0.50),
    c("60%", 0.60),
    c("70%", 0.70),
    c("80%", 0.80),
    c("90%", 0.90),
    c("100%", 1.0),
    c("110%", 1.10),
    c("120%", 1.20),
    c("130%", 1.30),
    c("140%", 1.40),
    c("150%", 1.50),
    c("200%", 2.0),
];

/// Every option, in the order of the file and the menu. Left out of the
/// title's graphics, advanced graphics and video parts: what the layer's
/// presentation decides on this host (adapter and output, the other
/// resolutions, refresh rate, the window, triple buffering) and the HDR
/// fields (the layer's swap chain is not an HDR one).
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "language",
        page: Page::Picture,
        label: "Language",
        about: "Display language for the menu, performance overlay and advisor. Takes effect immediately.",
        target: Target::Language,
        choices: &[
            c("en", 0.0),
            c("de", 1.0),
            c("fr", 2.0),
            c("pl", 3.0),
            c("tr", 4.0),
            c("zh-CN", 5.0),
            c("zh-TW", 6.0),
            c("es", 7.0),
            c("pt-BR", 8.0),
            c("ru", 9.0),
            c("it", 10.0),
        ],
        when: When::Now,
        env: Some("LARP_LANGUAGE"),
    },
    Setting {
        key: "resolution",
        page: Page::Picture,
        label: "Resolution",
        about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).",
        // video.resolutionFullscreen: frame_settings_fill_device_cfg copies
        // it into the device config and takes the mode of that size from
        // the title's own fixed list (these five sizes; one not in it
        // becomes a listed one there, while the frame resets take the
        // setting as it is). rdev_init makes the window and the back
        // buffers at the config's size, once; nothing makes the back
        // buffers again for a changed size.
        target: Target::OutputSize {
            width_at: 0x654,
            height_at: 0x658,
        },
        choices: &[
            c("3840x2160", size(3840, 2160)),
            c("5120x1440", size(5120, 1440)),
            c("3440x1440", size(3440, 1440)),
            c("2560x1440", size(2560, 1440)),
            c("1920x1080", size(1920, 1080)),
            c("1664x936", size(1664, 936)),
            c("1280x720", size(1280, 720)),
        ],
        when: When::Start(
            "the title makes its window and back buffers at this size once, at start",
        ),
        env: Some("LARP_RESOLUTION"),
    },
    Setting {
        key: "frame_rate",
        page: Page::Picture,
        label: "Frame-rate cap",
        about: "Frames a second the title aims for: the frame interval it asks for and the least step of its game clock.",
        // video.frameRateLimit: frame_settings_apply_display_q makes the
        // target interval and the game timer's least step from it at
        // every apply.
        target: field(0x660, Kind::U32),
        choices: &[c("30", 30.0), c("40", 40.0), c("60", 60.0)],
        when: When::Now,
        env: Some("LARP_FRAME_RATE"),
    },
    Setting {
        key: "upscaler",
        page: Page::Picture,
        label: "Upscaler",
        about: "What upscales the picture: NVIDIA DLSS, AMD FSR (FSR 4 on the AMD cards that have it, else FSR 3.1), DittoSR, DLSS Ray Reconstruction (dlss-rr), Intel XeSS (xess, runs on any SM 6.4+ GPU), or Dekubi temporal (dekubi-temporal, built-in HLSL compute, runs on any D3D12 GPU).",
        target: Target::Upscaler,
        choices: &[
            c("off", 0.0),
            c("dlss", 1.0),
            c("fsr", 2.0),
            c("dittosr", 3.0),
            c("dlss-rr", 4.0),
            c("xess", 5.0),
            c("dekubi-temporal", 6.0),
        ],
        when: When::Reset,
        env: Some("LARP_UPSCALER"),
    },
    Setting {
        key: "upscaler_mode",
        page: Page::Picture,
        label: "Upscaler mode",
        about: "Render size while DLSS, FSR or DittoSR upscales, each side as a part of the output's: native 1 (anti-aliasing alone), ultra quality 0.77, quality 0.667, balanced 0.58, performance 0.5, ultra performance 0.333, to the nearest multiple of 16 pixels.",
        target: Target::UpscalerScale,
        choices: &[
            c("native", 1.0),
            c("ultra quality", 0.77),
            c("quality", 2.0 / 3.0),
            c("balanced", 0.58),
            c("performance", 0.5),
            c("ultra performance", 1.0 / 3.0),
        ],
        when: When::Reset,
        env: Some("LARP_UPSCALER_SCALE"),
    },
    Setting {
        key: "upscaler_sharpening",
        page: Page::Picture,
        label: "Upscaler sharpening",
        about: "Sharpening of the upscaled picture: FSR's own under FSR, NVIDIA Image Scaling's under DLSS, none with the title's own upscaler. DittoSR sharpens by its own dittosr.ini (sharpness). The title's own sharpening never runs with an upscaler.",
        target: Target::Sharpening,
        choices: &[
            c("off", 0.0),
            c("0.1", 0.1),
            c("0.2", 0.2),
            c("0.3", 0.3),
            c("0.4", 0.4),
            c("0.5", 0.5),
            c("0.6", 0.6),
            c("0.7", 0.7),
            c("0.8", 0.8),
            c("0.9", 0.9),
            c("1", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_SHARPENING"),
    },
    Setting {
        key: "hud_placement",
        page: Page::Picture,
        label: "HUD placement",
        about: "Experimental radar placement on native ultrawide output.",
        target: Target::HudPlacement,
        choices: &[c("centered", 0.0), c("screen edges", 1.0)],
        when: When::Now,
        env: Some("LARP_HUD_PLACEMENT"),
    },
    Setting {
        key: "hud_scale",
        page: Page::Picture,
        label: "HUD scale",
        about: "Experimental radar size, anchored at the bottom left.",
        target: Target::HudScale,
        choices: &[
            c("50%", 0.5),
            c("75%", 0.75),
            c("100%", 1.0),
            c("125%", 1.25),
            c("150%", 1.5),
        ],
        when: When::Now,
        env: Some("LARP_HUD_SCALE"),
    },
    Setting {
        key: "exposure",
        page: Page::Picture,
        label: "Exposure (EV)",
        about: "Live brightness offset in EV for the finished picture (-2.0 to +2.0 EV). Works immediately without restarting.",
        target: Target::Exposure,
        choices: &[
            c("-2.0", -2.0),
            c("-1.5", -1.5),
            c("-1.0", -1.0),
            c("-0.75", -0.75),
            c("-0.5", -0.5),
            c("-0.25", -0.25),
            c("0.0", 0.0),
            c("+0.25", 0.25),
            c("+0.5", 0.5),
            c("+0.75", 0.75),
            c("+1.0", 1.0),
            c("+1.5", 1.5),
            c("+2.0", 2.0),
        ],
        when: When::Now,
        env: Some("LARP_EXPOSURE"),
    },
    Setting {
        key: "window_filter",
        page: Page::Picture,
        label: "Window filter",
        about: "Scaling and sharpening filter applied when presenting to the window (live, no restart). Bilinear (default) keeps the zero-copy fast path at native resolution.",
        target: Target::WindowFilter,
        choices: &[
            c("bilinear", 0.0),
            c("nearest", 1.0),
            c("bicubic", 2.0),
            c("gaussian", 3.0),
            c("scalefx", 4.0),
            c("fsr1", 5.0),
            c("lanczos", 6.0),
            c("spline1", 7.0),
            c("area", 8.0),
            c("mmpx", 9.0),
            c("rcas", 10.0),
            c("cas", 11.0),
            c("hermite", 12.0),
            c("xbrz", 13.0),
            c("jinc", 14.0),
            c("dekubi-spatial", 15.0),
        ],
        when: When::Now,
        env: Some("DEKUBI_WINDOW_FILTER"),
    },
    Setting {
        key: "frame_generation",
        page: Page::Picture,
        label: "Frame generation",
        about: "Pictures generated between the title's frames: one to five to each (2x to 6x; FSR and DittoSR make one). Needs DLSS, FSR or DittoSR upscaling.",
        target: Target::FrameGeneration,
        choices: &[
            c("off", 0.0),
            c("2x", 1.0),
            c("3x", 2.0),
            c("4x", 3.0),
            c("5x", 4.0),
            c("6x", 5.0),
        ],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATION"),
    },
    Setting {
        key: "frame_generator",
        page: Page::Picture,
        label: "Frame generator",
        about: "What generates the pictures between the title's frames: NVIDIA DLSS frame generation, AMD FSR's, MVFG, the layer's own (any card, up to 6x), or DittoSR's (its ini's frame_gen=1). Each works with each upscaler.",
        target: Target::FrameGenerator,
        choices: &[
            c("dlss", 1.0),
            c("fsr", 2.0),
            c("mvfg", 3.0),
            c("ditto", 4.0),
        ],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATOR"),
    },
    Setting {
        key: "even_pacing",
        page: Page::Picture,
        label: "Smooth frame pacing",
        about: "Space frames at least one interval apart instead of catching up early after a late frame. Reduces judder with frame generation (live, no restart).",
        target: Target::EvenPacing,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_EVEN_PACING"),
    },
    Setting {
        key: "controller_speaker",
        page: Page::Picture,
        label: "Controller speaker",
        about: "Plays the phone, voices on it and the police radio on a DualSense's speaker, as on the PS5. Only with the pad on a USB cable, DualSense vibration on and no headphones in the pad. Some scripted calls stay on the normal output. Not tried on a real pad yet.",
        target: Target::ControllerSpeaker,
        choices: &[c("off", 0.0), c("controller only", 1.0), c("both outputs", 2.0)],
        when: When::Start("the title's sound is hooked for it once, at start"),
        env: Some("LARP_DS_SPEAKER"),
    },
    Setting {
        key: "controller_wanted_stars",
        page: Page::Picture,
        label: "Wanted stars on the pad",
        about: "The five player lights of a DualSense show your wanted stars: none lit without stars, all five blinking at six (live, no restart).",
        target: Target::WantedStars,
        choices: SWITCH,
        when: When::Now,
        env: None,
    },
    remap("controller_remap_cross", "On foot: Cross / A", 0, 0),
    remap("controller_remap_circle", "On foot: Circle / B", 0, 1),
    remap("controller_remap_square", "On foot: Square / X", 0, 2),
    remap("controller_remap_triangle", "On foot: Triangle / Y", 0, 3),
    remap("controller_remap_l1", "On foot: L1 / LB", 0, 4),
    remap("controller_remap_r1", "On foot: R1 / RB", 0, 5),
    remap("controller_remap_l2", "On foot: L2 / LT", 0, 6),
    remap("controller_remap_r2", "On foot: R2 / RT", 0, 7),
    remap("controller_remap_l3", "On foot: L3 / LS", 0, 8),
    remap("controller_remap_r3", "On foot: R3 / RS", 0, 9),
    remap("controller_remap_up", "On foot: D-Pad Up", 0, 10),
    remap("controller_remap_down", "On foot: D-Pad Down", 0, 11),
    remap("controller_remap_left", "On foot: D-Pad Left", 0, 12),
    remap("controller_remap_right", "On foot: D-Pad Right", 0, 13),
    remap("controller_remap_options", "On foot: Options / Menu", 0, 14),
    remap("controller_remap_view", "On foot: Create / View", 0, 15),
    remap("controller_remap_drive_cross", "Driving: Cross / A", 1, 0),
    remap("controller_remap_drive_circle", "Driving: Circle / B", 1, 1),
    remap("controller_remap_drive_square", "Driving: Square / X", 1, 2),
    remap("controller_remap_drive_triangle", "Driving: Triangle / Y", 1, 3),
    remap("controller_remap_drive_l1", "Driving: L1 / LB", 1, 4),
    remap("controller_remap_drive_r1", "Driving: R1 / RB", 1, 5),
    remap("controller_remap_drive_l2", "Driving: L2 / LT", 1, 6),
    remap("controller_remap_drive_r2", "Driving: R2 / RT", 1, 7),
    remap("controller_remap_drive_l3", "Driving: L3 / LS", 1, 8),
    remap("controller_remap_drive_r3", "Driving: R3 / RS", 1, 9),
    remap("controller_remap_drive_up", "Driving: D-Pad Up", 1, 10),
    remap("controller_remap_drive_down", "Driving: D-Pad Down", 1, 11),
    remap("controller_remap_drive_left", "Driving: D-Pad Left", 1, 12),
    remap("controller_remap_drive_right", "Driving: D-Pad Right", 1, 13),
    remap("controller_remap_drive_options", "Driving: Options / Menu", 1, 14),
    remap("controller_remap_drive_view", "Driving: Create / View", 1, 15),
    remap("controller_remap_boat_cross", "Boat: Cross / A", 2, 0),
    remap("controller_remap_boat_circle", "Boat: Circle / B", 2, 1),
    remap("controller_remap_boat_square", "Boat: Square / X", 2, 2),
    remap("controller_remap_boat_triangle", "Boat: Triangle / Y", 2, 3),
    remap("controller_remap_boat_l1", "Boat: L1 / LB", 2, 4),
    remap("controller_remap_boat_r1", "Boat: R1 / RB", 2, 5),
    remap("controller_remap_boat_l2", "Boat: L2 / LT", 2, 6),
    remap("controller_remap_boat_r2", "Boat: R2 / RT", 2, 7),
    remap("controller_remap_boat_l3", "Boat: L3 / LS", 2, 8),
    remap("controller_remap_boat_r3", "Boat: R3 / RS", 2, 9),
    remap("controller_remap_boat_up", "Boat: D-Pad Up", 2, 10),
    remap("controller_remap_boat_down", "Boat: D-Pad Down", 2, 11),
    remap("controller_remap_boat_left", "Boat: D-Pad Left", 2, 12),
    remap("controller_remap_boat_right", "Boat: D-Pad Right", 2, 13),
    remap("controller_remap_boat_options", "Boat: Options / Menu", 2, 14),
    remap("controller_remap_boat_view", "Boat: Create / View", 2, 15),
    remap("controller_remap_fly_cross", "Aircraft: Cross / A", 3, 0),
    remap("controller_remap_fly_circle", "Aircraft: Circle / B", 3, 1),
    remap("controller_remap_fly_square", "Aircraft: Square / X", 3, 2),
    remap("controller_remap_fly_triangle", "Aircraft: Triangle / Y", 3, 3),
    remap("controller_remap_fly_l1", "Aircraft: L1 / LB", 3, 4),
    remap("controller_remap_fly_r1", "Aircraft: R1 / RB", 3, 5),
    remap("controller_remap_fly_l2", "Aircraft: L2 / LT", 3, 6),
    remap("controller_remap_fly_r2", "Aircraft: R2 / RT", 3, 7),
    remap("controller_remap_fly_l3", "Aircraft: L3 / LS", 3, 8),
    remap("controller_remap_fly_r3", "Aircraft: R3 / RS", 3, 9),
    remap("controller_remap_fly_up", "Aircraft: D-Pad Up", 3, 10),
    remap("controller_remap_fly_down", "Aircraft: D-Pad Down", 3, 11),
    remap("controller_remap_fly_left", "Aircraft: D-Pad Left", 3, 12),
    remap("controller_remap_fly_right", "Aircraft: D-Pad Right", 3, 13),
    remap("controller_remap_fly_options", "Aircraft: Options / Menu", 3, 14),
    remap("controller_remap_fly_view", "Aircraft: Create / View", 3, 15),
    Setting {
        key: "left_stick_sensitivity",
        page: Page::Picture,
        label: "Left stick sensitivity",
        about: "Controller only, in play. Below 100%, a full push moves and steers less.",
        target: Target::StickSensitivity { right: false },
        choices: STICK_SCALES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "left_stick_curve",
        page: Page::Picture,
        label: "Left stick curve",
        about: "Controller only, in play. Quadratic softens small moves and keeps the full push.",
        target: Target::StickCurve { right: false },
        choices: &[c("linear", 0.0), c("quadratic", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "right_stick_sensitivity",
        page: Page::Picture,
        label: "Right stick sensitivity",
        about: "Controller only, in play. Below 100%, a full push turns the camera more slowly.",
        target: Target::StickSensitivity { right: true },
        choices: STICK_SCALES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "right_stick_curve",
        page: Page::Picture,
        label: "Right stick curve",
        about: "Controller only, in play. Quadratic softens small moves and keeps the full push.",
        target: Target::StickCurve { right: true },
        choices: &[c("linear", 0.0), c("quadratic", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "gas_ramp",
        page: Page::Picture,
        label: "Keyboard gas ramp",
        about: "How long the gas key takes to full throttle in cars and boats; a short press stays light. Needs Keyboard driving.",
        target: Target::GasRamp,
        choices: &[
            c("off", 0.0),
            c("0.3 s", 300.0),
            c("0.5 s", 500.0),
            c("0.7 s", 700.0),
            c("1 s", 1000.0),
            c("1.5 s", 1500.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "rain_fix",
        page: Page::Picture,
        label: "Rain fix",
        about: "Brings back missing rain in free roam (live, no restart). Missions and cutscenes keep their own weather.",
        target: Target::RainFix,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        // `LARP_RAIN_FIX` is only the default (the launcher's box): it does not lock this row.
        env: None,
    },
    Setting {
        key: "reflex",
        page: Page::Picture,
        label: "NVIDIA Reflex",
        about: "The driver starts each frame's game tick as late as the card can take the frame, so input shows sooner. Boost also holds the card at its highest clock. Reflex 2 adds Frame Warp (requires user-supplied nvngx_latewarp.dll in dlss\\; paused while frame generation runs). NVIDIA cards.",
        target: Target::Reflex,
        choices: &[
            c("off", 0.0),
            c("on", 1.0),
            c("boost", 2.0),
            c("reflex 2", 3.0),
            c("reflex 2 + boost", 4.0),
        ],
        when: When::Now,
        env: Some("LARP_REFLEX"),
    },
    Setting {
        key: "antilag2",
        page: Page::Picture,
        label: "AMD Anti-Lag 2",
        about: "The driver starts each frame's game tick as late as the card can take the frame, so what the pad does shows sooner. AMD cards. Off by itself while frame generation runs.",
        target: Target::AntiLag2,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_ANTILAG2"),
    },
    Setting {
        key: "texture_detail",
        page: Page::Picture,
        label: "Texture detail",
        about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the panel, F9).",
        target: Target::TextureDetail,
        choices: &[
            c("full", 0.0),
            c("1 level down", 1.0),
            c("2 levels down", 2.0),
        ],
        when: When::Now,
        env: Some("LARP_TEXTURE_DETAIL"),
    },
    Setting {
        key: "texture_sharpness",
        page: Page::Picture,
        label: "Texture sharpness",
        about: "Sharp keeps fine texture detail when upscaling, as the title asks. Soft is one level softer, for grating or fabric that shimmers. Off looks blurry.",
        target: Target::TextureSharpness,
        choices: &[c("sharp", 0.0), c("soft", 1.0), c("off", 2.0)],
        when: When::Start("the title's samplers are made with it once, at start"),
        env: Some("LARP_SECONDARY_MIP_BIAS"),
    },
    Setting {
        key: "anisotropic_filtering",
        page: Page::Picture,
        label: "16x anisotropic filtering",
        about: "Keeps roads, floors and walls sharp when seen at a low angle. Off uses the title's own, lower levels. A change prepares some pipelines again.",
        target: Target::AnisotropicFiltering,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Start("the title's samplers and pipelines are made with it"),
        env: Some("LARP_ANISO_16"),
    },
    Setting {
        key: "dynamic_vram",
        page: Page::Picture,
        label: "Dynamic VRAM (Auto mip drop)",
        about: "When Texture detail is Auto, temporarily drops 1–2 streamed mip levels if VRAM stays >= 95% of budget and restores them below 82%. Never overrides an explicit Texture detail choice (live).",
        target: Target::DynamicVram,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_DYNAMIC_VRAM"),
    },
    Setting {
        key: "nvapi_cvv",
        page: Page::Picture,
        label: "NVAPI CPU-Visible VRAM (CVV)",
        about: "Opt-in NVIDIA NVAPI CPU-visible VRAM for NVIDIA GPUs with Resizable BAR / expanded BAR1 (> 256 MiB) when D3D12 GPU_UPLOAD is unavailable (e.g. RTX 20 Turing or Windows 10 / pre-24H2 RTX 30/40/50). Off by default; takes effect on next start.",
        target: Target::NvapiCvv,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Start("host GPU upload buffers are chosen once at device startup"),
        env: Some("LARP_CVV"),
    },
    Setting {
        key: "hdr_tonemap",
        page: Page::Picture,
        label: "HDR tone mapper",
        about: "Tone mapping and grading of the game's HDR scene before its HUD (hdr-larp's, after RenoDX; built in). RenoDRT is the reference; game keeps the game's own curve with the grading below; off leaves the game's picture untouched. Only with HDR on (LARP_HDR=1), and only where a tone mapper was chosen at the start (its shaders are read then); the rows below change at once. While on, the RenoDX final-picture pass is skipped.",
        target: Target::HdrTonemap { field: 0 },
        choices: &[
            c("off", -1.0),
            c("game", 0.0),
            c("renodrt", 1.0),
            c("aces", 2.0),
            c("dice", 3.0),
            c("reinhard", 4.0),
        ],
        when: When::Now,
        env: Some("LARP_HDR_TONEMAP"),
    },
    Setting {
        key: "hdr_peak_nits",
        page: Page::Picture,
        label: "HDR tone mapper peak",
        about: "The brightest the tone mapper lets highlights go, in nits; display: what Windows reports for the monitor (or LARP_HDR_MAX_NITS). Run Windows HDR Calibration for it to be right.",
        target: Target::HdrTonemap { field: 1 },
        choices: &[
            c("display", 0.0),
            c("400", 400.0),
            c("600", 600.0),
            c("800", 800.0),
            c("1000", 1000.0),
            c("1500", 1500.0),
            c("2000", 2000.0),
            c("4000", 4000.0),
        ],
        when: When::Now,
        env: Some("LARP_HDR_PEAK_NITS"),
    },
    Setting {
        key: "hdr_game_nits",
        page: Page::Picture,
        label: "HDR scene paper white",
        about: "How bright the scene's white is, in nits (203 the reference). The HUD's own is LARP_HDR_PAPER_WHITE.",
        target: Target::HdrTonemap { field: 2 },
        choices: &[
            c("150", 150.0),
            c("175", 175.0),
            c("203", 203.0),
            c("250", 250.0),
            c("300", 300.0),
        ],
        when: When::Now,
        env: Some("LARP_HDR_GAME_NITS"),
    },
    Setting {
        key: "hdr_black_floor",
        page: Page::Picture,
        label: "HDR black floor",
        about: "Lowers raised blacks toward true black without crushing shadows (OLEDs: 0.05 to 0.2).",
        target: Target::HdrTonemap { field: 11 },
        choices: &[
            c("0", 0.0),
            c("0.05", 0.05),
            c("0.1", 0.1),
            c("0.15", 0.15),
            c("0.2", 0.2),
            c("0.3", 0.3),
        ],
        when: When::Now,
        env: Some("LARP_HDR_FLARE"),
    },
    Setting {
        key: "hdr_highlights",
        page: Page::Picture,
        label: "HDR highlights",
        about: "Highlight gain (1 neutral).",
        target: Target::HdrTonemap { field: 5 },
        choices: &[
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("0.9", 0.9),
            c("1", 1.0),
            c("1.1", 1.1),
            c("1.25", 1.25),
            c("1.5", 1.5),
        ],
        when: When::Now,
        env: Some("LARP_HDR_HIGHLIGHTS"),
    },
    Setting {
        key: "hdr_shadows",
        page: Page::Picture,
        label: "HDR shadows",
        about: "Shadow lift or depth (1 neutral).",
        target: Target::HdrTonemap { field: 6 },
        choices: &[
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("0.9", 0.9),
            c("1", 1.0),
            c("1.1", 1.1),
            c("1.25", 1.25),
            c("1.5", 1.5),
        ],
        when: When::Now,
        env: Some("LARP_HDR_SHADOWS"),
    },
    Setting {
        key: "hdr_contrast",
        page: Page::Picture,
        label: "HDR contrast",
        about: "Contrast around mid grey (1 neutral).",
        target: Target::HdrTonemap { field: 7 },
        choices: &[
            c("0.75", 0.75),
            c("0.9", 0.9),
            c("1", 1.0),
            c("1.1", 1.1),
            c("1.25", 1.25),
        ],
        when: When::Now,
        env: Some("LARP_HDR_CONTRAST"),
    },
    Setting {
        key: "hdr_saturation",
        page: Page::Picture,
        label: "HDR saturation",
        about: "Global saturation (1 neutral).",
        target: Target::HdrTonemap { field: 8 },
        choices: &[
            c("0.75", 0.75),
            c("0.9", 0.9),
            c("1", 1.0),
            c("1.1", 1.1),
            c("1.25", 1.25),
        ],
        when: When::Now,
        env: Some("LARP_HDR_SATURATION"),
    },
    Setting {
        key: "hdr_vignette",
        page: Page::Picture,
        label: "HDR vignette",
        about: "The game's vignette in the tone mapped picture: 0 removed (hdr-larp's reference), 1 as the game draws it.",
        target: Target::HdrTonemap { field: 14 },
        choices: &[
            c("0", 0.0),
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_HDR_VIGNETTE"),
    },
    Setting {
        key: "first_person",
        page: Page::Picture,
        label: "First-person view",
        about: "The view from the character's eyes, on foot and driving (the title has it, no control of its reaches it). F7 switches it too. Game build 1.0.2.1 only.",
        target: Target::FirstPerson,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_FIRST_PERSON"),
    },
    Setting {
        key: "scaling_mode",
        page: Page::Picture,
        label: "Render scale (title's)",
        about: "The title's own render size as a part of the output size; while DLSS or FSR upscales its size is used instead.",
        // advancedGraphics.scalingMode: frame_render_ratio_by_mode_q.
        target: field(0x594, Kind::I32),
        choices: &[
            c("1/1", 0.0),
            c("1/2", 1.0),
            c("2/3", 2.0),
            c("3/4", 3.0),
            c("4/5", 4.0),
            c("5/6", 5.0),
            c("7/8", 6.0),
            c("9/10", 7.0),
            c("11/12", 8.0),
            c("14/15", 9.0),
            c("29/30", 10.0),
        ],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "taa",
        page: Page::Picture,
        label: "Temporal anti-aliasing",
        about: "The title's temporal anti-aliasing: 0 turns it off, above 0 on. Under DLSS, FSR and DittoSR the title already runs its FidelityFX path instead of its own TAA2 pass, so leave it at default (the title's own value).",
        // graphics.taa: frame_settings_apply_sharpen_taa_fsr (> 0, == 1).
        target: field(0x4CC, Kind::I32),
        choices: &[c("0", 0.0), c("1", 1.0), c("2", 2.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur",
        page: Page::Picture,
        label: "Motion blur",
        about: "The title's motion blur.",
        // advancedGraphics.motionBlur: frame_settings_apply_motion_blur.
        target: field(0x56C, Kind::Bool),
        choices: SWITCH,
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur_limit",
        page: Page::Picture,
        label: "Motion blur limit",
        about: "Longest blur, the limit of the motion blur's length (the title's default is 16).",
        // advancedGraphics.motionBlurLimit: read every frame by
        // frame_settings_apply_motion_blur.
        target: field(0x570, Kind::F32),
        choices: &[
            c("4", 4.0),
            c("8", 8.0),
            c("12", 12.0),
            c("16", 16.0),
            c("24", 24.0),
            c("32", 32.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "motion_blur_scale",
        page: Page::Picture,
        label: "Motion blur scale",
        about: "Strength of the motion blur, a factor on its length (the title's default is 1).",
        target: field(0x574, Kind::F32),
        choices: &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "gamma",
        page: Page::Picture,
        label: "Gamma",
        about: "The picture's gamma, 2.4 at the title's default of 15 (gamma x 0.0533 + 1.6).",
        // graphics.gamma: frame_render_settings_init_q at the renderer's
        // start, and frame_settings_listener_gamma_q, a listener of the
        // settings manager's, at every apply that changes it.
        target: field(0x490, Kind::U32),
        choices: &[
            c("0", 0.0),
            c("1", 1.0),
            c("2", 2.0),
            c("3", 3.0),
            c("4", 4.0),
            c("5", 5.0),
            c("6", 6.0),
            c("7", 7.0),
            c("8", 8.0),
            c("9", 9.0),
            c("10", 10.0),
            c("11", 11.0),
            c("12", 12.0),
            c("13", 13.0),
            c("14", 14.0),
            c("15", 15.0),
            c("16", 16.0),
            c("17", 17.0),
            c("18", 18.0),
            c("19", 19.0),
            c("20", 20.0),
            c("21", 21.0),
            c("22", 22.0),
            c("23", 23.0),
            c("24", 24.0),
            c("25", 25.0),
            c("26", 26.0),
            c("27", 27.0),
            c("28", 28.0),
            c("29", 29.0),
            c("30", 30.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "sync_interval",
        page: Page::Picture,
        label: "Sync interval",
        about: "Display refreshes a frame; it sets the frame rate only while the frame-rate cap is 0.",
        // video.vSync: frame_settings_target_fps.
        target: field(0x664, Kind::U32),
        choices: &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)],
        when: When::Reset,
        env: None,
    },
    untested(
        "desired_fps",
        "Desired frame rate",
        "A frame rate the title keeps beside the cap; no reader of it was found.",
        0x49c,
        Kind::U32,
        &[c("30", 30.0), c("40", 40.0), c("60", 60.0)],
        When::Now,
    ),
    untested(
        "directional_shadow_quality",
        "Sun shadow quality",
        "Quality of the sun's shadows.",
        0x4a0,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "global_illumination_quality",
        "Global illumination quality",
        "Quality of the global illumination.",
        0x4a8,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "graphics_quality_preset",
        "Graphics quality preset",
        "The title's graphics preset number; no reader of it was found.",
        0x4ac,
        Kind::F32,
        &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)],
        When::Now,
    ),
    untested(
        "lighting_quality",
        "Lighting quality",
        "Quality of the lighting.",
        0x4b4,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "local_shadow_quality",
        "Local shadow quality",
        "Quality of the shadows of local lights.",
        0x4b8,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "mirror_quality",
        "Mirror quality",
        "Quality of mirror reflections.",
        0x4bc,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "particle_quality",
        "Particle quality",
        "Quality of particles.",
        0x4c0,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "reflection_quality",
        "Reflection quality",
        "Quality of reflections.",
        0x4c4,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "subsurface_scatter_quality",
        "Subsurface scattering",
        "Quality of subsurface scattering (skin and the like).",
        0x4c8,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "tessellation",
        "Tessellation",
        "Tessellation level.",
        0x4d0,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "texture_quality",
        "Texture quality",
        "Texture quality; no reader of it was found.",
        0x4d4,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "volumetrics_quality",
        "Volumetrics quality",
        "Quality of volumetric effects (fog, light shafts).",
        0x4d8,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "water_quality",
        "Water quality",
        "Quality of water.",
        0x4dc,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "async_compute_enabled",
        "Asynchronous compute",
        "Lets the title run work on its asynchronous compute queue.",
        0x4f0,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "alpha_transmission",
        "Light through thin surfaces",
        "Quality of light through thin surfaces (leaves, cloth).",
        0x4f4,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "bvh_quality",
        "Ray-tracing structure quality",
        "Quality of the ray-tracing structures.",
        0x4f8,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "damage_models_enabled",
        "Damage models",
        "Damage models of vehicles and objects.",
        0x4fc,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "decal_quality",
        "Decal quality",
        "Quality of decals.",
        0x500,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "decoration_texture_shift",
        "Decoration texture shift",
        "Resolution of decoration textures, as a power-of-two shift down.",
        0x504,
        Kind::I32,
        &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)],
        When::Reset,
    ),
    untested(
        "deepsurface_quality",
        "Deep surface quality",
        "Quality of deep surfaces (snow, mud, sand that deforms).",
        0x508,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "directional_screen_space_shadow_quality",
        "Sun screen-space shadows",
        "Quality of the sun's screen-space shadows.",
        0x50c,
        Kind::F32,
        &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)],
        When::Now,
    ),
    untested(
        "fur_display_quality",
        "Fur display quality",
        "Quality of fur.",
        0x514,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "grass_lod",
        "Grass detail distance",
        "Distance scale of grass detail.",
        0x518,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "hair_gpu_memory_budget",
        "Hair memory budget",
        "Memory budget of hair on the card.",
        0x51c,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "hair_simulation_quality",
        "Hair simulation quality",
        "Quality of the hair simulation.",
        0x520,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "object_detail_distance",
        "Object detail distance",
        "Distance scale of object detail.",
        0x524,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_all",
        "Texture distance, all",
        "Texture detail distance scale, all textures.",
        0x528,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_high_mat",
        "Texture distance, high mat.",
        "Texture detail distance scale, high-detail materials.",
        0x52c,
        Kind::F32,
        &[
            c("0.0625", 0.0625),
            c("0.125", 0.125),
            c("0.1875", 0.1875),
            c("0.25", 0.25),
            c("0.375", 0.375),
            c("0.5", 0.5),
            c("1", 1.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_medium_mat",
        "Texture distance, medium mat.",
        "Texture detail distance scale, medium-detail materials.",
        0x530,
        Kind::F32,
        &[
            c("0.125", 0.125),
            c("0.25", 0.25),
            c("0.375", 0.375),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("2", 2.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_low_mat",
        "Texture distance, low mat.",
        "Texture detail distance scale, low-detail materials.",
        0x534,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_buildings",
        "Texture distance, buildings",
        "Texture detail distance scale, buildings.",
        0x538,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_objects",
        "Texture distance, objects",
        "Texture detail distance scale, objects.",
        0x53c,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_hd_models",
        "Texture distance, HD models",
        "Texture detail distance scale, high-detail models.",
        0x540,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_lone_hd",
        "Texture distance, lone HD",
        "Texture detail distance scale, high-detail models without a parent.",
        0x544,
        Kind::F32,
        &[
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_distant",
        "Texture distance, distant",
        "Texture detail distance scale, distant models.",
        0x548,
        Kind::F32,
        &[
            c("0.5", 0.5),
            c("1", 1.0),
            c("1.5", 1.5),
            c("2", 2.0),
            c("3", 3.0),
            c("4", 4.0),
            c("8", 8.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_far_1",
        "Texture distance, far 1",
        "Texture detail distance scale, far models, level 1.",
        0x54c,
        Kind::F32,
        &[
            c("1", 1.0),
            c("2", 2.0),
            c("3", 3.0),
            c("4", 4.0),
            c("6", 6.0),
            c("8", 8.0),
            c("16", 16.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_far_2",
        "Texture distance, far 2",
        "Texture detail distance scale, far models, level 2.",
        0x550,
        Kind::F32,
        &[
            c("2", 2.0),
            c("4", 4.0),
            c("6", 6.0),
            c("8", 8.0),
            c("12", 12.0),
            c("16", 16.0),
            c("32", 32.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_far_3",
        "Texture distance, far 3",
        "Texture detail distance scale, far models, level 3.",
        0x554,
        Kind::F32,
        &[
            c("4", 4.0),
            c("8", 8.0),
            c("12", 12.0),
            c("16", 16.0),
            c("24", 24.0),
            c("32", 32.0),
            c("64", 64.0),
        ],
        When::Now,
    ),
    untested(
        "texture_distance_far_4",
        "Texture distance, far 4",
        "Texture detail distance scale, far models, level 4.",
        0x558,
        Kind::F32,
        &[
            c("8", 8.0),
            c("16", 16.0),
            c("24", 24.0),
            c("32", 32.0),
            c("48", 48.0),
            c("64", 64.0),
            c("128", 128.0),
        ],
        When::Now,
    ),
    untested(
        "small_cull_threshold",
        "Small object cull size",
        "Size under which small objects are not drawn.",
        0x55c,
        Kind::F32,
        &[
            c("0", 0.0),
            c("0.5", 0.5),
            c("1", 1.0),
            c("2", 2.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "texture_upgrades_a_frame",
        "Texture upgrades a frame",
        "Texture detail upgrades the streamer makes a frame at most.",
        0x560,
        Kind::I32,
        &[
            c("1", 1.0),
            c("2", 2.0),
            c("5", 5.0),
            c("10", 10.0),
            c("20", 20.0),
            c("40", 40.0),
        ],
        When::Now,
    ),
    untested(
        "texture_streaming_quality",
        "Texture streaming quality",
        "Quality of texture streaming.",
        0x564,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "lens_flares_screen_res_div_exponent",
        "Lens flare resolution shift",
        "Resolution of lens flares, as a power-of-two division of the screen.",
        0x568,
        Kind::I32,
        &[
            c("0", 0.0),
            c("1", 1.0),
            c("2", 2.0),
            c("3", 3.0),
            c("4", 4.0),
        ],
        When::Now,
    ),
    untested(
        "people_texture_limit",
        "People texture limit",
        "Highest texture quality of people.",
        0x57c,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "people_props_texture_limit",
        "People props texture limit",
        "Highest texture quality of people's props.",
        0x580,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "pom_quality",
        "Parallax occlusion quality",
        "Quality of parallax occlusion mapping.",
        0x584,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "rt_directional_shadows",
        "Ray-traced sun shadows",
        "Ray-traced shadows of the sun.",
        0x588,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "rt_local_shadows",
        "Ray-traced local shadows",
        "Ray-traced shadows of local lights.",
        0x58c,
        Kind::I32,
        QUALITY,
        // The scene they are traced in is made once, with one instance list at Low and more above:
        // a change across Low while playing reads or writes past them (VODKA 0.9.0).
        When::Start("the title makes the scene they are traced in once, at start"),
    ),
    untested(
        "rt_lod_light_shadows",
        "Ray-traced distant lights",
        "Ray-traced shadows of distant lights.",
        0x590,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "rt_dynamic_shadows",
        "Ray-traced moving shadows",
        "Ray-traced shadows of moving objects.",
        0x591,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "shadow_alpha_shadow_quality",
        "See-through shadow quality",
        "Quality of shadows of see-through surfaces.",
        0x59c,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "shadow_alpha_tinted_shadows",
        "Tinted see-through shadows",
        "Tinted shadows of see-through surfaces.",
        0x5a0,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "shadow_grass_shadows",
        "Grass shadows",
        "Quality of grass shadows.",
        0x5a4,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "shadow_long_shadows",
        "Long shadows",
        "Long shadows.",
        0x5a8,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "shadow_particle_shadows",
        "Particle shadows",
        "Shadows of particles.",
        0x5a9,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "shadow_soft_shadows",
        "Soft shadows",
        "Soft shadows.",
        0x5ac,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "sharpen_intensity",
        "Sharpening strength (adv.)",
        "A second sharpening strength, of the advanced part; no reader of it was found.",
        0x5b4,
        Kind::F32,
        &[
            c("0", 0.0),
            c("0.25", 0.25),
            c("0.5", 0.5),
            c("0.75", 0.75),
            c("1", 1.0),
            c("1.25", 1.25),
            c("1.5", 1.5),
            c("2", 2.0),
        ],
        When::Now,
    ),
    untested(
        "ssro_sample_count",
        "Screen-space samples",
        "Samples of the screen-space reflection and occlusion.",
        0x5b8,
        Kind::I32,
        &[c("1", 1.0), c("2", 2.0), c("4", 4.0), c("8", 8.0)],
        When::Now,
    ),
    untested(
        "transfer_queues_enabled",
        "Transfer queues",
        "Lets the title use its transfer queues.",
        0x5c4,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "tree_quality",
        "Tree quality",
        "Quality of trees.",
        0x5c8,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "tree_tessellation_enabled",
        "Tree tessellation",
        "Tessellation of trees.",
        0x5cc,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "imposter_quality",
        "Imposter quality",
        "Quality of imposters (flat stand-ins for distant objects).",
        0x5d0,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "vehicle_lod_bias",
        "Vehicle detail bias",
        "Detail bias of vehicles.",
        0x5d4,
        Kind::F32,
        &[
            c("-1", -1.0),
            c("-0.5", -0.5),
            c("0", 0.0),
            c("0.5", 0.5),
            c("1", 1.0),
        ],
        When::Now,
    ),
    untested(
        "vehicle_texture_limit",
        "Vehicle texture limit",
        "Highest texture quality of vehicles.",
        0x5d8,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "vehicle_hd_count",
        "High-detail vehicles",
        "Vehicles in high detail at once.",
        0x5dc,
        Kind::I32,
        &[
            c("0", 0.0),
            c("1", 1.0),
            c("2", 2.0),
            c("3", 3.0),
            c("4", 4.0),
            c("6", 6.0),
            c("8", 8.0),
        ],
        When::Now,
    ),
    untested(
        "volumetrics_lighting_quality",
        "Volumetric lighting quality",
        "Quality of the lighting of volumetric effects.",
        0x5e0,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "volumetrics_raymarch_resolution_unclamped",
        "Volumetric full resolution",
        "Ray marching of volumetric effects at an unclamped resolution.",
        0x5e8,
        Kind::Bool,
        SWITCH,
        When::Reset,
    ),
    untested(
        "water_lighting_quality",
        "Water lighting quality",
        "Quality of the lighting of water.",
        0x5ec,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "water_reflection_res_x",
        "Water reflection width",
        "Width of the water reflection.",
        0x5f0,
        Kind::I32,
        &[
            c("256", 256.0),
            c("512", 512.0),
            c("1024", 1024.0),
            c("2048", 2048.0),
        ],
        When::Now,
    ),
    untested(
        "water_reflection_res_y",
        "Water reflection height",
        "Height of the water reflection.",
        0x5f4,
        Kind::I32,
        &[
            c("128", 128.0),
            c("256", 256.0),
            c("512", 512.0),
            c("1024", 1024.0),
        ],
        When::Now,
    ),
    untested(
        "water_reflection_ssr",
        "Water screen-space reflection",
        "Screen-space reflections on water.",
        0x5f8,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "water_simulation_quality",
        "Water simulation quality",
        "Quality of the water simulation.",
        0x604,
        Kind::I32,
        QUALITY,
        When::Reset,
    ),
    untested(
        "water_surface_wave_sim_quality",
        "Water wave simulation",
        "Quality of the water surface wave simulation.",
        0x608,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "water_tessellation_quality",
        "Water tessellation",
        "Tessellation of water.",
        0x60c,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "weapon_texture_limit",
        "Weapon texture limit",
        "Highest texture quality of weapons.",
        0x610,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "world_height_shadow_quality",
        "Height-map shadow quality",
        "Quality of the world height-map shadows.",
        0x614,
        Kind::F32,
        &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)],
        When::Now,
    ),
    untested(
        "map_msaa",
        "Map multisampling",
        "Multisampling of the map.",
        0x618,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "vrs_enabled",
        "Variable-rate shading",
        "Variable-rate shading.",
        0x619,
        Kind::Bool,
        SWITCH,
        When::Now,
    ),
    untested(
        "timecycle_quality",
        "Time-of-day quality",
        "Quality of the time-of-day effects.",
        0x61c,
        Kind::I32,
        QUALITY,
        When::Now,
    ),
    untested(
        "texture_level_bias",
        "Texture level bias",
        "Texture level bias added by hand (below 0 sharper, above 0 blurrier).",
        0x620,
        Kind::F32,
        &[
            c("-2", -2.0),
            c("-1", -1.0),
            c("-0.5", -0.5),
            c("0", 0.0),
            c("0.5", 0.5),
            c("1", 1.0),
        ],
        When::Now,
    ),
];

#[cfg(test)]
mod renamed_tests {
    use super::{RENAMED_KEYS, SETTINGS, renamed_key};

    #[test]
    fn a_renamed_key_leads_to_an_option_and_its_old_key_is_no_option() {
        for &(old, new) in RENAMED_KEYS {
            assert!(SETTINGS.iter().any(|s| s.key == new), "{new} is no option");
            assert!(
                SETTINGS.iter().all(|s| s.key != old),
                "{old} is still an option"
            );
            assert_eq!(renamed_key(old), Some(new));
        }
        assert_eq!(renamed_key("texture_distance_all"), None);
    }

    #[test]
    fn a_texture_distance_key_spells_its_label() {
        // "Texture distance, high mat." is texture_distance_high_mat.
        for s in SETTINGS
            .iter()
            .filter(|s| s.label.starts_with("Texture distance, "))
        {
            let tail: String = s.label["Texture distance, ".len()..]
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '_'
                    }
                })
                .collect();
            let tail = tail.trim_matches('_');
            assert_eq!(s.key, format!("texture_distance_{tail}"), "{}", s.label);
        }
    }
}
