# spotless — Design

English | [简体中文](DESIGN.zh-CN.md)

## 1. Goal

Scan the caches produced by the tools behind **developer / gaming / AI** environments, list every cleanable item
with its size (a space inventory), and clean the selected items **through each tool's official command**, one by one,
with a TUI showing the inventory, a progress bar and the results.

Non-goals: uninstalling software, deleting project-local `target/` directories, OS-level cleanup (WinSxS / Windows
Update leftovers), deleting anything that is not a cache.

## 2. Core concepts

| Concept | Meaning |
|---|---|
| Tool | One independently cleanable cache unit, belonging to a category (dev / AI / gaming·GPU / system) |
| Detection | Executable found on `PATH` (via `PATHEXT` on Windows) **or** cache directory exists → installed |
| Location | Environment variables / official "print cache path" commands (probes) first, defaults as fallback; multiple paths are unioned and only existing directories are measured |
| `Clean` strategy | `Command`: official CLI. `Delete`: no official CLI exists → recursively delete the cache directory's **contents** (the directory itself is kept) |
| `Risk` | `Safe`: rebuilt automatically, preselected. `Redownload`: must be downloaded again, opt-in |
| Fallback | A `Command` tool whose executable is not on `PATH` degrades to `Delete`; the details panel says so |

**Safety constraints**

- Only registered absolute paths are touched; validated at scan time: drive roots, the home directory and the `AppData` roots are refused.
- Symbolic links / junctions are never followed (`symlink_metadata` semantics), which prevents escapes and cycles.
- In-use / inaccessible files are counted in `errors` and skipped; nothing aborts.
- Child processes: `stdout` discarded, `stderr` collected on a separate thread (no pipe deadlock), `CREATE_NO_WINDOW` on Windows.

## 3. Tool registry (Windows paths first; Linux / macOS use the corresponding defaults)

| Category | Tool | Cache location | Official command | Strategy | Risk |
|---|---|---|---|---|---|
| dev | npm | `%LOCALAPPDATA%\npm-cache` (probe `npm config get cache`) | `npm cache clean --force` | Command | Safe |
| dev | pnpm | probe `pnpm store path`; default `%LOCALAPPDATA%\pnpm\store` | `pnpm store prune` | Command | Safe |
| dev | yarn | `%LOCALAPPDATA%\Yarn\Cache`; `~/.yarn/berry/cache` | `yarn cache clean` | Command | Safe |
| dev | bun | `%USERPROFILE%\.bun\install\cache` (`BUN_INSTALL`) | `bun pm cache rm -g` | Command | Safe |
| dev | pip | `%LOCALAPPDATA%\pip\cache` (probe `pip cache dir` / `PIP_CACHE_DIR`) | `pip cache purge` | Command | Safe |
| dev | uv | probe `uv cache dir` / `UV_CACHE_DIR`; default `%LOCALAPPDATA%\uv\cache` | `uv cache clean` | Command | Safe |
| dev | poetry | `~/.cache/pypoetry/cache` | `poetry cache clear pypi --all` | Command | Safe |
| dev | conda | `~/miniconda3\pkgs`, `~/anaconda3\pkgs` | `conda clean --all -y` | Command | Safe |
| dev | scoop | `%USERPROFILE%\scoop\cache` | `scoop cache rm *` | Command | Safe |
| dev | deno | `DENO_DIR`; default `%LOCALAPPDATA%\deno` | `deno clean` | Command | Safe |
| dev | go build cache | `GOCACHE` (probe `go env GOCACHE`) | `go clean -cache` | Command | Safe |
| dev | cargo | `CARGO_HOME\registry`, `CARGO_HOME\git` | none | Delete | Redownload |
| dev | go module cache | `GOMODCACHE` (probe `go env GOMODCACHE`) | `go clean -modcache` | Command | Redownload |
| dev | NuGet http cache | `%LOCALAPPDATA%\NuGet\v3-cache`, `plugins-cache` | `dotnet nuget locals http-cache --clear` | Command | Safe |
| dev | NuGet packages | `NUGET_PACKAGES`; default `~/.nuget/packages` | `dotnet nuget locals global-packages --clear` | Command | Redownload |
| dev | gradle | `GRADLE_USER_HOME\caches` | none | Delete | Redownload |
| dev | maven | `~/.m2/repository` | none | Delete | Redownload |
| dev | JetBrains | `%LOCALAPPDATA%\JetBrains\<Product>\{caches,index,log}` | none | Delete | Safe |
| dev | VS Code | `%APPDATA%\Code\{Cache,Code Cache,CachedData,CachedExtensionVSIXs,GPUCache}` | none | Delete | Safe |
| AI | Hugging Face | `HF_HOME\hub`; default `~/.cache/huggingface/hub` | `huggingface-cli delete-cache` (interactive only) | Delete | Redownload |
| game | NVIDIA DXCache | `%LOCALAPPDATA%\NVIDIA\DXCache`, `NVIDIA Corporation\NV_Cache` | none | Delete | Safe |
| game | NVIDIA GLCache | `%LOCALAPPDATA%\NVIDIA\GLCache` | none | Delete | Safe |
| game | DirectX Shader Cache | `%LOCALAPPDATA%\D3DSCache` | Windows Settings → Storage → Temporary files (no CLI) | Delete | Safe |
| game | Steam download cache | `<Steam>\appcache\httpcache`; Steam path from registry `HKCU\Software\Valve\Steam\SteamPath` | client "Clear Download Cache" (no CLI) | Delete | Safe |
| game | Steam shader cache | `<Steam>\steamapps\shadercache` | none | Delete | Redownload |
| game | Epic Games | `%LOCALAPPDATA%\EpicGamesLauncher\Saved\webcache_*` | none | Delete | Safe |
| system | temp files | `%TEMP%` | Disk Cleanup (no CLI) | Delete | Safe |

