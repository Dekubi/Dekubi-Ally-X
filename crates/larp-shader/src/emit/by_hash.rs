//! Rules for single programs, keyed by hash: what the general forms cannot give a program, and
//! what in its console code justifies the exception. The title is never updated, so a program's
//! code never changes and a rule here is for good. A rule belongs here when only that program
//! needs it; what many programs need is a rule of the translation itself.
//!
//! Three kinds of rule, each with the key available where it is consulted:
//!
//! - Replaced code ([`CODE`]): a stretch of the program's GFX10 code is swapped for other
//!   GFX10 code before the program is decoded (a program may have several such stretches),
//!   on a host of 32-lane waves or on every host as the rule says ([`replace_code`],
//!   consulted from [`crate::native::NativeProgram::patched_code`], which every translation
//!   path builds its IR from). What follows – IR, structurisation, lowering – then treats the
//!   program like any other. The key is the length and FNV-1a of the code, the only bytes
//!   that path holds.
//! - Lowering rules ([`Rules`], [`TABLE`]): what the lowering does differently for the
//!   program ([`rules`], entered in `emit` for every form tried). The key is the first 8
//!   bytes of the BLAKE3 hash of the container's `DXIL` part (the console code and its stage
//!   data): the 16 hex digits whose first 8 the `translate` tool prints as `~code` beside a
//!   container's `#hash`.
//!
//! - Rules by the program's own hash ([`Rule`], [`WHOLE`], [`IDLE_LDS_READS`], and the
//!   lowering lists [`ALIKE`], [`HALF_WAVE_LDS`], [`BATCHED_LANE_READS`], [`COUNTED_VIEWS`],
//!   [`CHOSEN_SAMPLERS`], [`OWN_BARRIERS`], [`ORDERED_VIEWS`], [`EXCHANGED_ADDS`],
//!   [`STRIPPED_GONE`]): a
//!   form chosen for the program in `emit`, or a lowering detail ([`rule`], [`idle_lds_reads`],
//!   [`lowering`], [`stripped_gone`]: the lists' analyses are general, the lists say for which
//!   programs they are on). The key is the hash a program is known by ([`hash`]): the first 16 hex digits of the BLAKE3 of
//!   its container, which the saved shaders, the logs and the crash reports name it with.
//!
//! Containers that differ only around the code share either of the first two keys, so such a
//! rule holds for each of them; a rule of the third kind is for the one container.

use crate::dxbc::{Container, FourCC};
use crate::ir::Reg;

/// A stretch of one program's code replaced by other code.
pub(crate) struct Code {
    /// The key: the length in bytes and the FNV-1a (64-bit) of the program's GFX10 code as
    /// stored, which is what is replaced. (Containers that differ only around the code share a
    /// rule.)
    pub len: usize,
    pub fnv: u64,
    /// The bytes replaced, `from..to`: `words`, then `s_nop` up to `to`.
    pub from: usize,
    pub to: usize,
    pub words: &'static [u32],
    /// Whether the rule holds on every host, or only on one of 32-lane waves (code that has
    /// no form there; a host with the console's waves runs the title's code as it is).
    pub every_host: bool,
}

/// The table.
pub(crate) const CODE: &[Code] = include!("by_hash/code.rs");

/// The replacement of CS_DefragHeap_ComputeRelocations' scan (0xcc..0x5dc), for the two builds
/// of the program in [`CODE`]: see the comment of the first.
const DEFRAG_SCAN: &[u32] = include!("by_hash/defrag_scan.rs");

// Adapted from @frizzynero (nerofrizzy/Whiskey v0.1.1, GPL-3.0), sun tiles in 2f03a2df10503cef.
// s20 holds the OR reduction read at 0xbe8. Keep its low nibble before the load at
// 0x1334 replaces s20. Nothing else uses s9 before the pack. s8 comes from s21 & 15
// or 2 via readfirstlane, so shifting and adding cannot carry between fields.
// Neither SCC result is read before the next shift at 0x1390. s46 feeds v23..v26
// for image_store at 0x13e4. Whether that view saturates to a byte is unverified.
const SUN_TILE_PACK: &[Code] = &[
    Code {
        len: 7424,
        fnv: 0x7c6d_ae8c_1b0c_607b,
        from: 0x1330,
        to: 0x1334,
        words: &[0x8709_8F14], // s_and_b32 s9, s20, 15
        every_host: true,
    },
    Code {
        len: 7424,
        fnv: 0x7c6d_ae8c_1b0c_607b,
        from: 0x1354,
        to: 0x1358,
        words: &[0x98AE_0809], // s_lshl4_add_u32 s46, s9, s8
        every_host: true,
    },
];

// Only the matching program's feed_code digest depends on this switch.
fn sun_tile_pack() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| sun_tile_requested(std::env::var("LARP_SUN_TILE_PACK").ok().as_deref()))
}

fn sun_tile_requested(value: Option<&str>) -> bool {
    value != Some("0")
}

// Private A/B for CS_TemporalResolve2_Water, adapted from PoolBoyVI's VODKA #1285.
// The 3x3 temporal search uses all four projected taps even when only store zero
// survives. Reuse the existing s96 (half = 1, full = 0). As in #1285, the
// v_nop at 0x114 can set SCC before 0x118 replaces it. The next writer after
// the loop index is at 0x1e0, before its reader at 0x1e8. Preserve s74 and
// the loop back-edge. This experiment leaves the one/four-store split intact.
const WATER_TAPS: &[Code] = &[
    Code {
        len: 78528,
        fnv: 0x50dd_1599_dd20_8467,
        from: 0x114,
        to: 0x118,
        every_host: true,
        words: &[0x8F59_8160], // s_lshl_b32 s89, s96, 1
    },
    Code {
        len: 78528,
        fnv: 0x50dd_1599_dd20_8467,
        from: 0x1d8,
        to: 0x1dc,
        every_host: true,
        words: &[0x9302_594A], // s_mul_i32 s2, s74, s89
    },
];

fn water_taps_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_WATER_TAPS").ok().as_deref() == Some("1"))
}

fn water_tap_rules(
    len: usize,
    fnv: u64,
    enabled: impl Fn() -> bool,
) -> impl Iterator<Item = &'static Code> {
    WATER_TAPS
        .iter()
        .filter(move |r| r.len == len && r.fnv == fnv && enabled())
}

// Ported from @challi1337's #3916, adapted from fablinoo/kelvaroq (GPL-3.0-or-later).
// Lighting tiles are 16 pixels wide. An eight-bit column wraps at pixel 4096,
// leaving the right edge unlit at 5120x2160. Both the native programs and
// the replacements share the same buffer, so the nine-bit format must apply
// unconditionally on every host. See crate::wide_tiles for the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TileRole {
    Writer,
    Reader,
}

pub(crate) struct WideTile {
    /// Used by the table audit. Translation applies both roles together.
    #[cfg_attr(not(test), allow(dead_code))]
    pub role: TileRole,
    pub code: Code,
}

const WIDE_TILES: &[WideTile] = include!("by_hash/wide_tiles.rs");

fn wide_tile_rules(len: usize, fnv: u64) -> impl Iterator<Item = &'static Code> {
    WIDE_TILES
        .iter()
        .map(|t| &t.code)
        .filter(move |r| r.len == len && r.fnv == fnv)
}

const S_NOP: u32 = 0xBF80_0000;

/// The rules for a program's GFX10 code as stored, on this host, in the table's
/// order: a program may have several, each a stretch of its own.
pub(super) fn code_rules(code: &[u8]) -> impl Iterator<Item = &'static Code> {
    code_rules_for(code.len(), code_key(code))
}

fn code_rules_for(len: usize, fnv: u64) -> impl Iterator<Item = &'static Code> {
    code_rules_with(len, fnv, sun_tile_pack)
        .chain(water_tap_rules(len, fnv, water_taps_enabled))
        .chain(wide_tile_rules(len, fnv))
}

fn code_rules_with(
    len: usize,
    fnv: u64,
    sun_pack: impl Fn() -> bool,
) -> impl Iterator<Item = &'static Code> {
    let matches = move |r: &&Code| r.len == len && r.fnv == fnv;
    let sun = SUN_TILE_PACK
        .iter()
        .filter(move |r| matches(r) && sun_pack());
    CODE.iter()
        .filter(matches)
        .chain(sun)
        .filter(|r| r.every_host || super::host_uses_wave32())
}

/// Apply the active rules to the program's GFX10 code as stored.
pub(crate) fn replace_code(code: &mut [u8]) {
    let rules: Vec<&Code> = code_rules(code).collect();
    apply_code_rules(code, rules);
}

