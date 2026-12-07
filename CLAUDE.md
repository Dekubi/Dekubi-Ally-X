# CLAUDE.md

Dekubi-Ally-X: Xbox Series X|S compatibility layer for Windows. Rust, GPL-3.0.
Base: victory-fork 9376fd6 renamed to `ally-*` (2026-11-25). Bin `dekubi-x`, shipped as `Dekubi X.exe`. Commands in
`.claude/QUICK_START.md`. Never invent others.

## Session start

Read these, nothing else by default:

- `.claude/COMMON_MISTAKES.md` (first)
- `.claude/QUICK_START.md`
- `.claude/ARCHITECTURE_MAP.md`
- Latest `.claude/HANDOFF-YYYY-MM-DD.md`

On demand only: `docs/INDEX.md` lists topic files in `docs/learnings/`.
Never auto-load `.claude/completions/`, `.claude/sessions/`, `docs/archive/`.

## Role

Orchestrator. Plan, send diagnosis/review to Gemini and drafts to Ollama,
verify every claim against the code, apply minimal edits, build, test,
package. No big code blocks yourself; few-line fixes OK. Max 3 Gemini,
3 Ollama, 3 Claude helpers. Details: `docs/learnings/team-workflow.md`.

## Rules

- No game files, dumps, caches, saves, SDK code, keys, DRM bypass.
- Do only what was asked. Minimal edits.
- Report real build/test output.
- Versions never `N.0` / `N.0.0`.
- Each release: update `NOTES.toml`, `WHATS_NEW.md`, `docs/release-notes/<ver>.md`.
- Each release: update What's New + release notes.
- Commit/publish when asked; commit before a WSL build.
- **Repo & GitHub access (`https://github.com/Dekubi/Dekubi-Ally-X` only):**
  Owner grants permission to reorganize files/modules and publish (commit, tag,
  push to `origin`, PRs, releases) in `Dekubi-Ally-X-merge` /
  `https://github.com/Dekubi/Dekubi-Ally-X`. Never touch or push to any other
  repository.
- Re-ask the owner before widening data sharing.
- Between major phases (or when told it changed), check if `.claude/HANDOFF-*.md`
  was modified and re-read it only if updated (the owner/Gemini edit it live).
  Read a `docs/plans/*.md` file only when starting that specific feature.
- **Batch proven upstream ports (5–10 at a time):** patches from `larp`,
  `ReVIctory`, and `MiniVI` are already proven upstream. Use fast `cargo check`
  mid-batch, do not write new tests or re-benchmark proven upstream ports, and
  run full `cargo test` + `cargo clippy` + `cargo build --release` once at the
  end of the batch.
- Owner wants terse replies ending in a list of changed files.

## Task end

Write `.claude/completions/YYYY-MM-DD-<task>.md` (what changed, why).
Move any session note to `.claude/sessions/archive/`.
