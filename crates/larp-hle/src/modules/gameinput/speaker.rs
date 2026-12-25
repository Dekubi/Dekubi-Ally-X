//! The DualSense's speaker (`controller_speaker` in F10, `LARP_DS_SPEAKER`; off by default): the phone, voices
//! on it and the police radio, played as the console version does. From VODKA's `gameinput/speaker.rs`, itself
//! from Chris346logo/dualsense-ps5-parity (GPL-3.0-or-later), reduced to a pad on a USB cable.
//!
//! The title's output selector 6 is for sounds on the controller: a mono mix group `Pad`, made just before
//! `PadHaptics`. This build makes no such group and sends selector 6 where 2 goes, the main output. Here `Pad` is
//! made, and selector 6 goes to it while the pad's speaker plays. The police radio and a voice from the phone have
//! mono buses of their own, which are taken as they are mixed. The player of [`super::haptics`] puts it all on
//! channel 2 of the pad's USB audio, and the pad's reader ([`super::playstation`]) sets its output path.
//!
//! Sounds move only while exactly one DualSense is on a cable, its audio is open, it has said that no headphones
//! are in its jack, it took the report that turns its speaker on, and the last input came from a pad. Otherwise
//! they are on the main output, so that a call is never lost.
//!
//! shortcut: scripted lines on processed speech buses stay on the main output; VODKA tells which of them are over
//! the phone by following every line and voice (its `speaker::phone`), port that when they are missed.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::haptics::{FRAME, GROUP_BUFFERS, GROUP_CHANNELS, GROUP_COUNT, GROUP_SIZE, GROUPS, MANAGER};

/// The call to `PadHaptics`' maker in the audio set-up, and the maker.
const MAKERS_CALL: usize = 0x1d2_dd9d;
const MAKERS_CALL_BYTES: [u8; 5] = [0xe8, 0x2e, 0x52, 0xf8, 0x03];
const PAD_HAPTICS_MAKER: usize = 0x5cb_2fd0;
/// The mix manager's group maker and its registration.
const MAKE_GROUP: usize = 0x180_e380;
const REGISTER_GROUP: usize = 0x58f_baa0;
/// In the manager: the room for groups, and the registered groups' count.
const GROUP_ROOM: usize = 0x10;
const REGISTERED: usize = 0x12d0;
const REGISTER_ROOM: u32 = 18;
/// The groups the title still makes in its set-up from here. It does not check for room.
const TITLES_OWN: u32 = 3;
/// The routing's fallback, `mov edi, 2` (the voice's selector 6 made 2).
const FALLBACK: usize = 0x4de_69cf;
const FALLBACK_BYTES: [u8; 5] = [0xbf, 0x02, 0x00, 0x00, 0x00];
/// The selector's group lookup and its call in the routing.
const LOOKUP: usize = 0x4de_7250;
const LOOKUP_CALL: usize = 0x4de_6ab3;
const LOOKUP_CALL_BYTES: [u8; 5] = [0xe8, 0x98, 0x07, 0x00, 0x00];
/// The routing's `je` to its selector-6 case, and the case.
const SELECTOR_6: usize = 0x4de_6bc0;
const SELECTOR_6_BYTES: [u8; 6] = [0x0f, 0x84, 0xf6, 0x03, 0x00, 0x00];
const SELECTOR_6_CASE: usize = 0x4de_6fbc;
/// The title's send to one channel: group (ecx), gain (xmm1), the voice's sends (r8), channel (r9d).
const SEND: usize = 0x4de_7800;
const SEND_ENTRY: [u8; 8] = [0x48, 0x83, 0xec, 0x48, 0x83, 0xf9, 0xff, 0x74];
/// Its send with the voice's pan: group (ecx), gain (xmm1), pan (r8), the voice's sends (r9).
const PAN_SEND: usize = 0x4de_7060;
const PAN_SEND_ENTRY: [u8; 8] = [0x83, 0xf9, 0xff, 0x74, 0x3d, 0xc4, 0xe2, 0x79];
/// The buses' indices among the mix groups (u16 globals): the police radio heard directly, which sends to the one
/// heard from a place, and a voice from the phone. The last two's are checked by the code that stores them.
const SCANNER_DIRECT_ID: usize = 0xaa3_692e;
const SCANNER_ID: usize = 0xaa3_6930;
const HANDSET_ID: usize = 0xaa3_693e;
const SCANNER_STORE: usize = 0x5cb_288f;
const SCANNER_STORE_BYTES: [u8; 7] = [0x66, 0x89, 0x05, 0x9a, 0x40, 0xd8, 0x04];
const HANDSET_STORE: usize = 0x5cb_2f18;
const HANDSET_STORE_BYTES: [u8; 7] = [0x66, 0x89, 0x05, 0x1f, 0x3a, 0xd8, 0x04];
/// The routing's selector for a voice from the phone.
const HANDSET_SELECTOR: u32 = 0x5a;

