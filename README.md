# spotless

**English** | [简体中文](README.zh-CN.md)

TUI cache cleaner for developer, AI, gaming and desktop-app environments.

`spotless` finds the caches left behind by the tools you build software, train and run models, and
play games with — npm, pnpm, bun, pip, uv, cargo, go, NuGet, VS Code, Hugging Face, NVIDIA / DirectX /
Steam shader caches, old JianyingPro versions and more — shows how much space each one takes, then cleans the ones you pick
**through each tool's own official command**, one by one, with a live progress bar.

```
┌ spotless  developer · AI · gaming · apps cache cleaner          24 installed · 31.2 GiB total · 13 selected 18.6 GiB ┐
│ c cleans the selected items; items marked re-download are off by default                               │
├─────────────────────────────────────────────────────────────────────────────────────────────────────────────┤
│     tool               category size     files  clean method               result                          │
│ ▶ ✓  pnpm               dev      5.2 GiB  298k  pnpm store prune                                          │
│   ✓  npm                dev      2.5 GiB   18k  npm cache clean --force                                   │
│   ✓  ▾ cargo registry/git dev 1.6 GiB  59k  delete 412/1459 versions                                   │
│   ✓    ▾ windows              522.8 Mi  3/5                                                            │
│         0.62.2                117.8 Mi        2026-10-29 newest                                         │
│   ✓      0.61.3              118.0 Mi        2026-11-11 stale                                          │
│     ▸ go module cache  dev      1.6 GiB   58k  delete 0/363 versions                                    │
│     ▸ Hugging Face hub AI      13.4 GiB    48  delete 0/6 versions                                     │
│   ✓  NVIDIA DXCache     game      583.3 MiB  222  delete directory contents                              │
├─────────────────────────────────────────────────────────────────────────────────────────────────────────────┤
│ cleaning 2/3 · DirectX Shader Cache · delete directory contents · 0.4s                          67%      │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
  ↑/↓ move · →/← expand · space select · a all/none · c clean · r rescan · Esc cancel · L language · q quit
```

## Why

- Caches are scattered across package managers, build tools, IDEs, GPU drivers, game launchers and AI model hubs.
- Every tool has its own clean command (`npm cache clean --force`, `uv cache clean`, `go clean -cache`,
  `dotnet nuget locals …`). Running them one by one is tedious; "just wipe AppData" is dangerous.
- `spotless` knows where the caches live (environment variables → official probes → defaults) and which official
  command cleans them. Only where no official CLI exists does it fall back to deleting the cache directory's
  *contents*, keeping the directory itself.

## Features

- 28 cache entries across **dev / AI / gaming / system / apps**; scanning runs on 8 worker threads and never blocks the UI.
- Path resolution: `CARGO_HOME`, `UV_CACHE_DIR`, `GRADLE_USER_HOME`, `NUGET_PACKAGES`, `HF_HOME`, … first, then the
  tool's own "print my cache path" command (`pnpm store path`, `pip cache dir`, `go env GOMODCACHE`, …), then defaults.
- Official commands run detached (`CREATE_NO_WINDOW`, stderr captured); `.cmd` shims are resolved through `PATHEXT`.
- Two risk levels: **safe** caches are preselected; **re-download** caches (cargo registry, Hugging Face hub, NuGet
  packages, …) are opt-in.
- Caches that hold many versions of the same name (cargo crates, NuGet packages, go modules, gradle / maven artifacts,
  Hugging Face repos) are shown as a **tree**: `→` expands a tool into its groups and a group into its versions, each
  version can be toggled individually, and old versions are preselected while the newest one is kept.
- What needs a download is never preselected: not `re-download` caches as a whole, not the newest version of a crate or
  package, and not a Hugging Face revision when the referenced one holds no data.
- Desktop apps that keep every version after an auto-update (JianyingPro): the version the launcher starts is locked,
  the other versions are preselected once they are older than 30 days.
- Cancel with `Esc`: the current process tree is killed (`taskkill /T`), the current item is re-measured, then it stops.
- English and 简体中文 interface: `--lang zh` or press `L`.
- Single static binary, two dependencies (`ratatui`, `crossterm`), no elevated rights.

## Install

Requires Rust 1.88+.

```sh
cargo install --git https://github.com/zhaoboqiang/spotless
```

or build from a checkout:

```sh
cargo build --release       # target/release/spotless[.exe]
```

## Usage

