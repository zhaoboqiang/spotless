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
| Tool | One independently cleanable cache unit, belonging to a category (dev / AI / gaming·GPU / system / apps) |
| Detection | Executable found on `PATH` (via `PATHEXT` on Windows) **or** cache directory exists → installed |
| Location | Environment variables / official "print cache path" commands (probes) first, defaults as fallback; multiple paths are unioned and only existing directories that can be listed are measured (e.g. `C:\Windows\Temp` without elevation is skipped) |
| `Clean` strategy | `Command`: official CLI. `Delete`: no official CLI exists → recursively delete the cache directory's **contents** (the directory itself is kept) |
| `Risk` | `Safe`: rebuilt automatically, preselected. `Redownload`: must be downloaded again, not preselected |
| Fallback | A `Command` tool whose executable is not on `PATH` degrades to `Delete`; the details panel says so |
| `Tree` | A Tool whose cache holds several versions of the same name (crate, package, module, model) is enumerated into `Group → Version` and selected / cleaned **per version** (section 4) |

**Safety constraints**

- Only registered absolute paths are touched; validated at scan time: drive roots, the home directory and the `AppData` roots are refused.
- Symbolic links / junctions are never followed while measuring, which prevents escapes and cycles.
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
| dev | cargo | `CARGO_HOME\registry`, `CARGO_HOME\git` | none | Delete + tree | Redownload |
| dev | go module cache | `GOMODCACHE` (probe `go env GOMODCACHE`) | `go clean -modcache` (all-or-nothing) | Delete + tree | Redownload |
| dev | NuGet http cache | `%LOCALAPPDATA%\NuGet\v3-cache`, `plugins-cache` | `dotnet nuget locals http-cache --clear` | Command | Safe |
| dev | NuGet packages | `NUGET_PACKAGES`; default `~/.nuget/packages` | `dotnet nuget locals global-packages --clear` (all-or-nothing) | Delete + tree | Redownload |
| dev | gradle | `GRADLE_USER_HOME\caches` | none | Delete + tree | Redownload |
| dev | maven | `~/.m2/repository` | none | Delete + tree | Redownload |
| dev | JetBrains | `%LOCALAPPDATA%\JetBrains\<Product>\{caches,index,log}` | none | Delete | Safe |
| dev | VS Code | `%APPDATA%\Code\{Cache,Code Cache,CachedData,CachedExtensionVSIXs,GPUCache}` | none | Delete | Safe |
| AI | Hugging Face | `HF_HOME\hub`; default `~/.cache/huggingface/hub` | `huggingface-cli delete-cache` (interactive only) | Delete + tree | Redownload |
| game | NVIDIA DXCache | `%LOCALAPPDATA%\NVIDIA\DXCache`, `NVIDIA Corporation\NV_Cache` | none | Delete | Safe |
| game | NVIDIA GLCache | `%LOCALAPPDATA%\NVIDIA\GLCache` | none | Delete | Safe |
| game | DirectX Shader Cache | `%LOCALAPPDATA%\D3DSCache` | Windows Settings → Storage → Temporary files (no CLI) | Delete | Safe |
| game | Steam download cache | `<Steam>\appcache\httpcache`; Steam path from registry `HKCU\Software\Valve\Steam\SteamPath` | client "Clear Download Cache" (no CLI) | Delete | Safe |
| game | Steam shader cache | `<Steam>\steamapps\shadercache` | none | Delete | Redownload |
| game | Epic Games | `%LOCALAPPDATA%\EpicGamesLauncher\Saved\webcache_*` | none | Delete | Safe |
| system | temp files | `%TEMP%`, `%TMP%`, `%SystemRoot%\Temp` | Disk Cleanup (no CLI) | Delete | Safe |
| apps | JianyingPro | `%LOCALAPPDATA%\JianyingPro\Apps\<version>` (a full copy per version; the launcher sits in `Apps\`) | none | Delete + tree | Safe |

`bun pm cache rm` needs `-g`: without it bun refuses to run outside a project that has a `package.json`.

## 4. Multi-version caches (trees)

Some caches keep several versions of the same name. Those Tools carry a *grouper* (`Tool::versions`) that enumerates
`Group → Version` paths; the item then shows a tree, is selected per version and is cleaned by deleting the selected
versions' paths — never through the all-or-nothing official command.

| Tool | Layout | Group → version | Sizing | Policy |
|---|---|---|---|---|
| Hugging Face hub | `hub/<models\|datasets\|spaces>--org--name/snapshots/<sha>` | repo → revision; `refs/*` content marks the referenced one | symlink targets in `blobs/` attributed to the revision | `ReferencedOnly` |
| cargo registry | `registry/{src,cache}/<index>/<crate>-<version>` (split at the rightmost `-<digit>`) | crate → version (`src` dir and `.crate` file merged) | walk | `KeepNewest` |
| NuGet packages | `packages/<Id>/<version>/` | package → version | walk | `KeepNewest` |
| go module cache | `cache/download/<module>/@v/<version>.{zip,ziphash,mod,info}` + extracted `<module>@<version>` | module → version | walk | `KeepNewest` |
| gradle caches | `caches/modules-2/files-2.1/<group>/<artifact>/<version>/` | `group:artifact` → version | walk | `KeepNewest` |
| maven repository | `repository/<group/path>/<artifact>/<version>/` (a dir whose children all start with a digit is the artifact) | `group.path:artifact` → version | walk | `KeepNewest` |
| JianyingPro | `Apps/<version>/` (only subdirectories whose name starts with a digit) | app → version; a single group | walk | `KeepCurrent` |

**Default selection** (applied in the scan thread; visible as soon as the row is expanded):

- `ReferencedOnly` (Hugging Face): revisions not referenced by any `refs/*` entry are preselected — **only when the
  referenced revision of the same repo holds data**. If `main` points at an empty snapshot the unreferenced revision is
  the only copy, so nothing is preselected (deleting it would mean re-downloading the model). After deletion, blobs no
  remaining snapshot links to are swept: a non-interactive `huggingface-cli delete-cache`.
- `KeepNewest`: the newest version of every group is kept; older versions are preselected when their modification time is
  older than `OLD_VERSION_AGE` (30 days); an unknown mtime counts as old. "Newest" is a numeric version comparison with
  pre-releases (`alpha`, `beta`, `rc`, `snapshot`, `cr`, `pre`, `dev`, `milestone`, `M1`, …) sorting below releases;
  qualifiers such as `33.0-jre` count as releases.
- `KeepCurrent` (applications that keep every version): the version the launcher starts is **locked** — it can never be
  selected, not with `space`, `a` or the item row. It is `full_appver` / `appver` from `*Packet.xml`, else `last_version`
  from `Configure.ini`, else the newest. Every other version older than `OLD_VERSION_AGE` is preselected. A name whose
  leading number has 8+ digits (`20231011100919227_1`) is a date-coded legacy name and sorts below every `x.y.z`.
- Items without a tree keep the simple rule: runtime-generated (`Safe`) caches are preselected, `Redownload` caches are not.

**Display**: `→` / `Enter` expand an item into its groups and a group into its versions, `←` collapses. Item rows show
`delete k/n versions`, group rows show `selected/total`, version rows show size, modification date and
`current` / `newest` / `stale` / `recent` / `referenced`. A tree with a single group (JianyingPro) skips the group row:
`→` lists its versions directly under the item. `space` toggles the row under the cursor (an item toggles all its
versions), `a` applies to every installed item; a `current` version is never selected. Hugging Face revisions are shown
as 7-character shas.

**Cleaning**: the selected versions' paths are deleted (directories including themselves, files directly); the progress
bar divides by the selected bytes and the item is re-measured afterwards. The tree is rebuilt on every scan, so an item
that ran out of versions becomes a plain row again.

## 5. Scanning

- One job per Tool on a fixed pool of 8 worker threads: locate (probe subprocess ∪ defaults) → iterative `read_dir`
  → `symlink_metadata` for sizes → `Msg::Scan{bytes, files}` every 256 entries → version tree measured (`Msg::Tree`)
  → `done`.
- Candidates are deduplicated after `canonicalize` (case / separator differences), nested directories are dropped
  so nothing is counted twice, protected roots are refused.
- Main loop ticks every 100 ms: `crossterm::event::poll` for keys → drain the `mpsc::Receiver<Msg>` → redraw.
- The table grows live while scanning; once complete it is sorted by (category, bytes desc) and the cursor is reset.
- Every scan carries a `generation`; messages from an older generation are dropped (no cross-talk on rescan).

## 6. Cleaning

- `c` starts: the selected Tools are processed in list order.
- `Command`: spawned, then `try_wait` on every tick. Official commands report no progress → the bar pulses and the
  elapsed time is shown. A non-zero exit code records the status and the first stderr line as a `Note::Exit`.
- `Delete`: a worker thread deletes recursively and reports `Msg::Delete{bytes}`; the bar shows deleted / selected.
  Plain items keep their directory (`%TEMP%` must survive); tree items remove the version directories themselves.
- After each item the directory is **re-measured**: `freed = before − after`; `errors > 0` marks the item *partial*.
- Overall bar = (finished items + current item progress) / selected items.
- `Esc`: kills the current process tree (`taskkill /T /F` on Windows, so grandchildren release the stderr pipe),
  or sets the cancel flag for the delete worker; the current item is re-measured, then it stops. Finished items keep their results.

## 7. State machine · layout · keys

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
│     tool               category size     files  clean method               result         │
│ ▶ ✓  npm                dev      2.5 GiB  18.1k  npm cache clean --force                        │
│   ✓  ▾ cargo registry/git dev 1.6 GiB  59.3k  delete 412/1459 versions                       │
│   ✓    ▾ windows         522.8 Mi  3/5                                                     │
│         0.62.2                  117.8 Mi        2026-10-29 newest                            │
│   ✓      0.61.3                118.0 Mi        2026-11-11 stale                             │
│     ▸ go module cache  dev      1.6 GiB  58.5k  delete 0/363 versions                        │
├──────────────────────────────────────────────────────────────────────────────────────────┤
│ cleaning 3/8 · npm · npm cache clean --force · 1.2s                                 38%          │
└──────────────────────────────────────────────────────────────────────────────────────────┘
  ↑/↓ move · →/← expand · space select · a all/none · c clean · r rescan · Esc cancel · L language · q quit
```

Keys: `↑/↓` or `k/j` move · `→`/`Enter` expand, `←` collapse · `space` toggle the row · `a` select all / none
(installed items) · `c` clean selected · `r` rescan · `Esc` cancel cleaning · `L` switch English ↔ 简体中文 ·
`q` quit (cancels a running clean first).

## 8. Modules

```
src/
  main.rs      entry: terminal init/restore, panic hook, CLI (--lang/--help/--version), event loop
  app.rs       App state machine: Item, Phase, Cleaning, flattened rows (item / group / version), key handling, message drain, clean progression
  registry.rs  Tool registry: category, path resolution, probes, official commands, risk, version grouper
  env.rs       Env: home / local / roaming / cache / temp + relevant env vars; PATH/PATHEXT executable lookup
  scan.rs      directory walk (no symlink following, periodic progress, cancellable)
  cleaner.rs   subprocesses (probe with timeout, Running with stderr collection and tree kill); content / path deletion (cancellable)
  versions.rs  version trees: groupers for the seven layouts, sizing (walk / blob links), ordering, default-selection policies, launcher-marked lock, blob sweep
  i18n.rs      Lang (En/Zh) and every user-visible string
  ui.rs        rendering: table with tree rows, details, progress gauge, help
  util.rs      byte / count / duration / date formatting
```

## 9. Testing

- `util::fmt_bytes` / `fmt_date`: unit boundaries; civil dates from epoch days.
- `scan::walk`: exact byte counts on nested temp files; symlinks / junctions not counted; cancellation stops at once.
- `cleaner`: `delete_contents` keeps the root, `remove_path` removes it; locked and read-only files; probe / stderr
  collection; tree kill.
- `versions`: every grouper on synthetic layouts (merging, grouping, ordering incl. pre-releases), both selection
  policies (newest kept, old preselected, recent kept; referenced-only, empty-`main` case), blob attribution and sweep.
- `registry`: every Tool resolves only absolute, non-root paths; env overrides win; names per language.
- `app` end-to-end without a terminal: temp-dir Tool → scan → Delete → `freed == before`, back to Idle; official command
  path; failing command recorded as `Note::Exit`; `Esc` cancels within 5 s; `L` toggles the language; a cargo-like tree
  expands with `→`/`←`, toggles per row / group / item, `a` flips everything and cleaning removes only the selected versions.
