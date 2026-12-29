//! Synthesized 44.1 kHz 16-bit mono PCM WAV chime generator and async Win32 playback.
//!
//! Adapted from Larp More Better 0.9.0 `crates/larp-hle/src/achievements/sound.rs`
//! (GPL-3.0-or-later). Generates harmonic unlock chimes in memory (Standard warm
//! 2-note chord and Gold/Mythic ascending shimmer) and optionally loads a bounded
//! user `.wav` override from `<data>/<title_id>/achievement-sound.wav` or
//! `<data>/achievement-sound.wav`.

use std::f32::consts::TAU;
use std::io::Read as _;
use std::path::Path;

use larp_game::achievements::AchievementTier;

pub const SAMPLE_RATE: u32 = 44_100;
const MAX_OVERRIDE_WAV_BYTES: usize = 4 * 1024 * 1024;
/// Soft headroom ceiling so even 100% volume stays clean and non-clipping.
const BASE_GAIN: f32 = 0.48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChimeKind {
    Standard,
    Rare,
}

impl ChimeKind {
    pub const fn for_tier(tier: AchievementTier) -> Self {
        match tier {
            AchievementTier::Gold | AchievementTier::Mythic => Self::Rare,
            AchievementTier::Bronze | AchievementTier::Silver => Self::Standard,
        }
    }
}