fn apply_code_rules(code: &mut [u8], rules: impl IntoIterator<Item = &'static Code>) {
    for rule in rules {
        let words = rule.words.iter().copied().chain(std::iter::repeat(S_NOP));
        for (at, word) in (rule.from..rule.to).step_by(4).zip(words) {
            code[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
    }
}

/// The FNV-1a (64-bit) of a program's code as stored: with the code's length, the key of a
/// [`Code`] rule.
pub fn code_key(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Shared memory required by replacement code on every host, keyed by the same
/// (length, FNV-1a) as CODE. The last field is the allocation in bytes.
const LDS_BYTES: &[(usize, u64, u32)] = include!("by_hash/lds_bytes.rs");

fn lds_rule(len: usize, fnv: u64) -> Option<u32> {
    LDS_BYTES.iter().find(|e| e.0 == len && e.1 == fnv).map(|e| e.2)
}

/// Only hash candidates. This runs once per lowering attempt, on the original code.
pub(super) fn lds_bytes(code: &[u8], cs: &crate::native::ComputeIo) -> u32 {
    if !LDS_BYTES.iter().any(|e| e.0 == code.len()) {
        return cs.lds_bytes();
    }
    lds_rule(code.len(), code_key(code)).unwrap_or_else(|| cs.lds_bytes())
}

/// What is overridden for one program. The default overrides nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Rules {
    /// `ds_swizzle_b32` gives 0 for a source lane outside EXEC, as the ISA has it (the
    /// instruction reads `thread_valid[j] ? data[j] : 0`), where every lane of the wave walks
    /// the code and EXEC is each lane's guard. Without the rule a swizzle reads whatever the
    /// source lane's register holds.
    pub swizzle_exec: bool,
    /// Registers whose values coming into a join over one of its edges the console never
    /// reads ([`Unread`]): the lowering takes those edges for dead (`Lower::live_edges`), so a
    /// value without a host form there stops nothing. The entry's comment says why no lane
    /// that comes that way reads them.
    pub unread: &'static [Unread],
}

/// Registers no lane carries to a read over one edge into a join: the join's and the
/// predecessor's block, each by the offset of its first instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unread {
    pub join: usize,
    pub from: usize,
    pub regs: &'static [Reg],
}

/// (code hash, the saved container and the program's name, what is overridden).
const TABLE: &[(u64, &str, Rules)] = include!("by_hash/rules.rs");

/// The key of the program in `c`: see the module notes. None without a `DXIL` part.
fn key(c: &Container) -> Option<u64> {
    let code = c.part(FourCC::DXIL)?.data;
    let hash = blake3::hash(code);
    let mut first = [0u8; 8];
    first.copy_from_slice(&hash.as_bytes()[..8]);
    Some(u64::from_be_bytes(first))
}

/// The rules of the program in `c`.
pub(super) fn rules(c: &Container) -> Rules {
    let Some(key) = key(c) else {
        return Rules::default();
    };
    let Some(row) = TABLE.iter().find(|row| row.0 == key) else {
        return Rules::default();
    };
    row.2
}

thread_local! {
    /// The rules of the program being emitted on this thread ([`enter`]).
    static CURRENT: std::cell::Cell<Rules> =
        const { std::cell::Cell::new(Rules { swizzle_exec: false, unread: &[] }) };
}

/// Restores the rules that held before [`enter`] when dropped.
pub(super) struct Entered(Rules);

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.set(self.0);
    }
}

/// Makes `rules` the current ones on this thread until the result is dropped: the lowering
/// reads them ([`current`]) for every form of the program it tries.
pub(super) fn enter(rules: Rules) -> Entered {
    Entered(CURRENT.replace(rules))
}

/// The rules of the program being emitted on this thread; none outside [`enter`].
pub(super) fn current() -> Rules {
    CURRENT.get()
}

thread_local! {
    /// The hash of the program being emitted on this thread ([`enter_hash`]).
    static HASH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Restores the hash that held before [`enter_hash`] when dropped.
pub(super) struct EnteredHash(u64);

impl Drop for EnteredHash {
    fn drop(&mut self) {
        HASH.set(self.0);
    }
}

/// Makes `hash` ([`hash`]) the current program's on this thread until the result is dropped.
pub(super) fn enter_hash(hash: u64) -> EnteredHash {
    EnteredHash(HASH.replace(hash))
}

/// The hash of the program being emitted on this thread; 0 outside [`enter_hash`].
pub(super) fn current_hash() -> u64 {
    HASH.get()
}

/// What is done differently for a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    /// A console wave64 compute program whose thread group is one console wave, on a host of
    /// 32-lane waves: the program as it is, with the per-lane branches around its cross-lane
    /// code taken by the whole console wave (`widen` in the parent module) and the two host
    /// waves exchanging through group memory – before the forms that leave skips out and
    /// before any approximate form. For a program whose wave is its unit of work (a tile, a probe):
    /// each half-wave on its own would compute half-tile results.
    WaveWide,
    /// A console wave64 compute program on a host of 32-lane waves: before any other form
    /// for such a host, the program as the console runs it with every thread carrying two
    /// console lanes (`lane_pairs` in the parent module). A host wave then is a whole console
    /// wave and gives the wave-wide values itself: no group barrier, no group memory but the
    /// dword the host waves count themselves with. The entry's comment names the wave-wide
    /// values and why each half-wave's own would be wrong.
    LanePairs,
    /// A console wave64 compute program whose thread group is one console wave, on a host of
    /// 32-lane waves: before any approximate form, the program as the console runs it. The
    /// per-lane branches around its wave-wide values are taken by the whole console wave
    /// (`widen` in the parent module, on the program with every skip left in), and the two
    /// host waves exchange those values through group memory. The entry's comment names the
    /// wave-wide values and why each half-wave's own would be wrong.
    ///
    /// Unlike [`Rule::WaveWide`] it is tried after the exact forms, with the resources
    /// (waterfall proofs) tracked on the per-lane form of the program and with the lowering's
    /// rules for console branches (`lower::with_console_branches`: lane loops kept whole in
    /// their regions, values made of scalars read without an exchange).
    ConsoleBranches,
    /// A console wave64 compute program whose thread group is one console wave, on a host of
    /// 32-lane waves: the program as it is, with the per-lane branches around its cross-lane
    /// code taken by the whole console wave (`widen` in the parent module) and the two host
    /// waves exchanging through group memory – before the forms that leave skips out and
    /// before any approximate form – and its first-lane reads of values made of scalars alone
    /// given as what each thread's scalars make (`lower::with_made`, `made`), with no
    /// exchange. For a program whose wave is its unit of work: each half-wave on its own would
    /// compute half-wave results.
    ///
    /// Not `emit`'s own wave-wide form, which starts from the program with its skips left
    /// out: there a wave with no lane in EXEC walks into loops the console never enters with
    /// EXEC empty, and a loop left by a VCC test (`s_cbranch_vccz` back while no lane's compare
    /// holds) never ends, since no lane's compare can hold. It runs to the iteration limit
    /// with every group barrier inside it, which is what stood on the card in four runs
    /// (`ptfx_CS_lightAtlas_Sprite`, 0x3898..0x612c, entered with the skip at 0x377c gone).
    WaveWideMade,
    /// A console wave64 compute program on a host of 32-lane waves whose only wave-wide values
    /// are the allocation idiom's (`lower::wave_local` proves it, or the rule does nothing):
    /// before any other form, each host wave as a wave of its own (`lower::with_local_waves`).
    /// Each host wave counts its own lanes and reserves its own slots with its own atomic add:
    /// no group barrier and no group memory but the dword the host waves count themselves with.
    /// For a program whose first form translates, with the two host waves exchanging lane masks
    /// and the reservation's base through group memory, and loses one host wave's slots on a
    /// host: the entry's comment says what was seen.
    LocalWaves,
}

const WHOLE: &[(u64, Rule)] = include!("by_hash/whole.rs");

/// Programs whose LDS reads stay inside the group's memory in the lanes outside EXEC
/// (`lower::with_idle_lds_reads`). Each of them runs on a host of 32-lane waves in a form that
/// leaves skips or early-outs out, so that every lane walks to the group barriers its LDS
/// accesses need; the lanes the console keeps out of a region then stand at its `ds_read`s
/// with whatever their address registers last held (the places of each program with its
/// entries).
// The same holds for every program that reads LDS under a guard; the rule is by hash only so
// that the other programs' translations stay as they are.
const IDLE_LDS_READS: &[u64] = include!("by_hash/idle_lds_reads.rs");

/// Whether the program in `c` is one of [`IDLE_LDS_READS`].
pub(super) fn idle_lds_reads(c: &Container) -> bool {
    idle_lds_reads_of(hash(c))
}

fn idle_lds_reads_of(h: u64) -> bool {
    IDLE_LDS_READS.contains(&h)
}

/// Programs that are one console wave per group and keep wave-uniform data in VGPRs: the
/// lowering asks [`super::alike`] what every lane of the console wave holds alike and which
/// blocks the wave reaches together, instead of the plainer `lower::lane_uniform` and
/// `lower::all_lane_blocks`. A first-lane read of a value alike in every lane is then the
/// lane's own value (no exchange), and a branch on such values is one the wave takes
/// together (the two host waves can meet behind it).
const ALIKE: &[u64] = include!("by_hash/alike.rs");

/// Programs whose LDS is read and written in one lane-branch region that only lanes of one
/// half of the console wave enter (`lower::lds_meetings` with the lane's number): one host wave
/// holds all of them, and the halves meet before and after the region.
const HALF_WAVE_LDS: &[u64] = include!("by_hash/half_wave_lds.rs");

/// Programs whose lane reads (`v_readlane_b32` at a lane of the other host wave, in a block
/// every lane runs) that stand together in one block share their two group barriers, one LDS
/// dword each (`Lower::lane_reads`).
const BATCHED_LANE_READS: &[u64] = include!("by_hash/batched_lane_reads.rs");

