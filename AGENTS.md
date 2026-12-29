# AGENTS.md

Working guide for AI coding agents in this repository.

## Project

`spotless` is a TUI cache cleaner: it scans the caches of developer / AI / gaming tools, shows a space inventory,
then cleans the selected items **through each tool's official command** with a progress bar.
Design and the full tool registry live in `docs/DESIGN.md` (English) and `docs/DESIGN.zh-CN.md` (简体中文) —
a change to the registry must update **both** tables.

- Rust (edition 2024, MSRV 1.88); the only dependencies are `ratatui` + `crossterm`. Host is Windows (win32 / x64):
  mind path separators and CRLF.
- License: MIT + NO CLAUDE (MITNC-1.0, see `LICENSE`). New source files start with
  `// SPDX-License-Identifier: LicenseRef-MITNC-1.0` and the copyright line.
- User-facing docs are bilingual and kept in sync: `README.md` ↔ `README.zh-CN.md`,
  `docs/DESIGN.md` ↔ `docs/DESIGN.zh-CN.md`.

## Commands

```bash
cargo run                       # start the TUI (↑/↓ move · space select · a select all · c clean · r rescan · Esc cancel · L language · q quit)
cargo run -- --lang zh          # 简体中文 interface (default is English)
cargo check                     # fast type check
cargo test                      # all tests (temp dirs only, never touches real caches)
cargo clippy --all-targets -- -D warnings   # lint, warnings are errors
cargo fmt                       # rustfmt; `cargo fmt --check` must pass before committing
```

## Modules

```
src/
  main.rs      entry: terminal init/restore, panic hook, CLI (--lang/--help/--version), event loop (100 ms tick)
  app.rs       App state machine: Item, Phase (Scanning/Idle/Cleaning), key handling, message drain, clean progression
  registry.rs  Tool registry: category, path resolution (env vars first), probes, official commands, risk
  env.rs       Env snapshot (home / local / roaming / cache / temp + relevant vars), PATH/PATHEXT executable lookup
  scan.rs      directory size walk (no symlink/junction following, periodic progress, cancellable)
  cleaner.rs   subprocesses (probe with timeout, Running with stderr collection and process-tree kill), content / path deletion (cancellable)
  versions.rs  version trees: groupers for the six layouts, sizing (walk / blob links), ordering, default-selection policies, blob sweep
  i18n.rs      Lang (En/Zh) and every user-visible string
  ui.rs        rendering: table with tree rows (item / group / version), details, progress gauge, help
  util.rs      byte / count / duration / date formatting
```

## Conventions and invariants

- Cache directories come only from `registry.rs` and must be absolute; drive roots, the home directory and the AppData
  roots are refused at scan time (`is_protected`).
- Official commands resolve their executable through `PATHEXT`; when it is not on PATH the item degrades to
  "delete directory contents". The delete strategy always keeps the directory itself.
- `Clean::Command` is only for official CLIs; `Risk::Redownload` items are never preselected — unless the item has a
  version tree, in which case the per-version policy in `versions.rs` decides (`KeepNewest`: old non-newest versions only;
  `ReferencedOnly`: unreferenced Hugging Face revisions only when the referenced one holds data; `KeepCurrent`: the
  launcher-marked version is locked (`Version::current`) and only old others are preselected). Tree items are always
  cleaned by deleting version paths, never through the all-or-nothing official command.
- `OLD_VERSION_AGE` (30 days) is the only "very old" threshold; changing it means changing the README and DESIGN tables too.
- The main thread never blocks: scanning / deletion / probes run on worker threads and report through `mpsc::Msg`;
  child processes are polled with `try_wait`.
- State is language-neutral: `App.status` is a `StatusMsg`, failure reasons are `Note` variants; text is produced at
  render time. No user-visible string literals outside `i18n.rs` (tool names live in `registry.rs` as `name_en` / `name_zh`).
- Adding a Tool: add the entry in `registry()` plus one row in **both** DESIGN tables and README tables; path
  resolution must honour the relevant environment variable first.
- Tests only touch `tempfile::tempdir()`; checks that need real machine data are one-off scripts and stay out of the repo.
