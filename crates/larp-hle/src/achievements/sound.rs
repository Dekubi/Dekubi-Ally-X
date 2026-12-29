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

/// Validates that `wav` is a self-contained RIFF/WAVE image whose RIFF payload and
/// all chunks (including `fmt ` and `data`) stay strictly within `wav.len()`, so
/// `PlaySoundW(SND_MEMORY)` can never read past the allocation.
pub fn validate_wav_bounds(wav: &[u8]) -> bool {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return false;
    }
    let riff_size = u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]) as usize;
    let Some(riff_end) = riff_size.checked_add(8) else {
        return false;
    };
    if riff_end < 12 || riff_end > wav.len() {
        return false;
    }

    let mut found_fmt = false;
    let mut found_data = false;
    let mut pos = 12usize;
    while pos < riff_end {
        let Some(body_start) = pos.checked_add(8) else {
            return false;
        };
        if body_start > riff_end {
            return false;
        }
        let id = &wav[pos..pos + 4];
        let size =
            u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        let Some(body_end) = body_start.checked_add(size) else {
            return false;
        };
        if body_end > riff_end {
            return false;
        }
        if id == b"fmt " {
            if size < 16 {
                return false;
            }
            found_fmt = true;
        } else if id == b"data" {
            found_data = true;
        }
        let pad = size & 1;
        let Some(next) = body_end.checked_add(pad) else {
            return false;
        };
        pos = if next <= riff_end { next } else { body_end };
    }
    found_fmt && found_data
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
    if !validate_wav_bounds(wav) {
        return;
    }
    let riff_size = u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]) as usize;
    let riff_end = riff_size + 8;
    let scale = f32::from(volume.min(100)) / 100.0;
    let mut is_pcm16 = false;
    let mut pos = 12usize;
    while pos + 8 <= riff_end {
        let id = &wav[pos..pos + 4];
        let size =
            u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        let body_start = pos + 8;
        let body_end = body_start + size;
        if id == b"fmt " && size >= 16 {
            let fmt = u16::from_le_bytes([wav[body_start], wav[body_start + 1]]);
            let bits = u16::from_le_bytes([wav[body_start + 14], wav[body_start + 15]]);
            is_pcm16 = fmt == 1 && bits == 16;
        } else if id == b"data" && is_pcm16 {
            let mut i = body_start;
            while i + 1 < body_end {
                let sample = i16::from_le_bytes([wav[i], wav[i + 1]]);
                let scaled = (f32::from(sample) * scale)
                    .clamp(f32::from(i16::MIN), f32::from(i16::MAX))
                    .round() as i16;
                let le = scaled.to_le_bytes();
                wav[i] = le[0];
                wav[i + 1] = le[1];
                i += 2;
            }
            return;
        }
        let next = body_end + (size & 1);
        pos = if next <= riff_end { next } else { body_end };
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
    // SAFETY: Passing NULL stops any previous async playback before freeing the old buffer.
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
    *guard = wav;
    if !validate_wav_bounds(&guard) {
        return;
    }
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
