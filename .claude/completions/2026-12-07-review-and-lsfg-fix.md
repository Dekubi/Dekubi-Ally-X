# 2026-12-07: review + LSFG fix

- Reviewed 0.1.43/XeSS-FG commits and F5 cheats/mod DLL; findings in `HANDOFF-2026-12-07.md` Priority 0.
- Compared with larp-amd / CNF-Larp; port plan in handoff Priority 0.5. Added RGB reflections bug leads.
- Fixed `crates/ally-gpu/src/anr_fg.rs:225`: LSFG `sCurr` sampled `prevTex` instead of `currTex` (backup `anr_fg.rs.bak-2026-12-07`). Not committed.
- Cheats fix deferred: needs ReVIctory `title_settings::update_hook` port (game update thread); see handoff.