/// The gain the title's own send to `Pad` has.
const GAIN: f32 = 2.0;
/// The most samples kept waiting (50 ms), and how many a sound starts with (16 ms): the mixer comes in bursts.
const BACKLOG: usize = 2400;
const START: usize = 3 * FRAME;

/// 0 off, 1 the controller alone, 2 the main output as well.
static MODE: AtomicU8 = AtomicU8::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// `Pad` and its index; not -1 before it is made, which is the title's "no group".
static GROUP: AtomicUsize = AtomicUsize::new(0);
static GROUP_ID: AtomicI32 = AtomicI32::new(i32::MIN);
/// 1 while sounds go to the pad. While 0 the title's routing is its own.
static ROUTED: AtomicU32 = AtomicU32::new(0);
/// 1 while a sound for `Pad` also goes to the main output.
static MAIN_TOO: AtomicU32 = AtomicU32::new(0);
static LOOKUP_AT: AtomicUsize = AtomicUsize::new(0);
static SEND_AT: AtomicUsize = AtomicUsize::new(0);
static PAN_SEND_AT: AtomicUsize = AtomicUsize::new(0);
static CASE_AT: AtomicUsize = AtomicUsize::new(0);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// F10's choice. The first call is before the title runs and places the hooks if the speaker is on.
pub(crate) fn ask(value: Option<f64>) {
    let mode = value.unwrap_or(0.0) as u8;
    MODE.store(mode, Ordering::Relaxed);
    lock(&PADS).publish();
    #[cfg(windows)]
    {
        static FIRST: std::sync::Once = std::sync::Once::new();
        FIRST.call_once(|| {
            if mode == 0 {
                return;
            }
            let Some(base) = crate::runtime::main_image() else { return };
            // SAFETY: the mapped title image; the settings are first read before the title runs.
            match unsafe { install(base, crate::runtime::image_size(base)) } {
                Ok(()) => tracing::info!("controller speaker: ready, waits for a DualSense on USB"),
                Err(e) => tracing::warn!("controller speaker: not hooked, {e}; its sounds stay on the main output"),
            }
        });
    }
}

/// # Safety
/// The title image of `size` bytes is mapped at `base` and no title code runs yet.
#[cfg(windows)]
unsafe fn install(base: usize, size: usize) -> Result<(), String> {
    if !super::haptics::is_hooked() {
        return Err("it needs the vibration's mixer hook (LARP_DS_HAPTICS)".into());
    }
    // Every site is compared before any is written.
    let sites: [(usize, &[u8]); 8] = [
        (MAKERS_CALL, &MAKERS_CALL_BYTES),
        (FALLBACK, &FALLBACK_BYTES),
        (LOOKUP_CALL, &LOOKUP_CALL_BYTES),
        (SELECTOR_6, &SELECTOR_6_BYTES),
        (SEND, &SEND_ENTRY),
        (PAN_SEND, &PAN_SEND_ENTRY),
        (SCANNER_STORE, &SCANNER_STORE_BYTES),
        (HANDSET_STORE, &HANDSET_STORE_BYTES),
    ];
    for (rva, bytes) in sites {
        // SAFETY: mapped code, inside the image.
        if rva + bytes.len() > size
            || unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != bytes
        {
            return Err(format!("title+{rva:#x} is not the expected code"));
        }
    }
    BASE.store(base, Ordering::Release);
    LOOKUP_AT.store(base + LOOKUP, Ordering::Release);
    SEND_AT.store(base + SEND, Ordering::Release);
    PAN_SEND_AT.store(base + PAN_SEND, Ordering::Release);
    CASE_AT.store(base + SELECTOR_6_CASE, Ordering::Release);
    lock(&MIX).queue.reserve(BACKLOG + FRAME);
    // One that fails leaves the ones before it as the title's own code: nothing is routed until all are in.
    // SAFETY: each site was compared above, and nothing runs yet.
    unsafe {
        larp_loader::call_site(base + MAKERS_CALL, &MAKERS_CALL_BYTES, make_groups as *const () as usize)
            .and_then(|()| larp_loader::call_stub(base + FALLBACK, &FALLBACK_BYTES, &fallback_stub()))
            .and_then(|()| {
                larp_loader::call_site(base + LOOKUP_CALL, &LOOKUP_CALL_BYTES, group_for as *const () as usize)
            })
            .and_then(|()| {
                larp_loader::jump_site(base + SELECTOR_6, &SELECTOR_6_BYTES, selector_6 as *const () as usize)
            })
            .map_err(|e| e.to_string())?;
    }
    INSTALLED.store(true, Ordering::Release);
    Ok(())
}