`bun pm cache rm` needs `-g`: without it bun refuses to run outside a project that has a `package.json`.

## 4. Scanning

- One job per Tool on a fixed pool of 8 worker threads: locate (probe subprocess ∪ defaults) → iterative `read_dir`
  → `symlink_metadata` for sizes → `Msg::Scan{bytes, files}` every 256 entries → `done`.
- Candidates are deduplicated after `canonicalize` (case / separator differences), nested directories are dropped
  so nothing is counted twice, protected roots are refused.
- Main loop ticks every 100 ms: `crossterm::event::poll` for keys → drain the `mpsc::Receiver<Msg>` → redraw.
- The table grows live while scanning; once complete it is sorted by (category, bytes desc) and the cursor is reset.
- Every scan carries a `generation`; messages from an older generation are dropped (no cross-talk on rescan).

## 5. Cleaning

- `c` starts: the selected Tools are processed in list order.
- `Command`: spawned, then `try_wait` on every tick. Official commands report no progress → the bar pulses and the
  elapsed time is shown. A non-zero exit code records the status and the first stderr line as a `Note::Exit`.
- `Delete`: a worker thread deletes recursively and reports `Msg::Delete{bytes}`; the bar shows deleted / measured.
- After each item the directory is **re-measured**: `freed = before − after`; `errors > 0` marks the item *partial*.
- Overall bar = (finished items + current item progress) / selected items.
- `Esc`: kills the current process tree (`taskkill /T /F` on Windows, so grandchildren release the stderr pipe),
  or sets the cancel flag for the delete worker; the current item is re-measured, then it stops. Finished items keep their results.

## 6. State machine · layout · keys

```mermaid
stateDiagram-v2
    [*] --> Scanning
    Scanning --> Idle : all done
    Idle --> Cleaning : c (selection non-empty)
    Cleaning --> Idle : all done / Esc
    Idle --> Scanning : r
    Cleaning --> Scanning : r (after cancelling the current item)
```

```
┌ spotless  developer · AI · gaming cache cleaner            scanning 12/27 · 1.4 GiB found ┐
│ Detecting installed tools and measuring caches…                                          │
├──────────────────────────────────────────────────────────────────────────────────────────┤
│     tool            category   size      clean method               result                │
│ ▶ ✓  npm cache      dev        1.2 GiB   npm cache clean --force                          │
│   ✓  bun cache      dev        812 MiB   bun pm cache rm -g                                │
│      cargo registry dev        2.4 GiB   delete directory contents ↓re-download            │
│      yarn cache     dev        —         (not installed)                                  │
├──────────────────────────────────────────────────────────────────────────────────────────┤
│ cleaning 3/8 · npm · npm cache clean --force · 1.2s                                 38%          │
└──────────────────────────────────────────────────────────────────────────────────────────┘
  ↑/↓ move · space select · a select all/none · c clean selected · r rescan · Esc cancel clean · L language · q quit
```

Keys: `↑/↓` or `k/j` move · `space` toggle · `a` select all / none (installed items) · `c` clean selected ·
`r` rescan · `Esc` cancel cleaning · `L` switch English ↔ 简体中文 · `q` quit (cancels a running clean first).

## 7. Modules

```
src/
  main.rs      entry: terminal init/restore, panic hook, CLI (--lang/--help/--version), event loop
  app.rs       App state machine: Item, Phase, Cleaning, key handling, message drain, clean progression
  registry.rs  Tool registry: category, path resolution, probes, official commands, risk
  env.rs       Env: home / local / roaming / cache / temp + relevant env vars; PATH/PATHEXT executable lookup
  scan.rs      directory walk (no symlink following, periodic progress, cancellable)
  cleaner.rs   subprocesses (probe with timeout, Running with stderr collection and tree kill); recursive content deletion (cancellable)
  i18n.rs      Lang (En/Zh) and every user-visible string
  ui.rs        rendering: table, details, progress gauge, help
  util.rs      byte / count / duration formatting
```

## 8. Testing

- `util::fmt_bytes`: B / KiB / MiB / GiB / TiB boundaries.
- `scan::walk`: exact byte counts on nested temp files; symlinks / junctions not counted; cancellation stops at once.
- `cleaner::delete_contents`: contents removed, root kept; locked and read-only files; probe / stderr collection; tree kill.
- `registry`: every Tool resolves only absolute, non-root paths; env overrides win; names per language.
- `app` end-to-end without a terminal: temp-dir Tool → scan → Delete → `freed == before`, back to Idle; official command
  path; failing command recorded as `Note::Exit`; `Esc` cancels within 5 s; `L` toggles the language without touching state.