/// Programs that load a 4-dword buffer view from their table only to read its record count
/// (dword 2) as a number, and use the view for nothing else (`Lower::descriptor_data`): the
/// count is the host view's size over the stride of the program's used-resource entry, as for
/// a view an instruction uses.
const COUNTED_VIEWS: &[u64] = include!("by_hash/counted_views.rs");

/// Programs whose immediate sampler is one of two constants by the branch the wave took
/// (`Lower::chosen_samplers`): each constant gets a static sampler of its own, the sample is made
/// with each at the same place and coordinates, and each channel is taken from the sample of the
/// edge the wave came into the join by. The host has no sampler handle that control flow picks
/// (neither a phi nor a select of handles), so the program does not translate otherwise. What
/// the console code does, and the places of each program: with the entries.
const CHOSEN_SAMPLERS: &[u64] = include!("by_hash/chosen_samplers.rs");

/// Programs of several console waves per group, on a host of 32-lane waves, whose LDS needs no
/// barrier beyond the console's own when each host wave runs as a wave of its own (local waves,
/// `lower::with_local_waves`): between two of the console's `s_barrier`s, every LDS dword that
/// one lane writes and another lane reads is touched only by atomics, or by one lane alone. The
/// two host waves of a console wave then keep every order the program relies on without the
/// group barriers a console wave split in two otherwise gets before its LDS accesses
/// (`lower::lds_meetings`), and the wave-wide values are the allocation idiom's, whose
/// reservation may be an atomic add on a counter in LDS (`lower::wave_local`), shared by the
/// whole group as a buffer counter is by every group. These programs' local waves reserve no
/// exchange dwords. (The host waves' own count, `wave_base`, keeps its barrier in the prologue.)
///
/// The number is the LDS the program's own arrays take, in dwords (the console allocates in
/// 512-byte steps): the dword the host waves count themselves with (`wave_base`) goes after it,
/// inside the 32 KiB a host group may have. Every form of the program gets its LDS cut to that
/// number, so the program must not reach past it: say in the entry what bounds its addresses.
const OWN_BARRIERS: &[(u64, u32)] = include!("by_hash/own_barriers.rs");

/// Pixel programs whose unordered views are all rasterizer ordered on the console (its
/// primitive-ordered section, which waits for the earlier overlapping waves before it reads
/// and writes them): every UAV handle of the program is declared rasterizer ordered
/// (`Shader::heap_handle`). What in the console code shows which views the section orders:
/// with the entries.
const ORDERED_VIEWS: &[u64] = include!("by_hash/ordered_views.rs");

/// Compute programs whose LDS atomic adds (`ds_add_u32`, `ds_add_rtn_u32`) are emitted as a
/// compare-exchange loop on the dword (`lower::Lower::lds_exchanged_add`) instead of an
/// `atomicrmw add`: the same value stored, the same old value returned, for a host driver that
/// refuses the pipeline of the program with the atomic add. What the program adds and what
/// the driver refuses: with the entries.
const EXCHANGED_ADDS: &[u64] = include!("by_hash/exchanged_adds.rs");

/// Programs whose scalar buffer reads (`s_buffer_load_dword*`) of a table's SRV at an offset
/// the code computes must stop at the title's view (`Lower::smem`): each such entry is taken
/// as a slot alone (`HostShader::slot_views`), so the host binds a raw view with the title's
/// bounds and D3D12 gives zero past it, as the console's range check does. Elsewhere the
/// entry may be served from the whole-heap view (`BYTES_IN_HEAP`), which keeps the view's
/// start but not its end. What the program reads past its view: with the entries.
const BOUNDED_SCALAR_READS: &[u64] = include!("by_hash/bounded_scalar_reads.rs");

/// Programs whose samples of the console's 2D array dimension read a cube array: the code works
/// out a face (`v_cubeid`) and adds 8 times the slice, and the title binds a cube array view
/// (`lower`, `array_kind`). As a 2D array such a read gets nothing: the host gives a program
/// an empty view where the bound one has another shape. What each reads: with the entries.
const CUBE_ARRAYS: &[(u64, usize)] = include!("by_hash/cube_arrays.rs");

const ROUNDED_POINT_SAMPLES: &[u64] = include!("by_hash/rounded_point_samples.rs");

/// `name` is on unless it says `0`.
fn on_unless_0(cell: &'static std::sync::OnceLock<bool>, name: &str) -> bool {
    *cell.get_or_init(|| std::env::var(name).ok().as_deref().map(str::trim) != Some("0"))
}

/// `LARP_CUBE_ARRAYS`.
/// Programs of which only a byte range `[from, to)` of the console code is worked by each
/// half-wave for itself, on a host of 32-lane waves. Why: with the entries.
const LOCAL_WAVE_BODY: &[(u64, usize, usize)] = include!("by_hash/local_wave_body.rs");

fn local_wave_body_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_LOCAL_WAVE_BODY").ok().as_deref().map(str::trim) != Some("0"))
}

fn cube_arrays_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    on_unless_0(&ON, "LARP_CUBE_ARRAYS")
}

/// `LARP_ROUNDED_POINT_SAMPLES`.
fn rounded_point_samples_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    on_unless_0(&ON, "LARP_ROUNDED_POINT_SAMPLES")
}

/// Whether the classifiers access the packed tile flags through R32_UINT
/// (`LARP_CLASSIFIER_UINT`). Adapted from VGLALALA/vodka-rdna 6b35050 and
/// iceboerg00/larp-amd 526e909. It loses tiled shadows on an RTX 5060, so
/// only AMD has it by default.
fn classifier_uint() -> bool {
    static ASKED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    ASKED
        .get_or_init(|| lighting_override(std::env::var("LARP_CLASSIFIER_UINT").ok().as_deref()))
        .unwrap_or_else(super::host_is_amd)
}

fn lighting_override(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" => Some(true),
        "0" | "off" | "false" => Some(false),
        _ => None,
    }
}

fn classifier_flags(hash: u64, enabled: bool) -> Option<(u8, u32)> {
    (enabled && matches!(hash, 0x9991e29feaa26e3e | 0x67353810417f6c19 | 0x4e9b58cc637d9272))
        .then_some((4, 480))
}

/// The lowering details switched on for one program. The default switches nothing on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Lowering {
    /// [`ALIKE`].
    pub alike: bool,
    /// [`HALF_WAVE_LDS`].
    pub halves: bool,
    /// [`BATCHED_LANE_READS`].
    pub batch: bool,
    /// [`COUNTED_VIEWS`].
    pub counted: bool,
    /// [`CHOSEN_SAMPLERS`].
    pub chosen_samplers: bool,
    /// [`OWN_BARRIERS`]: the dwords of LDS the program's own arrays take.
    pub own_barriers: Option<u32>,
    /// [`ORDERED_VIEWS`].
    pub ordered_views: bool,
    /// [`EXCHANGED_ADDS`].
    pub exchanged_adds: bool,
    /// [`BOUNDED_SCALAR_READS`].
    pub bounded_scalar_reads: bool,
    /// [`CUBE_ARRAYS`].
    pub cube_array_sample: Option<usize>,
    /// [`LOCAL_WAVE_BODY`]: byte range `[from, to)` where half-wave operations are sufficient.
    pub local_wave_body: Option<(usize, usize)>,
    /// [`ROUNDED_POINT_SAMPLES`].
    pub rounded_points: bool,
    /// Table view containing a scalar unsigned UAV: user-data index and table dword.
    pub uint_buffer: Option<(u8, u32)>,
}

/// The lowering details of the program in `c`.
pub(super) fn lowering(c: &Container) -> Lowering {
    lowering_of(hash(c))
}

fn lowering_of(h: u64) -> Lowering {
    Lowering {
        alike: ALIKE.contains(&h),
        halves: HALF_WAVE_LDS.contains(&h),
        batch: BATCHED_LANE_READS.contains(&h),
        counted: COUNTED_VIEWS.contains(&h),
        chosen_samplers: CHOSEN_SAMPLERS.contains(&h),
        own_barriers: OWN_BARRIERS.iter().find(|e| e.0 == h).map(|e| e.1),
        ordered_views: ORDERED_VIEWS.contains(&h),
        exchanged_adds: EXCHANGED_ADDS.contains(&h),
        bounded_scalar_reads: BOUNDED_SCALAR_READS.contains(&h),
        cube_array_sample: CUBE_ARRAYS.iter().find(|e| e.0 == h && cube_arrays_on()).map(|e| e.1),
        local_wave_body: LOCAL_WAVE_BODY
            .iter()
            .find(|e| e.0 == h && super::host_uses_wave32() && local_wave_body_on())
            .map(|e| (e.1, e.2)),
        rounded_points: ROUNDED_POINT_SAMPLES.contains(&h) && rounded_point_samples_on(),
        uint_buffer: classifier_flags(h, classifier_uint()),
    }
}