/// In place of `mov edi, 2`: 6, the voice's own selector, while [`ROUTED`]. Leaves every other register and the
/// flags as they were.
#[cfg(windows)]
fn fallback_stub() -> Vec<u8> {
    let mut code = vec![0x50, 0x9c, 0x48, 0xb8]; // push rax; pushfq; mov rax, &ROUTED
    code.extend_from_slice(&(&raw const ROUTED as u64).to_le_bytes());
    code.extend_from_slice(&[0x83, 0x38, 0x00]); // cmp dword [rax], 0
    code.extend_from_slice(&FALLBACK_BYTES); // mov edi, 2
    code.extend_from_slice(&[0x74, 0x05]); // je +5
    code.extend_from_slice(&[0xbf, 0x06, 0x00, 0x00, 0x00]); // mov edi, 6
    code.extend_from_slice(&[0x9d, 0x58, 0xc3]); // popfq; pop rax; ret
    code
}

type MakeGroup = extern "system" fn(usize, *const u8, u32, u8, u8, i32) -> usize;
type RegisterGroup = extern "system" fn(usize, usize);

/// In place of the call to `PadHaptics`' maker: `Pad` first, as in the console version.
#[cfg(windows)]
extern "system" fn make_groups() {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: the title's mix manager in its audio set-up, on its thread, with its own functions.
    unsafe {
        if INSTALLED.load(Ordering::Acquire) {
            make_pad(
                *((base + MANAGER) as *const usize),
                std::mem::transmute::<usize, MakeGroup>(base + MAKE_GROUP),
                std::mem::transmute::<usize, RegisterGroup>(base + REGISTER_GROUP),
            );
        }
        std::mem::transmute::<usize, extern "system" fn()>(base + PAD_HAPTICS_MAKER)();
    }
}

/// Whether `Pad` fits beside the groups the title still makes.
fn has_room(made: u32, room: u32, registered: u32) -> bool {
    let after = |count: u32| count.saturating_add(1 + TITLES_OWN);
    after(made) <= room && after(registered) <= REGISTER_ROOM
}

/// # Safety
/// `manager` is the title's mix manager, or 0; `make` and `register` are its own.
unsafe fn make_pad(manager: usize, make: MakeGroup, register: RegisterGroup) {
    if manager == 0 {
        return;
    }
    // SAFETY: the manager's fields.
    unsafe {
        let count = |at: usize| *((manager + at) as *const u32);
        if !has_room(count(GROUP_COUNT), count(GROUP_ROOM), count(REGISTERED)) {
            return;
        }
        let group = make(manager, c"Pad".as_ptr().cast(), 1, 1, 0, -1);
        if let Some(id) = index(group, *((manager + GROUPS) as *const usize)) {
            register(manager, group);
            GROUP.store(group, Ordering::Release);
            GROUP_ID.store(id, Ordering::Release);
        }
    }
}

