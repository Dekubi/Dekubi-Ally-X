//! Lower the wave-wide allocation of two transmission tile lists on wave32.

use std::ops::Range;

use crate::ShaderError;
use crate::native::{HwStage, NativeProgram};

pub(super) const CONTAINER_ID: [u8; 16] = [
    0xf5, 0xd1, 0x0c, 0xde, 0x74, 0x33, 0x37, 0x82, 0xf3, 0x0f, 0x9b, 0xb5, 0x56, 0xc0, 0x73, 0xd4,
];
const PROGRAM_ID: u64 = 0x377a_8d97_4fb8_631f;
const PROGRAM_BYTES: usize = 2112;

/// Whether the water's tiled light programs are asked for on a host of 32-lane waves
/// (`DEKUBI_WATER_LIGHT=1`; left out otherwise, `ally-gpu`'s `pipeline::make`). Everything
/// below from foxhound 84c5514 (readmet3xt-lab/foxhound, GPL-3.0+) runs only then.
pub(super) fn water_light_asked() -> bool {
    std::env::var_os("DEKUBI_WATER_LIGHT").is_some_and(|v| v == "1")
}

/// Whether the tiles with local lights go to the plain list (`DEKUBI_WATER_LOCAL_PLAIN=0`:
/// to their own list, as built); only with `DEKUBI_WATER_LIGHT=1`.
///
/// `_Tiled_LocalLights` (`6f225b641c5b0708`), which lights those tiles, does not end on a host
/// of 32-lane waves: its lanes loop until the translation's round limit stops the program,
/// so the tiles keep no light at all (foxhound capture-4, RTX 4070 SUPER: 35 of 49, the dark
/// block beside a lit boat) and the one dispatch costs 8.5 ms of the card. In the plain list
/// `_Tiled` lights them as any other water tile, without the local lights' share (their
/// glow in the water's volume).
pub(super) fn local_plain() -> bool {
    water_light_asked()
        && std::env::var("DEKUBI_WATER_LOCAL_PLAIN").map_or(true, |v| v.trim() != "0")
}

/// The class test at 0x6a0, `v_cmpx_eq_u32 exec, 0, v10` (the lanes whose tile has no local
/// light take the plain list), becomes `v_cmpx_eq_u32 exec, v10, v10`: every lane does. The
/// local list's append then runs for no lane and its count stays 0.
pub(super) fn local_to_plain(native: &mut NativeProgram) -> Result<(), ShaderError> {
    const AT: usize = 0x6a0;
    const WAS: u32 = 0x7DA4_1480;
    const NOW: u32 = 0x7DA4_150A;
    if native.code.len() != PROGRAM_BYTES
        || u32::from_le_bytes(native.code[AT..AT + 4].try_into().unwrap()) != WAS
    {
        return Err(ShaderError::Malformed(
            "unexpected transmission tile program class test",
        ));
    }
    native.code[AT..AT + 4].copy_from_slice(&NOW.to_le_bytes());
    Ok(())
}

pub(super) fn rewrite(native: &mut NativeProgram) -> Result<(), ShaderError> {
    if native.stage != HwStage::Cs || !native.wave64 || native.code.len() != PROGRAM_BYTES {
        return Err(ShaderError::Malformed(
            "unexpected transmission tile program",
        ));
    }
    let code = &mut native.code;
    let fingerprint = code.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    if fingerprint != PROGRAM_ID {
        return Err(ShaderError::Malformed(
            "unexpected transmission tile program body",
        ));
    }

    // The incoming EXEC masks already select the two disjoint classes. Keep
    // those masks and the original counters, but reserve one slot per lane.
    // The original v_mov_b32 source is inline constant 0; its low bit makes
    // it inline constant 1. Keep every address, atomic, and wait from the
    // input program. Its branch targets and index reversal stay in place.
    let mut unit_move: [u8; 4] = code[0x6c4..0x6c8].try_into().unwrap();
    unit_move[0] |= 1;
    let nop: [u8; 4] = code[0x6d8..0x6dc].try_into().unwrap();
    inline_append(
        code,
        0x6a8..0x704,
        unit_move,
        nop,
        &[0x6dc..0x6e4, 0x6f0..0x6f4],
    );
    inline_append(
        code,
        0x70c..0x774,
        unit_move,
        nop,
        &[0x740..0x748, 0x74c..0x754, 0x75c..0x760, 0x770..0x774],
    );
    Ok(())
}

fn inline_append(
    code: &mut [u8],
    body: Range<usize>,
    unit_move: [u8; 4],
    nop: [u8; 4],
    kept: &[Range<usize>],
) {
    let mut append = Vec::with_capacity(body.len());
    append.extend_from_slice(&unit_move);
    for range in kept {
        append.extend_from_slice(&code[range.clone()]);
    }
    let written = append.len();
    let body = &mut code[body];
    body[..written].copy_from_slice(&append);
    for slot in body[written..].chunks_exact_mut(4) {
        slot.copy_from_slice(&nop);
    }
}