thread_local! {
    /// The lowering details of the program being emitted on this thread ([`enter_lowering`]).
    static LOWERING: std::cell::Cell<Lowering> =
        const { std::cell::Cell::new(Lowering {
            alike: false,
            halves: false,
            batch: false,
            counted: false,
            chosen_samplers: false,
            own_barriers: None,
            ordered_views: false,
            exchanged_adds: false,
            bounded_scalar_reads: false,
            cube_array_sample: None,
            local_wave_body: None,
            rounded_points: false,
            uint_buffer: None,
        }) };
}

/// Restores the details that held before [`enter_lowering`] when dropped.
pub(super) struct EnteredLowering(Lowering);

impl Drop for EnteredLowering {
    fn drop(&mut self) {
        LOWERING.set(self.0);
    }
}

/// Makes `l` the current details on this thread until the result is dropped: the lowering
/// reads them ([`current_lowering`]) for every form of the program it tries.
pub(super) fn enter_lowering(l: Lowering) -> EnteredLowering {
    EnteredLowering(LOWERING.replace(l))
}

/// The lowering details of the program being emitted on this thread; none outside
/// [`enter_lowering`].
pub(super) fn current_lowering() -> Lowering {
    LOWERING.get()
}

/// Programs whose stripped forms (`ir::without_early_outs`, `ir::without_skips`, alone or under
/// the wave-wide branches) keep each `s_cbranch_execz` they leave out as a mark, and keep a wave
/// that has no lane left there from what the console does not run behind it (`ir::gone_on`,
/// `lower::Lower::gone`): at an early-out it ends; behind a skip it loads and stores nothing and
/// leaves every loop at its next test. What in the console code asks for it: with the entries.
///
/// Keyed by hash so that no other program reaches the code: CS_ClusterLightsWorldSpace
/// (d3e5b737ea7cc150), whose APPROXIMATE local-waves form also leaves early-outs out, chose
/// another form with it and stays as it was.
pub(super) const STRIPPED_GONE: &[u64] = include!("by_hash/stripped_gone.rs");

/// Whether the program in `c` is one of [`STRIPPED_GONE`].
pub(super) fn stripped_gone(c: &Container) -> bool {
    stripped_gone_of(hash(c))
}

fn stripped_gone_of(h: u64) -> bool {
    STRIPPED_GONE.contains(&h)
}

/// Programs of [`STRIPPED_GONE`] whose stripped forms also leave out the cautious half of the
/// stall guard (`ir::loops_open`): the tiled shadow programs, which keep skips to it and fall
/// to the approximate local-waves form with them (5 each in the first three). Their marks already end every loop
/// of a region for a wave with no lane left. Keyed by hash so that the water program the guard
/// was written for (CS_TransmissionVolumetrics_Tiled, dark 8 x 8 slabs without it) keeps it.
pub(super) const LOOPS_OPEN: &[u64] = &[
    0xd7db57731ada919b, // CS_ShadowRenderTiledCascadesAlphaPPPC
    0xb4b0427232707598, // CS_ShadowRenderTiledMiscHairPPPC
    0xabd7a22106898c66, // CS_ShadowRenderTiledMiscHairAlphaPPPC
    0xf133e35efed2a48a, // CS_ShadowRenderTiledCascadesAlphaCBPPPC
    0x20b78ee12ecdb57d, // CS_ShadowRenderTiledCascadesCBPPPC
    0xce79e9eba7ae0348, // CS_ShadowRenderTiledCascadesPPPC
    0xfa0bd10a35bfef3c, // CS_ShadowRenderTiledMiscAlphaPPPC
    0x922e1d0ee1e19a85, // CS_ShadowRenderTiledCascadesAlphaCB
    0xbe6ce5d849d51127, // CS_ShadowRenderTiledCascadesCB
];

/// Whether the program in `c` is one of [`LOOPS_OPEN`].
pub(super) fn loops_open(c: &Container) -> bool {
    LOOPS_OPEN.contains(&hash(c))
}

/// The hash `c` is known by, as a number (its 16 hex digits).
pub(super) fn hash(c: &Container) -> u64 {
    let h = blake3::hash(c.raw);
    u64::from_be_bytes(h.as_bytes()[..8].try_into().expect("8 bytes"))
}

/// The rule for the program in `c`, if it has one.
pub(super) fn rule(c: &Container) -> Option<Rule> {
    rule_of(hash(c))
}

fn rule_of(h: u64) -> Option<Rule> {
    if matches!(h, 0x922e1d0ee1e19a85 | 0xbe6ce5d849d51127 | 0x2620_6188_6907_2a85)
        && !crate::paired_shadows()
    {
        return (h == 0x2620_6188_6907_2a85).then_some(Rule::WaveWide);
    }
    WHOLE.iter().find(|e| e.0 == h).map(|e| e.1)
}

/// [`rules_for`] of a program no table names.
pub const NO_RULES: [u8; 32] = [0; 32];

fn scoped_digest(cell: &'static std::sync::OnceLock<[u8; 32]>, text: &'static str) -> &'static [u8; 32] {
    cell.get_or_init(|| *blake3::hash(text.as_bytes()).as_bytes())
}

fn scoped_rayquery_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_RAYQUERY)
}

fn scoped_alike_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_ALIKE)
}

fn scoped_own_bits_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_OWN_BITS)
}

fn scoped_sites_plan_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_SITES_PLAN)
}

fn scoped_pairs_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_PAIRS)
}

fn scoped_intersect_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_INTERSECT)
}

fn scoped_perm_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_PERM)
}

fn scoped_counted_digest() -> &'static [u8; 32] {
    static DIGEST: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    scoped_digest(&DIGEST, crate::SCOPED_COUNTED)
}

pub(super) fn tag13_gate(program: &crate::native::NativeProgram, host_wave32: bool) -> bool {
    host_wave32
        && program.wave64
        && matches!(
            program.io,
            crate::native::StageIo::Cs(cs) if cs.threads.iter().product::<u32>() > 32
        )
}

/// The rules by hash and optional subsystem sources that apply to `container`,
/// as one digest (tags 1–7 for rules/tables, and tags 11–17 for scoped
/// subsystems: `rayquery.rs` + `sites/plan.rs` for `sites`, `alike.rs` for
/// `ALIKE`, `own_bits.rs` for wave64 CS > 32 threads on wave32 hosts,
/// `bitcode/pairs.rs` for `Rule::LanePairs` on wave64 CS targeting wave32,
/// `intersect.rs` for BVH ops, `lower/perm.rs` for `v_perm_b32`/`v_movrel*`,
/// and `counted.rs` for backward branches); [`NO_RULES`] when none applies.
pub fn rules_for(container: &[u8]) -> [u8; 32] {
    let Ok(c) = Container::parse(container) else {
        return NO_RULES;
    };
    let h = hash(&c);
    let program = super::translated_program(&c).ok();
    let r = rules(&c);
    rules_digest(
        h,
        program.as_ref(),
        r,
        super::host_uses_wave32(),
        #[cfg(test)]
        None,
    )
}

fn rules_digest(
    h: u64,
    program: Option<&crate::native::NativeProgram>,
    r: Rules,
    host_wave32: bool,
    #[cfg(test)] tags: Option<&mut Vec<u64>>,
) -> [u8; 32] {
    rules_digest_with_scoped(
        h,
        program,
        r,
        host_wave32,
        scoped_rayquery_digest(),
        scoped_sites_plan_digest(),
        scoped_alike_digest(),
        scoped_own_bits_digest(),
        scoped_pairs_digest(),
        scoped_intersect_digest(),
        scoped_perm_digest(),
        scoped_counted_digest(),
        #[cfg(test)]
        tags,
    )
}