/// A group's index among the manager's groups.
fn index(group: usize, groups: usize) -> Option<i32> {
    let offset = group.checked_sub(groups).filter(|_| groups != 0)?;
    (offset % GROUP_SIZE == 0).then(|| i32::try_from(offset / GROUP_SIZE).ok()).flatten()
}

/// In place of the routing's call to the selector's group lookup.
#[cfg(windows)]
extern "system" fn group_for(engine: usize, selector: u32, flag: u32) -> i32 {
    if ROUTED.load(Ordering::Relaxed) != 0 {
        let id = GROUP_ID.load(Ordering::Relaxed);
        if selector == 6 && id >= 0 {
            return id;
        }
        // A voice from the phone also goes to its own bus, which the pad plays; its normal group gives way.
        if selector == HANDSET_SELECTOR
            && MAIN_TOO.load(Ordering::Relaxed) == 0
            // SAFETY: the mapped image.
            && let Some(id) = unsafe { group_id(BASE.load(Ordering::Relaxed), HANDSET_ID) }
        {
            return i32::from(id);
        }
    }
    // SAFETY: the lookup as it was, with its arguments.
    let original: extern "system" fn(usize, u32, u32) -> i32 =
        unsafe { std::mem::transmute(LOOKUP_AT.load(Ordering::Relaxed)) };
    original(engine, selector, flag)
}

/// The routing's selector-6 case, entered from its `je`: when the voice's group (r15d) is `Pad`, the title's send
/// to it at [`GAIN`], and with [`MAIN_TOO`] its send to the main output (group 0) with the voice's pan (in the
/// routing's frame, +0x50); then the case as it was. It uses only registers that the case sets before it reads
/// them (callee-saved: r14, r15, rbx, rdi, xmm6); the routing's frame holds the calls' 32 bytes and is aligned.
#[cfg(windows)]
#[unsafe(naked)]
extern "system" fn selector_6() {
    core::arch::naked_asm!(
        "cmp r15d, dword ptr [rip + {id}]",
        "jne 2f",
        "mov ecx, r15d",
        "vaddss xmm1, xmm6, xmm6",
        "mov r8, rdi",
        "xor r9d, r9d",
        "call qword ptr [rip + {send}]",
        "cmp dword ptr [rip + {main_too}], 0",
        "je 2f",
        "xor ecx, ecx",
        "vmovaps xmm1, xmm6",
        "lea r8, [rsp + 0x50]",
        "mov r9, rdi",
        "call qword ptr [rip + {pan_send}]",
        "2:",
        "jmp qword ptr [rip + {case}]",
        id = sym GROUP_ID,
        send = sym SEND_AT,
        main_too = sym MAIN_TOO,
        pan_send = sym PAN_SEND_AT,
        case = sym CASE_AT,
    )
}

/// The group index stored at `rva`, once the title has made the group.
unsafe fn group_id(base: usize, rva: usize) -> Option<u16> {
    // SAFETY: a global of the mapped image.
    let id = unsafe { std::ptr::read_volatile((base + rva) as *const u16) };
    (id != 0 && id != 0xffff).then_some(id)
}

/// A DualSense on a cable, as its reader knows it.
struct Reader {
    id: u64,
    /// Whether headphones are in its jack, once it has said.
    jack: Option<bool>,
    /// Whether it took the report that turns its speaker on.
    path: bool,
}

struct Pads {
    readers: Vec<Reader>,
    /// The player has the pad's USB audio open, and a pad gave the last input.
    playing: bool,
}

static PADS: Mutex<Pads> = Mutex::new(Pads { readers: Vec::new(), playing: false });

impl Pads {
    /// The one pad whose speaker is to be on. With two on cables it is not known whose audio is open.
    fn wanted(&self) -> Option<&Reader> {
        match &self.readers[..] {
            [one] if self.playing && one.jack == Some(false) => Some(one),
            _ => None,
        }
    }

    fn publish(&self) {
        let on = self.wanted().is_some_and(|r| r.path);
        MAIN_TOO.store(u32::from(MODE.load(Ordering::Relaxed) == 2), Ordering::Release);
        if ROUTED.swap(u32::from(on), Ordering::AcqRel) != u32::from(on) {
            *lock(&MIX) = Mix::new();
            tracing::info!(on, "controller speaker: phone and police radio on the pad");
        }
    }
}