/// Builds a complete, valid RIFF/WAVE 44.1 kHz 16-bit mono PCM buffer in memory.
pub fn synthesize_chime_wav(kind: ChimeKind, volume: u8) -> Vec<u8> {
    let gain = (f32::from(volume.min(100)) / 100.0) * BASE_GAIN;
    let duration_s = match kind {
        ChimeKind::Standard => 0.68_f32,
        ChimeKind::Rare => 0.92_f32,
    };
    let sample_count = (SAMPLE_RATE as f32 * duration_s) as usize;
    let mut pcm = Vec::with_capacity(sample_count);

    // Note specifications: (start_sec, freq_hz, amp, decay_rate).
    let notes: &[(f32, f32, f32, f32)] = match kind {
        // Warm, subtle two-note rising fifth (C5 -> G5 with soft bell overtone).
        ChimeKind::Standard => &[
            (0.00, 523.25, 0.55, 7.5),
            (0.00, 1046.50, 0.16, 11.0),
            (0.11, 783.99, 0.65, 5.2),
            (0.11, 1567.98, 0.18, 8.5),
        ],
        // Richer three-note ascending shimmer (D5 -> F#5 -> A5 -> D6 sparkle).
        ChimeKind::Rare => &[
            (0.00, 587.33, 0.45, 7.0),
            (0.00, 1174.66, 0.14, 10.5),
            (0.10, 739.99, 0.50, 6.2),
            (0.10, 1479.98, 0.15, 9.5),
            (0.20, 880.00, 0.58, 4.6),
            (0.20, 1760.00, 0.18, 7.5),
            (0.30, 1174.66, 0.42, 3.8),
        ],
    };

    let fade_out_start = duration_s - 0.04;
    for i in 0..sample_count {
        let t = i as f32 / SAMPLE_RATE as f32;
        let mut acc = 0.0_f32;
        for &(start, freq, amp, decay) in notes {
            let dt = t - start;
            if dt < 0.0 {
                continue;
            }
            // Fast 7 ms linear attack prevents onset clicks.
            let attack = (dt / 0.007).min(1.0);
            let env = attack * (-decay * dt).exp();
            acc += (TAU * freq * dt).sin() * amp * env;
        }
        let tail = if t > fade_out_start {
            ((duration_s - t) / 0.04).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let scaled = (acc * gain * tail).clamp(-0.98, 0.98);
        pcm.push((scaled * f32::from(i16::MAX)).round() as i16);
    }

    encode_pcm16_wav(&pcm, SAMPLE_RATE, 1)
}

/// Encodes 16-bit PCM samples into a canonical RIFF/WAVE header + data chunk.
pub fn encode_pcm16_wav(samples: &[i16], sample_rate: u32, channels: u16) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate.saturating_mul(u32::from(channels) * 2);
    let block_align = channels.saturating_mul(2);

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

// PlaySoundW(SND_MEMORY) takes no length. Admit only a single complete
// PCM16 stream that we can actually scale, never an unscaled second payload.
fn pcm16_payload(wav: &[u8]) -> Option<std::ops::Range<usize>> {
    fn word(bytes: &[u8]) -> u16 {
        u16::from_le_bytes([bytes[0], bytes[1]])
    }
    fn dword(bytes: &[u8]) -> u32 {
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    if wav.len() < 44 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let end = (dword(&wav[4..]) as usize).checked_add(8)?;
    if end != wav.len() {
        return None;
    }
    let mut frame_size = None;
    let mut data = None;
    let mut pos = 12usize;
    while pos < end {
        let header = wav.get(pos..pos.checked_add(8)?)?;
        let size = dword(&header[4..]) as usize;
        let start = pos + 8;
        let stop = start.checked_add(size)?;
        let body = wav.get(start..stop)?;
        match &header[..4] {
            b"fmt " => {
                if frame_size.is_some() || !matches!(size, 16 | 18)
                    || (size == 18 && word(&body[16..]) != 0)
                    || word(body) != 1 || word(&body[14..]) != 16
                {
                    return None;
                }
                let channels = word(&body[2..]);
                let rate = dword(&body[4..]);
                let align = channels.checked_mul(2)?;
                if channels == 0 || rate == 0 || word(&body[12..]) != align
                    || dword(&body[8..]) != rate.checked_mul(u32::from(align))?
                {
                    return None;
                }
                frame_size = Some(usize::from(align));
            }
            b"data" => {
                if data.is_some() || size == 0 || !size.is_multiple_of(frame_size?) {
                    return None;
                }
                data = Some(start..stop);
            }
            _ => {}
        }
        pos = stop.checked_add(size & 1)?;
        if pos > end {
            return None;
        }
    }
    data
}

pub fn validate_wav_bounds(wav: &[u8]) -> bool {
    pcm16_payload(wav).is_some()
}

/// Loads an optional user `.wav` override (regular file, `<= 4 MiB`) and scales
/// its 16-bit PCM payload by `volume`. Returns `None` if absent, symlinked,
/// oversized, truncated, or invalid RIFF/WAVE.
pub fn load_override_wav(path: &Path, volume: u8) -> Option<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() as usize > MAX_OVERRIDE_WAV_BYTES {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_OVERRIDE_WAV_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_OVERRIDE_WAV_BYTES || !validate_wav_bounds(&bytes) {
        return None;
    }
    scale_pcm16_wav_in_place(&mut bytes, volume);
    Some(bytes)
}

/// Scales the `data` chunk of an uncompressed 16-bit PCM WAV buffer in place.
fn scale_pcm16_wav_in_place(wav: &mut [u8], volume: u8) {
    let Some(range) = pcm16_payload(wav) else {
        return;
    };
    let scale = f32::from(volume.min(100)) / 100.0;
    for pair in wav[range].chunks_exact_mut(2) {
        let sample = i16::from_le_bytes([pair[0], pair[1]]);
        let scaled = (f32::from(sample) * scale).round() as i16;
        pair.copy_from_slice(&scaled.to_le_bytes());
    }
}

/// Plays a synthesized (or overridden) unlock chime asynchronously on Windows.
/// Never blocks the caller and safely stops any previous in-flight buffer before swapping.
pub fn play_chime(tier: AchievementTier, volume: u8, override_paths: &[&Path]) {
    if volume == 0 {
        return;
    }
    let wav = override_paths
        .iter()
        .find_map(|p| load_override_wav(p, volume))
        .unwrap_or_else(|| synthesize_chime_wav(ChimeKind::for_tier(tier), volume));
    play_wav_memory(wav);
}

#[cfg(windows)]
fn play_wav_memory(wav: Vec<u8>) {
    use std::sync::Mutex;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FLAGS, SND_MEMORY, SND_NODEFAULT};
    use windows::core::PCWSTR;

    static PLAYING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    let mut guard = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    if !validate_wav_bounds(&wav) {
        return;
    }
    // SAFETY: NULL stops the previous async playback. Retain its storage on failure.
    if !guard.is_empty() && !unsafe { PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0)) }.as_bool() {
        return;
    }
    *guard = wav;
    let ptr = guard.as_ptr().cast::<u16>();
    // SAFETY: `guard` stays stored in the static `PLAYING` buffer until the next
    // call stops playback first; `SND_MEMORY` tells WinMM `pszSound` points to a WAV image.
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(ptr),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