#[allow(clippy::too_many_arguments)]
fn rules_digest_with_scoped(
    h: u64,
    program: Option<&crate::native::NativeProgram>,
    r: Rules,
    host_wave32: bool,
    scoped_rayquery: &[u8; 32],
    scoped_sites_plan: &[u8; 32],
    scoped_alike: &[u8; 32],
    scoped_own_bits: &[u8; 32],
    scoped_pairs: &[u8; 32],
    scoped_intersect: &[u8; 32],
    scoped_perm: &[u8; 32],
    scoped_counted: &[u8; 32],
    #[cfg(test)] mut tags: Option<&mut Vec<u64>>,
) -> [u8; 32] {
    let mut f = Feed(blake3::Hasher::new());
    let mut any = false;
    macro_rules! push_tag {
        ($tag:expr) => {{
            f.u64($tag);
            #[cfg(test)]
            if let Some(log) = tags.as_deref_mut() {
                log.push($tag);
            }
        }};
    }
    // [`CODE`], by the code of the program `translate` builds from
    // (`NativeProgram::patched_code`), on this host
    if program.is_some_and(|p| feed_code(&mut f, p.code.len(), code_key(&p.code))) {
        #[cfg(test)]
        if let Some(log) = tags.as_deref_mut() {
            log.push(1);
        }
        any = true;
    }
    // [`TABLE`], by the code's key
    if r != Rules::default() {
        let Rules { swizzle_exec, unread } = r;
        push_tag!(2);
        f.bool(swizzle_exec);
        f.list(unread, |f, u| {
            let Unread { join, from, regs } = u;
            f.usize(*join);
            f.usize(*from);
            f.list(regs, |f, &r| f.reg(r));
        });
        any = true;
    }
    // [`WHOLE`]
    if let Some(rule) = rule_of(h) {
        push_tag!(3);
        f.u64(match rule {
            Rule::WaveWide => 0,
            Rule::LanePairs => 1,
            Rule::ConsoleBranches => 2,
            Rule::WaveWideMade => 3,
            Rule::LocalWaves => 4,
        });
        any = true;
    }
    // the lowering lists
    let l = lowering_of(h);
    if l != Lowering::default() {
        let Lowering {
            alike, halves, batch, counted, chosen_samplers, own_barriers, ordered_views, exchanged_adds,
            bounded_scalar_reads, cube_array_sample, local_wave_body, rounded_points, uint_buffer,
        } = l;
        push_tag!(4);
        for on in [alike, halves, batch, counted, chosen_samplers] {
            f.bool(on);
        }
        match own_barriers {
            None => f.u64(0),
            Some(dwords) => {
                f.u64(1);
                f.u32(dwords);
            }
        }
        f.bool(ordered_views);
        f.bool(exchanged_adds);
        if let Some((user_data, dword)) = uint_buffer {
            f.u64(8);
            f.u64(u64::from(user_data));
            f.u32(dword);
        }
        // Only when on: the digest of every program the lists do not name stays as it was.
        if bounded_scalar_reads {
            f.u64(9);
        }
        if let Some((from, to)) = local_wave_body {
            f.u64(22);
            f.usize(from);
            f.usize(to);
        }
        if let Some(offset) = cube_array_sample {
            f.u64(19);
            f.usize(offset);
        }
        if rounded_points {
            f.u64(20);
        }
        any = true;
    }
    if idle_lds_reads_of(h) {
        push_tag!(5);
        any = true;
    }
    if stripped_gone_of(h) {
        push_tag!(6);
        // Only when on: the digest of every other program stays as it was.
        if LOOPS_OPEN.contains(&h) {
            f.u64(21);
        }
        any = true;
    }
    // (tag 18)
    any |= feed_water_fallback(&mut f, h);
    // (tag 7 + tag 11 for scoped `emit/rayquery.rs` and `emit/sites/plan.rs`)
    let has_site = super::sites::feed(h, &mut f);
    if has_site {
        #[cfg(test)]
        if let Some(log) = tags.as_deref_mut() {
            log.push(7);
        }
        push_tag!(11);
        f.bytes(scoped_rayquery);
        f.bytes(scoped_sites_plan);
        any = true;
    }
    if l.alike {
        push_tag!(12);
        f.bytes(scoped_alike);
        any = true;
    }
    if program.is_some_and(|p| tag13_gate(p, host_wave32)) {
        push_tag!(13);
        f.bytes(scoped_own_bits);
        any = true;
    }
    if host_wave32
        && rule_of(h) == Some(Rule::LanePairs)
        && program.is_none_or(|p| p.stage == crate::native::HwStage::Cs && p.wave64)
    {
        push_tag!(14);
        f.bytes(scoped_pairs);
        any = true;
    }
    let features = program.map_or(crate::gfx10::CodeFeatures::ALL, |p| {
        crate::gfx10::scan_features(&p.patched_code())
    });
    if features.bvh {
        push_tag!(15);
        f.bytes(scoped_intersect);
        any = true;
    }
    if features.perm_or_indexed_vgpr {
        push_tag!(16);
        f.bytes(scoped_perm);
        any = true;
    }
    if features.backward_branch || has_site {
        push_tag!(17);
        f.bytes(scoped_counted);
        any = true;
    }
    if any { *f.0.finalize().as_bytes() } else { NO_RULES }
}

// CS_TemporalResolve2_Water. Adapted from TibixDev, iceboerg00/larp-amd #720
// (d13781ef). The two five-tap fallback searches omit the depth-guided
// taps' ray-ID check. These are byte offsets in this exact program.
const WATER_RESOLVE: u64 = 0x9a33_a94e_2820_9a2f;
const WATER_FALLBACK_LOADS: &[usize] = &[
    0x12244, 0x12294, 0x122d0, 0x12314, 0x1236c,
    0x1246c, 0x124bc, 0x124f8, 0x1253c, 0x12594,
];
// (root table slot, dword in the table), as returned by Lower::table_place.
const WATER_RADIANCE: (u8, u32) = (1, 13 * 8);
const WATER_RAY_ID: (u8, u32) = (1, 6 * 8);
// The center and all 85 guided neighbors mask bit 29 before accepting
// radiance (first v_and_b32 at 0x5f8). The no-ray sentinel also sets it.
pub(super) const WATER_REJECT_BIT: u32 = 1 << 29;

pub(super) fn water_ray_load(hash: u64, place: Option<(u8, u32)>) -> bool {
    hash == WATER_RESOLVE && place == Some(WATER_RAY_ID)
}

pub(super) fn water_fallback_load(hash: u64, offset: usize) -> bool {
    hash == WATER_RESOLVE && WATER_FALLBACK_LOADS.contains(&offset)
}

/// Reuse the ray ID only if the same table already supplies its texture SRV.
pub(super) fn water_ray_view(
    radiance: Option<(u8, u32)>,
    user_data: u8,
    used: &[crate::UsedResource],
) -> Option<(u8, u32)> {
    (radiance == Some(WATER_RADIANCE)
        && used.iter().any(|u| {
            u.root == crate::RootType::Table
                && u.kind == crate::ResourceType::Srv
                && u.user_data == user_data
                && (u.slot, u.table_offset_dwords) == WATER_RAY_ID
                && u.dwords == 8
        }))
    .then_some(WATER_RAY_ID)
}

fn feed_water_fallback(f: &mut Feed, hash: u64) -> bool {
    if hash != WATER_RESOLVE {
        return false;
    }
    f.u64(18);
    f.u32(WATER_REJECT_BIT);
    for (slot, dword) in [WATER_RADIANCE, WATER_RAY_ID] {
        f.u8(slot);
        f.u32(dword);
    }
    f.list(WATER_FALLBACK_LOADS, |f, &offset| f.usize(offset));
    true
}

fn feed_code(f: &mut Feed, len: usize, fnv: u64) -> bool {
    let mut any = feed_replacements(f, code_rules_for(len, fnv));
    // [`LDS_BYTES`], by the same code
    if let Some(bytes) = lds_rule(len, fnv) {
        f.u64(10);
        f.u32(bytes);
        any = true;
    }
    any
}

fn feed_replacements(f: &mut Feed, rules: impl Iterator<Item = &'static Code>) -> bool {
    let mut any = false;
    for rule in rules {
        let Code { len, fnv, from, to, words, every_host } = rule;
        f.u64(1);
        f.usize(*len);
        f.u64(*fnv);
        f.usize(*from);
        f.usize(*to);
        f.list(words, |f, &w| f.u32(w));
        f.bool(*every_host);
        any = true;
    }
    any
}

/// The encoding [`rules_for`] digests: every number as 8 bytes little-endian, a list with its
/// length first, a choice by a number of its own.
pub(super) struct Feed(blake3::Hasher);

impl Feed {
    pub(super) fn u64(&mut self, v: u64) {
        self.0.update(&v.to_le_bytes());
    }

    pub(super) fn usize(&mut self, v: usize) {
        self.u64(v as u64);
    }

    pub(super) fn u32(&mut self, v: u32) {
        self.u64(u64::from(v));
    }

    pub(super) fn u8(&mut self, v: u8) {
        self.u64(u64::from(v));
    }

    pub(super) fn bool(&mut self, v: bool) {
        self.u64(u64::from(v));
    }

    pub(super) fn reg(&mut self, r: Reg) {
        match r {
            Reg::S(n) => {
                self.u64(0);
                self.u8(n);
            }
            Reg::Scc => self.u64(1),
            Reg::V(n) => {
                self.u64(2);
                self.u8(n);
            }
        }
    }

    pub(super) fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        self.usize(items.len());
        for item in items {
            each(self, item);
        }
    }

    pub(super) fn bytes(&mut self, v: &[u8]) {
        self.usize(v.len());
        self.0.update(v);
    }
}

#[cfg(test)]
mod reflection_tests;

#[cfg(test)]
mod sun_tile_tests;

#[cfg(test)]
mod water_fallback_tests {
    use super::*;
    use crate::{ResourceType, RootType, UsedResource};

    #[test]
    fn only_two_five_tap_searches_are_guarded_and_keyed() {
        let mut expected = Feed(blake3::Hasher::new());
        expected.u64(18);
        expected.u32(0x2000_0000);
        for dword in [104, 48] {
            expected.u8(1);
            expected.u32(dword);
        }
        expected.usize(10);
        for base in [0x12244, 0x1246c] {
            for delta in [0, 0x50, 0x8c, 0xd0, 0x128] {
                let offset = base + delta;
                assert!(water_fallback_load(0x9a33_a94e_2820_9a2f, offset));
                assert!(!water_fallback_load(WATER_RESOLVE ^ 1, offset));
                expected.usize(offset);
            }
        }
        assert!(!water_fallback_load(WATER_RESOLVE, 0x112bc)); // depth-guided tap
        assert!(!water_fallback_load(WATER_RESOLVE, 0x127b8)); // history input
        let mut actual = Feed(blake3::Hasher::new());
        assert!(!feed_water_fallback(&mut actual, WATER_RESOLVE ^ 1));
        assert!(feed_water_fallback(&mut actual, WATER_RESOLVE));
        assert_eq!(actual.0.finalize(), expected.0.finalize());
    }