/// The reader of the wired DualSense `id`, with every report that says whether headphones are in its jack:
/// whether its speaker is to be on.
pub(super) fn wants(id: u64, jack: Option<bool>) -> bool {
    if !INSTALLED.load(Ordering::Relaxed) {
        return false;
    }
    let mut pads = lock(&PADS);
    let at = pads.readers.iter().position(|r| r.id == id).unwrap_or_else(|| {
        pads.readers.push(Reader { id, jack: None, path: false });
        pads.readers.len() - 1
    });
    if jack.is_some() && pads.readers[at].jack != jack {
        pads.readers[at].jack = jack;
        pads.publish();
    }
    pads.wanted().is_some_and(|r| r.id == id)
}

/// Whether pad `id` has its speaker on now, as far as it took the report.
pub(super) fn path_set(id: u64, on: bool) {
    let mut pads = lock(&PADS);
    if let Some(r) = pads.readers.iter_mut().find(|r| r.id == id) {
        r.path = on;
        pads.publish();
    }
}

pub(super) fn gone(id: u64) {
    let mut pads = lock(&PADS);
    pads.readers.retain(|r| r.id != id);
    pads.publish();
}

/// The player, each turn: whether it has the pad's USB audio open.
pub(super) fn playing(open: bool) {
    if !INSTALLED.load(Ordering::Relaxed) {
        return;
    }
    let playing = open
        && MODE.load(Ordering::Relaxed) != 0
        && GROUP_ID.load(Ordering::Relaxed) >= 0
        && super::LAST_FROM_PAD.load(Ordering::Relaxed);
    let mut pads = lock(&PADS);
    if pads.playing != playing {
        pads.playing = playing;
        pads.publish();
    }
}

/// The output report's audio fields (SDL's `DS5EffectsState_t`), from its flags on: the speaker at the PS5's
/// volume with the output path on it, or the path given back.
pub(super) fn set_report(e: &mut [u8], on: bool) {
    const AUDIO_CONTROL: u8 = 0x80;
    const SPEAKER_VOLUME: u8 = 0x20;
    const PATH: u8 = 0x30;
    e[0] |= AUDIO_CONTROL;
    e[7] &= !PATH;
    if on {
        e[0] |= SPEAKER_VOLUME;
        e[5] = 0x64;
        e[7] |= PATH;
    }
}

/// What the mixer gives, as the player takes it. The groups come one after the other within a mixer frame: each
/// adds to `frame`, which goes to the queue when one of them comes again.
struct Mix {
    queue: VecDeque<f32>,
    frame: [f32; FRAME],
    seen: u8,
    at: Option<Instant>,
    /// Whether the sound now in the queue has begun to play.
    begun: bool,
    /// The limiter's level: it turns the mix down around its peaks, as cutting them off crackles.
    level: f32,
}

static MIX: Mutex<Mix> = Mutex::new(Mix::new());

impl Mix {
    /// Longer than between two mixer frames: a sound's last frame waits for nothing more.
    const LAST: Duration = Duration::from_millis(20);

    const fn new() -> Mix {
        Mix { queue: VecDeque::new(), frame: [0.0; FRAME], seen: 0, at: None, begun: false, level: 1.0 }
    }

    fn add(&mut self, from: u8, samples: &[f32], now: Instant) {
        if self.seen & from != 0 {
            self.flush();
        }
        for (sum, &s) in self.frame.iter_mut().zip(samples) {
            *sum += if s.is_finite() { s } else { 0.0 };
        }
        self.seen |= from;
        self.at = Some(now);
    }

    fn flush(&mut self) {
        let frame = std::mem::replace(&mut self.frame, [0.0; FRAME]);
        self.seen = 0;
        // Silence does not begin a sound.
        if !self.queue.is_empty() || frame.iter().any(|&s| s != 0.0) {
            self.queue.extend(frame);
            let over = self.queue.len().saturating_sub(BACKLOG);
            self.queue.drain(..over);
        }
    }