#[cfg(not(windows))]
fn play_wav_memory(_wav: Vec<u8>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesized_standard_and_rare_wav_have_valid_headers_and_volume_scaling() {
        let std_50 = synthesize_chime_wav(ChimeKind::Standard, 50);
        let std_100 = synthesize_chime_wav(ChimeKind::Standard, 100);
        let rare_80 = synthesize_chime_wav(ChimeKind::Rare, 80);
        let muted = synthesize_chime_wav(ChimeKind::Standard, 0);

        for wav in [&std_50, &std_100, &rare_80, &muted] {
            assert!(wav.len() > 44);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(&wav[12..16], b"fmt ");
            assert_eq!(&wav[36..40], b"data");
            let sr = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
            assert_eq!(sr, SAMPLE_RATE);
            let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
            assert_eq!(data_len + 44, wav.len());
        }
        assert!(rare_80.len() > std_50.len());

        let peak = |wav: &[u8]| -> i32 {
            wav[44..]
                .chunks_exact(2)
                .map(|c| i32::from(i16::from_le_bytes([c[0], c[1]])).abs())
                .max()
                .unwrap_or(0)
        };
        assert_eq!(peak(&muted), 0);
        assert!(peak(&std_50) > 500);
        assert!(peak(&std_100) > peak(&std_50));
        assert!(peak(&rare_80) > 500);
    }

    #[test]
    fn override_wav_scales_in_place() {
        let mut wav = encode_pcm16_wav(&[10_000, -10_000, 4_000], SAMPLE_RATE, 1);
        scale_pcm16_wav_in_place(&mut wav, 50);
        let s0 = i16::from_le_bytes([wav[44], wav[45]]);
        let s1 = i16::from_le_bytes([wav[46], wav[47]]);
        let s2 = i16::from_le_bytes([wav[48], wav[49]]);
        assert_eq!((s0, s1, s2), (5_000, -5_000, 2_000));
    }

    #[test]
    fn reject_overrides_that_cannot_honor_volume_or_frame_boundaries() {
        let valid = encode_pcm16_wav(&[1200, -1200, 500, -500], SAMPLE_RATE, 2);
        assert!(validate_wav_bounds(&valid));
        for (offset, bad) in [(20, 3), (22, 0), (28, 0), (32, 2), (34, 8)] {
            let mut wav = valid.clone();
            wav[offset] = bad;
            assert!(!validate_wav_bounds(&wav), "offset {offset}");
        }
        let partial = encode_pcm16_wav(&[1, 2, 3], SAMPLE_RATE, 2);
        assert!(!validate_wav_bounds(&partial));
        let mut duplicate = valid.clone();
        duplicate.extend_from_slice(&valid[36..]);
        let size = (duplicate.len() - 8) as u32;
        duplicate[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(!validate_wav_bounds(&duplicate));
    }

    #[test]
    fn validate_wav_bounds_rejects_lying_riff_and_data_sizes() {
        let valid = encode_pcm16_wav(&[1_000, -1_000, 2_000, -2_000], SAMPLE_RATE, 1);
        assert!(validate_wav_bounds(&valid));

        let mut bad_riff = valid.clone();
        let inflated = (bad_riff.len() as u32) + 64;
        bad_riff[4..8].copy_from_slice(&inflated.to_le_bytes());
        assert!(!validate_wav_bounds(&bad_riff));

        let mut bad_data = valid.clone();
        bad_data[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!validate_wav_bounds(&bad_data));
    }
}