    #[test]
    fn ray_id_requires_the_matching_table_and_texture_view() {
        let id = UsedResource {
            kind: ResourceType::Srv,
            root: RootType::Table,
            table_offset_dwords: 48,
            lower_bound: 6,
            stride: 0,
            dwords: 8,
            user_data: 4,
            slot: 1,
        };
        let color = Some((1, 104));
        assert!(water_ray_load(WATER_RESOLVE, Some((1, 48))));
        assert!(!water_ray_load(WATER_RESOLVE ^ 1, Some((1, 48))));
        for wrong in [None, Some((2, 48)), Some((1, 40)), color] {
            assert!(!water_ray_load(WATER_RESOLVE, wrong));
        }
        assert_eq!(water_ray_view(color, 4, &[id]), Some((1, 48)));
        for wrong in [None, Some((2, 104)), Some((1, 96))] {
            assert_eq!(water_ray_view(wrong, 4, &[id]), None);
        }
        assert_eq!(water_ray_view(color, 4, &[]), None);
        for wrong in [
            UsedResource { slot: 2, ..id },
            UsedResource { user_data: 5, ..id },
            UsedResource { table_offset_dwords: 56, ..id },
            UsedResource { root: RootType::Descriptor, ..id },
            UsedResource { kind: ResourceType::Uav, ..id },
            UsedResource { dwords: 4, ..id },
        ] {
            assert_eq!(water_ray_view(color, 4, &[wrong]), None);
        }
    }
}

#[cfg(test)]
mod loops_open_tests {
    use super::*;

    /// The nine tiled shadow programs that leave the cautious stall guard out.
    const SHADOWS: [u64; 9] = [
        0xd7db57731ada919b,
        0xb4b0427232707598,
        0xabd7a22106898c66,
        0xf133e35efed2a48a,
        0x20b78ee12ecdb57d,
        0xce79e9eba7ae0348,
        0xfa0bd10a35bfef3c,
        0x922e1d0ee1e19a85,
        0xbe6ce5d849d51127,
    ];

    /// CS_TV_Tiled, the water program the cautious guard was written for.
    const WATER: u64 = 0x5dc3b25986622949;

    #[test]
    fn the_table_holds_the_nine_shadow_programs_and_nothing_else() {
        let mut table = LOOPS_OPEN.to_vec();
        table.sort_unstable();
        let mut shadows = SHADOWS.to_vec();
        shadows.sort_unstable();
        assert_eq!(table, shadows);
    }

    #[test]
    fn every_shadow_program_is_also_stripped_gone() {
        // The table only narrows STRIPPED_GONE: a program outside it never reaches the guard.
        for h in SHADOWS {
            assert!(stripped_gone_of(h), "{h:#018x}");
        }
    }

    #[test]
    fn the_water_program_keeps_the_cautious_guard() {
        // It is stripped like the shadows, so only this table keeps the guard on for it.
        assert!(stripped_gone_of(WATER));
        assert!(!LOOPS_OPEN.contains(&WATER));
    }
}

#[cfg(test)]
mod wide_tiles_audit {
    use super::*;

    // Two readers extract coordinates and flags in separate stretches.
    // Compare byte ranges by stored code key, including siblings in this table.
    #[test]
    fn the_wide_tiles_table_is_well_formed_and_clear_of_the_other_tables() {
        let writers = WIDE_TILES.iter().filter(|t| t.role == TileRole::Writer).count();
        assert_eq!((writers, WIDE_TILES.len() - writers), (2, 34));
        let mut programs = std::collections::HashSet::new();
        for (i, tile) in WIDE_TILES.iter().enumerate() {
            let c = &tile.code;
            programs.insert((c.len, c.fnv));
            assert!(c.every_host);
            assert!(c.from < c.to && c.to <= c.len);
            assert_eq!(c.from % 4, 0);
            assert_eq!(c.to - c.from, std::mem::size_of_val(c.words));

            // Lowering uses container IDs, not the FNV of the stored code.
            // These sample offsets and wave bodies are disjoint even without
            // filtering by program. Rounded point samples replace no bytes.
            for &(_, offset) in CUBE_ARRAYS {
                assert!(!(c.from..c.to).contains(&offset));
            }
            for &(_, from, to) in LOCAL_WAVE_BODY {
                assert!(c.to <= from || to <= c.from);
            }

            for other in CODE
                .iter()
                .chain(SUN_TILE_PACK)
                .chain(WATER_TAPS)
                .chain(WIDE_TILES[..i].iter().map(|t| &t.code))
            {
                if (c.len, c.fnv) == (other.len, other.fnv) {
                    assert!(
                        c.to <= other.from || other.to <= c.from,
                        "program {:#x}:{:#x}: {:#x}..{:#x} overlaps {:#x}..{:#x}",
                        c.len, c.fnv, c.from, c.to, other.from, other.to
                    );
                }
            }
        }
        assert_eq!(programs.len(), 34);
    }