    /// How many samples there are to play. `dry`: the pad has nothing left to play.
    fn ready(&mut self, dry: bool, now: Instant) -> usize {
        let ended = self.at.is_some_and(|at| now.duration_since(at) > Self::LAST);
        if ended && self.seen != 0 {
            self.flush();
        }
        if self.queue.is_empty() {
            self.begun &= !dry;
        } else if ended || self.queue.len() >= START {
            self.begun = true;
        }
        if self.begun { self.queue.len() } else { 0 }
    }

    fn take(&mut self, out: &mut [f32]) {
        for (o, s) in out.iter_mut().zip(self.queue.drain(..)) {
            // Back up over some 80 ms.
            self.level += (1.0 - self.level) / (48_000.0 * 0.08);
            if s.abs() * self.level > 0.97 {
                self.level = 0.97 / s.abs();
            }
            *o = s * self.level;
        }
    }
}

/// Before the mixer's output step of every group.
///
/// # Safety
/// The title's group in its output step, on its mixer thread, with its image mapped.
pub(super) unsafe fn output(group: usize) {
    if ROUTED.load(Ordering::Relaxed) == 0 {
        return;
    }
    let both = MAIN_TOO.load(Ordering::Relaxed) != 0;
    // SAFETY: the title's globals, manager and group, alive while its mixer runs; the group's first channel
    // buffer holds FRAME floats, its own until the groups after it are mixed.
    unsafe {
        let base = BASE.load(Ordering::Relaxed);
        let is_pad = GROUP.load(Ordering::Relaxed) == group;
        let from = if is_pad {
            1
        } else {
            let manager = std::ptr::read_volatile((base + MANAGER) as *const usize);
            let Some(mine) = (manager != 0)
                .then(|| index(group, std::ptr::read_volatile((manager + GROUPS) as *const usize)))
                .flatten()
            else {
                return;
            };
            let is = |rva| group_id(base, rva).map(i32::from) == Some(mine);
            if is(SCANNER_ID) {
                2
            } else if is(HANDSET_ID) {
                4
            // Left as it is, it reaches the other one too.
            } else if !both && is(SCANNER_DIRECT_ID) {
                8
            } else {
                return;
            }
        };
        if *((group + GROUP_CHANNELS) as *const u32) == 0 {
            return;
        }
        let samples = *((group + GROUP_BUFFERS) as *const *mut f32);
        if samples.is_null() {
            return;
        }
        let samples = std::slice::from_raw_parts_mut(samples, FRAME);
        if is_pad {
            lock(&MIX).add(from, samples, Instant::now());
            return;
        }
        let louder: [f32; FRAME] = std::array::from_fn(|i| samples[i] * GAIN);
        lock(&MIX).add(from, &louder, Instant::now());
        // Silence for the main output, which reads the bus after this.
        if !both {
            samples.fill(0.0);
        }
    }
}

/// How many samples wait for the player. `dry`: the pad has nothing left to play.
pub(super) fn ready(dry: bool) -> usize {
    if !INSTALLED.load(Ordering::Relaxed) {
        return 0;
    }
    lock(&MIX).ready(dry, Instant::now())
}

/// Puts the next samples on channel 2, the speaker, of `out` (interleaved, `channels` channels).
pub(super) fn interleave(n: usize, channels: usize, out: &mut [f32]) {
    if channels < 4 || n == 0 {
        return;
    }
    let mut samples = vec![0.0; n];
    lock(&MIX).take(&mut samples);
    for (s, o) in samples.into_iter().zip(out.chunks_exact_mut(channels)) {
        o[1] = s;
    }
}