```sh
spotless              # English UI
spotless --lang zh    # 简体中文
spotless --help
```

| Key | Action |
|---|---|
| `↑` `↓` / `k` `j` | move the cursor |
| `→` `Enter` / `←` | expand / collapse a tool into its version groups and a group into its versions |
| `space` | toggle the row under the cursor: an item (all its versions), a group or a single version |
| `a` | select all / none of the installed items |
| `c` | clean the selected items, one by one, with a progress bar |
| `r` | rescan |
| `Esc` | cancel the running clean (stops after the current item) |
| `L` | switch language (English ↔ 简体中文) |
| `q` / `Ctrl+C` | quit (cancels a running clean first) |

After each item is cleaned its directory is re-measured, so the **result** column shows the space actually freed.
Files that are in use are counted and skipped; the item is then marked *partial*.

### Default selection

| Kind of cache | Preselected? |
|---|---|
| Generated while programs run (build caches, IDE caches, shader caches, temp files, package-manager download caches) | yes |
| Must be downloaded again as a whole (`cargo registry`, Hugging Face hub, NuGet packages, go modules, gradle, maven) | no — unless it has versions |
| A version that is not the newest one of its name **and** was not modified within 30 days | yes (the newest version is kept) |
| A Hugging Face revision that no `refs/*` entry points to | yes, but only if the referenced revision actually holds data |
| An old version of an app that keeps every version (JianyingPro) | yes; the version the launcher starts is locked |

## Supported caches

Windows paths are primary; Linux and macOS default locations are included for the cross-platform tools
(Windows-only entries are skipped elsewhere).

| Tool | Official command | Strategy | Risk |
|---|---|---|---|
| npm | `npm cache clean --force` | Command | safe |
| pnpm | `pnpm store prune` | Command | safe |
| yarn | `yarn cache clean` | Command | safe |
| bun | `bun pm cache rm -g` | Command | safe |
| pip | `pip cache purge` | Command | safe |
| uv | `uv cache clean` | Command | safe |
| poetry | `poetry cache clear pypi --all` | Command | safe |
| conda | `conda clean --all -y` | Command | safe |
| scoop | `scoop cache rm *` | Command | safe |
| deno | `deno clean` | Command | safe |
| go build cache | `go clean -cache` | Command | safe |
| go module cache | `go clean -modcache` | Command | re-download |
| NuGet http cache | `dotnet nuget locals http-cache --clear` | Command | safe |
| NuGet packages | `dotnet nuget locals global-packages --clear` | Command | re-download |
| cargo registry/git | — | Delete | re-download |
| gradle caches | — | Delete | re-download |
| maven repository | — | Delete | re-download |
| JetBrains caches | — | Delete | safe |
| VS Code caches | — | Delete | safe |
| Hugging Face hub | — | Delete | re-download |
| NVIDIA DXCache / GLCache | — | Delete | safe |
| DirectX Shader Cache | — | Delete | safe |
| Steam download cache | — | Delete | safe |
| Steam shader cache | — | Delete | re-download |
| Epic Games webcache | — | Delete | safe |
| Windows temp files | — | Delete | safe |
| JianyingPro (old versions) | — | Delete per version | safe |

Exact paths, detection rules, probes and the version-tree layouts are listed in [docs/DESIGN.md](docs/DESIGN.md).

## Safety

- Only registered, absolute paths are touched. Drive roots, the home directory and the `AppData` roots are refused
  at scan time.
- Symbolic links and junctions are never followed; the link itself is removed, its target is left alone.
- Directories are kept — only their contents are removed. Read-only files have the attribute cleared first.
- In-use or inaccessible files are counted as errors and skipped; nothing is forced.
- `Risk::Redownload` items are never preselected.

## Development

```sh
cargo run                                    # start the TUI
cargo test                                   # 48 unit/integration tests, all on temp dirs
cargo clippy --all-targets -- -D warnings    # lint, warnings are errors
cargo fmt --check                            # rustfmt must be clean
```

Architecture, state machine and the full tool registry: [docs/DESIGN.md](docs/DESIGN.md)
([简体中文](docs/DESIGN.zh-CN.md)). Agent conventions: [AGENTS.md](AGENTS.md).

## License

MIT + NO CLAUDE License (MITNC-1.0) — see [LICENSE](LICENSE): MIT terms, except that no license is granted to the
Excluded Parties defined in Section 2 of the license.