    #[test]
    fn both_wave_sizes_apply_and_key_every_wide_tile_site() {
        let check = || {
            for tile in WIDE_TILES {
                let c = &tile.code;
                let active = code_rules_for(c.len, c.fnv);
                assert_eq!(active.filter(|r| r.from == c.from && r.words == c.words).count(), 1);
                let mut key = Feed(blake3::Hasher::new());
                assert!(feed_code(&mut key, c.len, c.fnv));
                assert!(wide_tile_rules(c.len, c.fnv ^ 1).next().is_none());
                assert!(wide_tile_rules(c.len + 4, c.fnv).next().is_none());
            }
        };
        crate::with_translation_setting(&super::super::lower::TEST_HOST_WAVE32, Some(true), check);
        super::super::lower::with_lane_pairs(check);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_classifiers_are_typed_only_for_amd_or_when_asked() {
        for amd in [false, true] {
            for (value, enabled) in [
                (None, amd),
                (Some("invalid"), amd),
                (Some("0"), false),
                (Some(" off "), false),
                (Some("1"), true),
                (Some(" On "), true),
            ] {
                let uint = lighting_override(value).unwrap_or(amd);
                for hash in [0x9991e29feaa26e3e, 0x67353810417f6c19, 0x4e9b58cc637d9272] {
                    assert_eq!(classifier_flags(hash, uint), enabled.then_some((4, 480)));
                }
                assert_eq!(classifier_flags(0x9991e29feaa26e3f, uint), None);
            }
        }
    }

    #[test]
    fn the_sampling_rules_reach_the_lowering_of_their_programs_alone() {
        assert_eq!(CUBE_ARRAYS.len(), 6);
        for &(h, offset) in CUBE_ARRAYS {
            assert_eq!(lowering_of(h).cube_array_sample, cube_arrays_on().then_some(offset));
        }
        let atlas = 0x52a8_6f2c_41d1_882b;
        assert_eq!(lowering_of(atlas).rounded_points, rounded_point_samples_on());
        for h in [0xfd67_a8f1_ed9d_bd52, 0x99c7_7b68_6a2d_332c] {
            assert!(lowering_of(h).bounded_scalar_reads);
        }
        assert_eq!(lowering_of(atlas ^ 1), Lowering::default());
        assert_eq!(lowering_of(0), Lowering::default());
    }

    /// Each program once per table: of a hash [`TABLE`], [`WHOLE`] or [`OWN_BARRIERS`] names
    /// twice only the first entry would be read, and a list that names one twice holds a copy
    /// meant for another program. ([`CODE`] may hold several stretches of one program's code.)
    /// The tables are grouped by program family, not sorted; lookups and [`rules_for`] do not
    /// depend on the order.
    #[test]
    fn shadow_bodies_only_apply_on_wave32() {
        assert_eq!(LOCAL_WAVE_BODY.len(), 3);
        for &(h, from, to) in LOCAL_WAVE_BODY {
            assert_eq!(rule_of(h), Some(Rule::WaveWide));
            crate::with_translation_setting(&super::super::lower::TEST_HOST_WAVE32, Some(true), || {
                assert_eq!(lowering_of(h).local_wave_body, local_wave_body_on().then_some((from, to)));
            });
            super::super::lower::with_lane_pairs(|| assert_eq!(lowering_of(h).local_wave_body, None));
        }
        assert_eq!(lowering_of(0).local_wave_body, None);
    }

    #[test]
    fn tables_name_each_program_once() {
        let tables: [(&str, Vec<u64>); 16] = [
            ("BOUNDED_SCALAR_READS", BOUNDED_SCALAR_READS.to_vec()),
            ("CUBE_ARRAYS", CUBE_ARRAYS.iter().map(|e| e.0).collect()),
            ("LOCAL_WAVE_BODY", LOCAL_WAVE_BODY.iter().map(|e| e.0).collect()),
            ("ROUNDED_POINT_SAMPLES", ROUNDED_POINT_SAMPLES.to_vec()),
            ("TABLE", TABLE.iter().map(|e| e.0).collect()),
            ("WHOLE", WHOLE.iter().map(|e| e.0).collect()),
            ("OWN_BARRIERS", OWN_BARRIERS.iter().map(|e| e.0).collect()),
            ("IDLE_LDS_READS", IDLE_LDS_READS.to_vec()),
            ("ALIKE", ALIKE.to_vec()),
            ("HALF_WAVE_LDS", HALF_WAVE_LDS.to_vec()),
            ("BATCHED_LANE_READS", BATCHED_LANE_READS.to_vec()),
            ("COUNTED_VIEWS", COUNTED_VIEWS.to_vec()),
            ("CHOSEN_SAMPLERS", CHOSEN_SAMPLERS.to_vec()),
            ("ORDERED_VIEWS", ORDERED_VIEWS.to_vec()),
            ("EXCHANGED_ADDS", EXCHANGED_ADDS.to_vec()),
            ("STRIPPED_GONE", STRIPPED_GONE.to_vec()),
        ];
        for (name, table) in tables {
            let mut seen = std::collections::HashSet::new();
            let twice: Vec<String> = table
                .iter()
                .filter(|&&h| !seen.insert(h))
                .map(|h| format!("{h:016x}"))
                .collect();
            assert!(twice.is_empty(), "{name} names {twice:?} more than once");
        }
    }

    #[test]
    fn scoped_and_core_sources_are_disjoint_and_unparsed_rules_stay_empty() {
        let core = crate::sources();
        let scoped = crate::scoped_sources();
        let aux = crate::aux_sources();
        assert!(!core.is_empty());
        assert_eq!(scoped.len(), 8);
        assert_eq!(aux.len(), 9);
        for s in scoped {
            assert!(!core.contains(s), "scoped source leaked into core sources");
            assert!(!aux.contains(s), "scoped source overlapped aux sources");
        }
        for s in aux {
            assert!(!core.contains(s), "aux source leaked into core sources");
        }
        assert_eq!(rules_for(b"not-a-dxbc"), NO_RULES);
    }

    fn cs_program(wave64: bool, threads: [u32; 3]) -> crate::native::NativeProgram {
        crate::native::NativeProgram {
            stage: crate::native::HwStage::Cs,
            wave64,
            vgprs: 0,
            layout: Vec::new(),
            used: Vec::new(),
            io: crate::native::StageIo::Cs(crate::native::ComputeIo { rsrc2: 0, threads }),
            code: 0xBF81_0000u32.to_le_bytes().to_vec(),
        }
    }

    #[test]
    fn tag13_gate_respects_wave64_cs_threads_and_host() {
        const UNLISTED: u64 = 0xDEAD_BEEF_CAFE_0001;
        assert_eq!(rule_of(UNLISTED), None);
        for threads in [[64, 1, 1], [8, 8, 1], [128, 1, 1]] {
            let p = cs_program(true, threads);
            let mut tags = Vec::new();
            let d = rules_digest(UNLISTED, Some(&p), Rules::default(), true, Some(&mut tags));
            assert!(tags.contains(&13), "threads {threads:?} on wave32 host must emit tag 13");
            assert_ne!(d, NO_RULES);

            tags.clear();
            let d_off = rules_digest(UNLISTED, Some(&p), Rules::default(), false, Some(&mut tags));
            assert!(!tags.contains(&13), "wave64 host must not emit tag 13");
            assert_eq!(d_off, NO_RULES);
        }

        let small = cs_program(true, [32, 1, 1]);
        let mut tags = Vec::new();
        let d_small = rules_digest(UNLISTED, Some(&small), Rules::default(), true, Some(&mut tags));
        assert!(!tags.contains(&13));
        assert_eq!(d_small, NO_RULES);

        let w32 = cs_program(false, [64, 1, 1]);
        tags.clear();
        let _ = rules_digest(UNLISTED, Some(&w32), Rules::default(), true, Some(&mut tags));
        assert!(!tags.contains(&13));

        for stage in [crate::native::HwStage::Ps, crate::native::HwStage::Vs] {
            let mut gfx = cs_program(true, [64, 1, 1]);
            gfx.stage = stage;
            gfx.io = crate::native::StageIo::None;
            tags.clear();
            let _ = rules_digest(UNLISTED, Some(&gfx), Rules::default(), true, Some(&mut tags));
            assert!(!tags.contains(&13), "{stage:?} must not emit tag 13");
        }
    }

    #[test]
    fn tag13_includes_local_waves() {
        // `0x1aa247ed3653b616` has `Rule::LocalWaves` which falls back to `own_bits::find`.
        const H: u64 = 0x1aa247ed3653b616;
        assert_eq!(rule_of(H), Some(Rule::LocalWaves));
        let p = cs_program(true, [128, 1, 1]);
        let mut tags = Vec::new();
        let _ = rules_digest(H, Some(&p), Rules::default(), true, Some(&mut tags));
        assert!(tags.contains(&3));
        assert!(tags.contains(&13), "LocalWaves fallback must keep tag 13");
    }

    #[test]
    fn tag12_iff_alike() {
        let p = cs_program(true, [32, 1, 1]);
        let mut tags = Vec::new();
        let _ = rules_digest(ALIKE[0], Some(&p), Rules::default(), false, Some(&mut tags));
        assert!(tags.contains(&4));
        assert!(tags.contains(&12), "ALIKE entry must emit tag 12: {tags:?}");

        tags.clear();
        let _ = rules_digest(0xDEAD_BEEF_CAFE_0002, Some(&p), Rules::default(), false, Some(&mut tags));
        assert!(!tags.contains(&12));
    }

    #[test]
    fn tag11_iff_sites() {
        let h_site = super::super::sites::first_table_hash();
        let p = cs_program(false, [64, 1, 1]);
        let mut tags = Vec::new();
        let _ = rules_digest(h_site, Some(&p), Rules::default(), false, Some(&mut tags));
        assert!(
            tags.contains(&7) && tags.contains(&11) && tags.contains(&17),
            "sites entry must emit tags 7, 11, and 17: {tags:?}"
        );

        tags.clear();
        let _ = rules_digest(0xDEAD_BEEF_CAFE_0003, Some(&p), Rules::default(), false, Some(&mut tags));
        assert!(!tags.contains(&7) && !tags.contains(&11) && !tags.contains(&17));
    }

    #[test]
    fn tags_14_to_17_gate_by_rule_and_code_features() {
        let to_bytes = |words: &[u32]| -> Vec<u8> { words.iter().flat_map(|w| w.to_le_bytes()).collect() };
        const UNLISTED: u64 = 0xDEAD_BEEF_CAFE_0004;

        // Tag 14: Rule::LanePairs only on wave64 CS targeting wave32 host.
        let h_pairs = WHOLE
            .iter()
            .find(|(_, r)| *r == Rule::LanePairs)
            .expect("LanePairs rule entry")
            .0;
        let cs64 = cs_program(true, [64, 1, 1]);
        let mut tags = Vec::new();
        let _ = rules_digest(h_pairs, Some(&cs64), Rules::default(), true, Some(&mut tags));
        assert!(tags.contains(&14), "LanePairs wave64 CS on wave32 must emit tag 14: {tags:?}");
        tags.clear();
        let _ = rules_digest(h_pairs, Some(&cs64), Rules::default(), false, Some(&mut tags));
        assert!(!tags.contains(&14), "wave64 host must not emit tag 14: {tags:?}");

        // Tag 15: BVH opcode (`image_bvh64_intersect_ray`: MIMG op 0xE7 => bit 7 in bit 0).
        let mut p_bvh = cs_program(false, [64, 1, 1]);
        p_bvh.code = to_bytes(&[0xF000_0000 | (0x67u32 << 18) | 1, 0x0000_0000, 0xBF81_0000]);
        tags.clear();
        let _ = rules_digest(UNLISTED, Some(&p_bvh), Rules::default(), false, Some(&mut tags));
        assert!(tags.contains(&15) && !tags.contains(&16) && !tags.contains(&17), "{tags:?}");

        // Tag 16: v_perm_b32 / v_movrel*.
        let mut p_perm = cs_program(false, [64, 1, 1]);
        p_perm.code = to_bytes(&[0xD400_0000 | (0x344 << 16), 0x0402_0000, 0xBF81_0000]);
        tags.clear();
        let _ = rules_digest(UNLISTED, Some(&p_perm), Rules::default(), false, Some(&mut tags));
        assert!(tags.contains(&16) && !tags.contains(&15) && !tags.contains(&17), "{tags:?}");

        // Tag 17: backward branch.
        let mut p_loop = cs_program(false, [64, 1, 1]);
        p_loop.code = to_bytes(&[0x0600_0200, 0xBF82_FFFE, 0xBF81_0000]);
        tags.clear();
        let _ = rules_digest(UNLISTED, Some(&p_loop), Rules::default(), false, Some(&mut tags));
        assert!(tags.contains(&17) && !tags.contains(&15) && !tags.contains(&16), "{tags:?}");

        // None program fails closed on code feature tags (15..=17).
        tags.clear();
        let _ = rules_digest(UNLISTED, None, Rules::default(), false, Some(&mut tags));
        assert!(tags.contains(&15) && tags.contains(&16) && tags.contains(&17), "{tags:?}");
    }

    #[test]
    fn flipping_each_scoped_digest_changes_only_matching_programs() {
        let to_bytes = |words: &[u32]| -> Vec<u8> { words.iter().flat_map(|w| w.to_le_bytes()).collect() };
        const UNLISTED: u64 = 0xDEAD_BEEF_CAFE_0011;
        let h_site = super::super::sites::first_table_hash();
        let h_alike = ALIKE[0];
        let h_pairs = WHOLE.iter().find(|(_, r)| *r == Rule::LanePairs).unwrap().0;

        let p_plain = cs_program(false, [64, 1, 1]);
        let p_own_off = cs_program(true, [32, 1, 1]);
        let p_own_on = cs_program(true, [64, 1, 1]);
        let p_pairs = {
            let mut p = cs_program(true, [32, 1, 1]);
            p.code = vec![0x00, 0x00, 0x81, 0xBF]; // s_endpgm
            p
        };
        let mut p_bvh = cs_program(false, [64, 1, 1]);
        p_bvh.code = to_bytes(&[0xF000_0000 | (0x67u32 << 18) | 1, 0x0000_0000, 0xBF81_0000]);
        let mut p_perm = cs_program(false, [64, 1, 1]);
        p_perm.code = to_bytes(&[0xD400_0000 | (0x344 << 16), 0x0402_0000, 0xBF81_0000]);
        let mut p_loop = cs_program(false, [64, 1, 1]);
        p_loop.code = to_bytes(&[0x0600_0200, 0xBF82_FFFE, 0xBF81_0000]);

        let base: [[u8; 32]; 8] = std::array::from_fn(|i| [0x10 + i as u8; 32]);
        let eval = |d: &[[u8; 32]; 8]| -> Vec<[u8; 32]> {
            vec![
                rules_digest_with_scoped(h_site, Some(&p_plain), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
                rules_digest_with_scoped(h_alike, Some(&p_own_off), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
                rules_digest_with_scoped(UNLISTED, Some(&p_own_on), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
                rules_digest_with_scoped(h_pairs, Some(&p_pairs), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
                rules_digest_with_scoped(UNLISTED, Some(&p_bvh), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
                rules_digest_with_scoped(UNLISTED, Some(&p_perm), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
                rules_digest_with_scoped(UNLISTED, Some(&p_loop), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
                rules_digest_with_scoped(UNLISTED, Some(&p_plain), Rules::default(), true, &d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7], None),
            ]
        };

        let ref_out = eval(&base);
        // Expected changed indices when each scoped module digest flips:
        // 0:rayquery -> [0], 1:sites/plan -> [0], 2:alike -> [1], 3:own_bits -> [2],
        // 4:pairs -> [3], 5:intersect -> [4], 6:perm -> [5], 7:counted -> [0, 6]
        let expected: [&[usize]; 8] = [&[0], &[0], &[1], &[2], &[3], &[4], &[5], &[0, 6]];
        for (slot, want_changed) in expected.iter().enumerate() {
            let mut mutated = base;
            mutated[slot][0] ^= 1;
            let got = eval(&mutated);
            for (idx, (g, r)) in got.iter().zip(ref_out.iter()).enumerate() {
                assert_eq!(
                    g != r,
                    want_changed.contains(&idx),
                    "slot {slot} flip mismatched at program index {idx}"
                );
            }
        }
    }

    /// #3683's three-bucket flip test, kept beside #3875's eight-bucket one (merge of
    /// both): the other five scoped digests are held fixed.
    #[test]
    fn flipping_rayquery_alike_own_bits_changes_only_matching_programs() {
        const UNLISTED: u64 = 0xDEAD_BEEF_CAFE_0010;
        let h_site = super::super::sites::first_table_hash();
        let h_alike = ALIKE[0];
        let p_w32 = cs_program(false, [64, 1, 1]);
        let p_own_off = cs_program(true, [32, 1, 1]);
        let p_own_on = cs_program(true, [64, 1, 1]);

        let d_rq0 = [0x11u8; 32];
        let d_al0 = [0x22u8; 32];
        let d_ob0 = [0x33u8; 32];
        let flip = |mut d: [u8; 32]| {
            d[0] ^= 1;
            d
        };
        let compute = |h, p: &crate::native::NativeProgram, hw32, rq: &[u8; 32], al: &[u8; 32], ob: &[u8; 32]| {
            let k = [0x44u8; 32];
            rules_digest_with_scoped(h, Some(p), Rules::default(), hw32, rq, &k, al, ob, &k, &k, &k, &k, None)
        };
        let baseline = [
            compute(h_site, &p_w32, true, &d_rq0, &d_al0, &d_ob0),
            compute(h_alike, &p_own_off, true, &d_rq0, &d_al0, &d_ob0),
            compute(UNLISTED, &p_own_on, true, &d_rq0, &d_al0, &d_ob0),
            compute(UNLISTED, &p_w32, true, &d_rq0, &d_al0, &d_ob0),
        ];

        let after_rq = [
            compute(h_site, &p_w32, true, &flip(d_rq0), &d_al0, &d_ob0),
            compute(h_alike, &p_own_off, true, &flip(d_rq0), &d_al0, &d_ob0),
            compute(UNLISTED, &p_own_on, true, &flip(d_rq0), &d_al0, &d_ob0),
            compute(UNLISTED, &p_w32, true, &flip(d_rq0), &d_al0, &d_ob0),
        ];
        assert_ne!(after_rq[0], baseline[0]);
        assert_eq!(after_rq[1..], baseline[1..]);

        let after_al = [
            compute(h_site, &p_w32, true, &d_rq0, &flip(d_al0), &d_ob0),
            compute(h_alike, &p_own_off, true, &d_rq0, &flip(d_al0), &d_ob0),
            compute(UNLISTED, &p_own_on, true, &d_rq0, &flip(d_al0), &d_ob0),
            compute(UNLISTED, &p_w32, true, &d_rq0, &flip(d_al0), &d_ob0),
        ];
        assert_ne!(after_al[1], baseline[1]);
        assert_eq!(after_al[0], baseline[0]);
        assert_eq!(after_al[2..], baseline[2..]);

        let after_ob = [
            compute(h_site, &p_w32, true, &d_rq0, &d_al0, &flip(d_ob0)),
            compute(h_alike, &p_own_off, true, &d_rq0, &d_al0, &flip(d_ob0)),
            compute(UNLISTED, &p_own_on, true, &d_rq0, &d_al0, &flip(d_ob0)),
            compute(UNLISTED, &p_w32, true, &d_rq0, &d_al0, &flip(d_ob0)),
        ];
        assert_ne!(after_ob[2], baseline[2]);
        assert_eq!(after_ob[..2], baseline[..2]);
        assert_eq!(after_ob[3], baseline[3]);

        let w64_base = compute(UNLISTED, &p_own_on, false, &d_rq0, &d_al0, &d_ob0);
        let w64_flip = compute(UNLISTED, &p_own_on, false, &d_rq0, &d_al0, &flip(d_ob0));
        assert_eq!(w64_flip, w64_base);
    }

    #[test]
    fn digest_injective_over_tables() {
        let mut all_hashes: Vec<u64> = WHOLE
            .iter()
            .map(|e| e.0)
            .chain(OWN_BARRIERS.iter().map(|e| e.0))
            .chain(IDLE_LDS_READS.iter().copied())
            .chain(ALIKE.iter().copied())
            .chain(HALF_WAVE_LDS.iter().copied())
            .chain(BATCHED_LANE_READS.iter().copied())
            .chain(COUNTED_VIEWS.iter().copied())
            .chain(CHOSEN_SAMPLERS.iter().copied())
            .chain(ORDERED_VIEWS.iter().copied())
            .chain(EXCHANGED_ADDS.iter().copied())
            .chain(STRIPPED_GONE.iter().copied())
            .chain([WATER_RESOLVE])
            .chain(BOUNDED_SCALAR_READS.iter().copied())
            .chain(CUBE_ARRAYS.iter().map(|e| e.0))
            .chain(ROUNDED_POINT_SAMPLES.iter().copied())
            .chain(super::super::sites::table_hashes())
            .collect();
        all_hashes.sort_unstable();
        all_hashes.dedup();

        let site_digest = |h: u64| -> Option<[u8; 32]> {
            let mut f = Feed(blake3::Hasher::new());
            super::super::sites::feed(h, &mut f).then(|| *f.0.finalize().as_bytes())
        };
        let mut rows: Vec<(u64, [u8; 32])> = all_hashes
            .into_iter()
            .map(|h| (h, rules_digest(h, None, Rules::default(), false, None)))
            .collect();
        for i in 0..rows.len() {
            for j in (i + 1)..rows.len() {
                let (h1, d1) = rows[i];
                let (h2, d2) = rows[j];
                let eq_vals = rule_of(h1) == rule_of(h2)
                    && lowering_of(h1) == lowering_of(h2)
                    && idle_lds_reads_of(h1) == idle_lds_reads_of(h2)
                    && stripped_gone_of(h1) == stripped_gone_of(h2)
                    && LOOPS_OPEN.contains(&h1) == LOOPS_OPEN.contains(&h2)
                    && site_digest(h1) == site_digest(h2);
                assert_eq!(d1 == d2, eq_vals, "digest equality mismatch for {h1:#018x} vs {h2:#018x}");
            }
        }
        rows.clear();
    }
}