/// How many frames to take of the vibration's and the speaker's: they come from the same mixer frames, so
/// together, and one alone only while the other has none.
pub(super) fn together(haptics: usize, speaker: usize) -> usize {
    match (haptics, speaker) {
        (n, 0) | (0, n) => n,
        (h, s) => h.min(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_of_one_mixer_frame_play_together_and_the_last_is_not_kept() {
        let (mut mix, start) = (Mix::new(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        mix.add(1, &[0.0; FRAME], at(0));
        mix.add(1, &[0.1; FRAME], at(5));
        assert!(mix.queue.is_empty(), "silence begins nothing");
        mix.add(2, &[0.2; FRAME], at(5));
        for ms in [10, 15] {
            mix.add(1, &[0.1; FRAME], at(ms));
            mix.add(2, &[0.2; FRAME], at(ms));
        }
        assert_eq!(mix.queue.len(), 2 * FRAME);
        assert_eq!(mix.ready(true, at(16)), 0, "a sound starts with some in hand");
        assert_eq!(mix.ready(true, at(40)), 3 * FRAME, "its last frame comes along");
        let mut out = [0.0; 3 * FRAME];
        mix.take(&mut out);
        assert!(out.iter().all(|s| (s - 0.3).abs() < 1e-6));
        // Empty for a moment while the pad still plays: it goes on without a new start.
        assert_eq!(mix.ready(false, at(41)), 0);
        mix.add(1, &[0.1; FRAME], at(42));
        mix.add(1, &[0.1; FRAME], at(47));
        assert_eq!(mix.ready(false, at(47)), FRAME);
        for ms in 50..100 {
            mix.add(1, &[f32::NAN; FRAME], at(ms));
        }
        assert!(mix.queue.len() <= BACKLOG && mix.queue.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn loud_sounds_are_turned_down_and_not_cut_off() {
        let mut mix = Mix::new();
        mix.queue.extend([0.5, 2.0, 1.0]);
        let mut out = [0.0; 3];
        mix.take(&mut out);
        assert!((out[0] - 0.5).abs() < 1e-6 && (out[1] - 0.97).abs() < 1e-6);
        assert!((out[2] - 0.485).abs() < 1e-3, "{out:?}");
    }

    #[test]
    fn only_a_single_ready_pad_without_headphones_plays() {
        let reader = |id, jack, path| Reader { id, jack, path };
        let wanted = |playing, readers| Pads { readers, playing }.wanted().map(|r| r.id);
        assert_eq!(wanted(true, vec![reader(1, Some(false), false)]), Some(1));
        assert_eq!(wanted(false, vec![reader(1, Some(false), true)]), None);
        assert_eq!(wanted(true, vec![reader(1, Some(true), true)]), None);
        assert_eq!(wanted(true, vec![reader(1, None, true)]), None);
        assert_eq!(wanted(true, vec![reader(1, Some(false), true), reader(2, None, false)]), None);
        assert_eq!(wanted(true, vec![]), None);
    }

    #[test]
    fn the_report_sets_the_speaker_and_gives_its_path_back() {
        let mut e = [0u8; 32];
        set_report(&mut e, true);
        assert_eq!((e[0], e[5], e[7]), (0xa0, 0x64, 0x30));
        let mut e = [0u8; 32];
        e[0] = 0x03;
        set_report(&mut e, false);
        assert_eq!((e[0], e[5], e[7]), (0x83, 0, 0));
    }

    #[test]
    fn the_group_is_made_only_with_room_for_the_titles_own() {
        assert!(has_room(10, 14, 14));
        assert!(!has_room(11, 14, 14));
        assert!(!has_room(10, 14, 15));
        assert_eq!(index(0x1000 + 2 * GROUP_SIZE, 0x1000), Some(2));
        assert_eq!(index(0x1001, 0x1000), None);
        assert_eq!(index(0x1000, 0), None);
        assert_eq!((together(5, 0), together(0, 7), together(5, 7)), (5, 7, 5));
    }

    #[cfg(windows)]
    #[test]
    fn the_fallbacks_stub_gives_the_voices_own_selector_only_while_routed() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
        // push rdi; <stub without its ret>; mov eax, edi; pop rdi; ret
        let stub = fallback_stub();
        let mut code = vec![0x57];
        code.extend_from_slice(&stub[..stub.len() - 1]);
        code.extend_from_slice(&[0x89, 0xf8, 0x5f, 0xc3]);
        // SAFETY: a fresh page of ours holding a whole function without arguments.
        let run = unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
            std::mem::transmute::<*mut core::ffi::c_void, extern "system" fn() -> u32>(page)
        };
        assert_eq!(run(), 2);
        ROUTED.store(1, Ordering::Relaxed);
        let routed = run();
        ROUTED.store(0, Ordering::Relaxed);
        assert_eq!(routed, 6);
    }
}
