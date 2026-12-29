// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

//! Tool registry: category, path resolution, official clean command and risk of every cache entry.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crate::cleaner;
use crate::env::Env;
use crate::i18n::Lang;
use crate::versions::{self, Grouper};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Dev,
    Ai,
    Game,
    System,
    /// 多版本安装的桌面应用 / desktop applications that keep every version
    Apps,
}

impl Category {
    pub fn label(self, lang: Lang) -> &'static str {
        lang.category(self)
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Dev => 0,
            Self::Ai => 1,
            Self::Game => 2,
            Self::System => 3,
            Self::Apps => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// 可自动重建 / rebuilt automatically
    Safe,
    /// 清理后需要重新下载 / must be re-downloaded after cleaning
    Redownload,
}

impl Risk {
    pub fn label(self, lang: Lang) -> &'static str {
        lang.risk(self)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Clean {
    /// 官方 CLI：可执行文件为 `Tool::exe` / official CLI, run `Tool::exe`
    Command(&'static [&'static str]),
    /// 官方无 CLI：递归删除缓存目录内容，保留目录本身 / no official CLI: delete the cache directory's contents
    Delete,
}

/// 官方「打印缓存路径」命令：stdout 每行一个路径 / official "print cache path" command, one path per stdout line
#[derive(Debug, Clone, Copy)]
pub struct Probe {
    pub args: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct Tool {
    pub name_en: &'static str,
    pub name_zh: &'static str,
    pub category: Category,
    /// PATH 中探测的可执行文件名；空串表示仅按目录探测 / executable looked up on PATH; empty = directory-only detection
    pub exe: &'static str,
    /// 候选缓存目录（可含不存在的路径，扫描阶段过滤） / candidate cache dirs (may not exist; filtered while scanning)
    pub dirs: fn(&Env) -> Vec<PathBuf>,
    pub probe: Option<Probe>,
    /// 同名多版本缓存的枚举器；有则按树状展示并按版本清理 / version enumerator for tree view and per-version cleaning
    pub versions: Option<Grouper>,
    pub clean: Clean,
    pub risk: Risk,
}

impl Tool {
    pub fn name(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.name_en,
            Lang::Zh => self.name_zh,
        }
    }
}

/// 注册表条目构造器：字段一一对应，参数数量即字段数量
#[allow(clippy::too_many_arguments)]
const fn tool(
    name_en: &'static str,
    name_zh: &'static str,
    category: Category,
    exe: &'static str,
    dirs: fn(&Env) -> Vec<PathBuf>,
    probe: Option<Probe>,
    versions: Option<Grouper>,
    clean: Clean,
    risk: Risk,
) -> Tool {
    Tool {
        name_en,
        name_zh,
        category,
        exe,
        dirs,
        probe,
        versions,
        clean,
        risk,
    }
}

use Category::{Ai, Apps, Dev, Game, System};
use Clean::{Command, Delete};
use Risk::{Redownload, Safe};

pub fn registry() -> Vec<Tool> {
    vec![
        tool(
            "npm",
            "npm",
            Dev,
            "npm",
            npm_dirs,
            Some(Probe {
                args: &["config", "get", "cache"],
            }),
            None,
            Command(&["cache", "clean", "--force"]),
            Safe,
        ),
        tool(
            "pnpm",
            "pnpm",
            Dev,
            "pnpm",
            pnpm_dirs,
            Some(Probe {
                args: &["store", "path"],
            }),
            None,
            Command(&["store", "prune"]),
            Safe,
        ),
        tool(
            "yarn",
            "yarn",
            Dev,
            "yarn",
            yarn_dirs,
            None,
            None,
            Command(&["cache", "clean"]),
            Safe,
        ),
        // `-g`：不依赖当前目录的 package.json（无 -g 时在项目外执行报错退出） / works outside a project
        tool(
            "bun",
            "bun",
            Dev,
            "bun",
            bun_dirs,
            None,
            None,
            Command(&["pm", "cache", "rm", "-g"]),
            Safe,
        ),
        tool(
            "pip",
            "pip",
            Dev,
            "pip",
            pip_dirs,
            Some(Probe {
                args: &["cache", "dir"],
            }),
            None,
            Command(&["cache", "purge"]),
            Safe,
        ),
        tool(
            "uv",
            "uv",
            Dev,
            "uv",
            uv_dirs,
            Some(Probe {
                args: &["cache", "dir"],
            }),
            None,
            Command(&["cache", "clean"]),
            Safe,
        ),
        tool(
            "poetry",
            "poetry",
            Dev,
            "poetry",
            poetry_dirs,
            None,
            None,
            Command(&["cache", "clear", "pypi", "--all"]),
            Safe,
        ),
        tool(
            "conda",
            "conda",
            Dev,
            "conda",
            conda_dirs,
            None,
            None,
            Command(&["clean", "--all", "-y"]),
            Safe,
        ),
        tool(
            "scoop cache",
            "scoop 缓存",
            Dev,
            "scoop",
            scoop_dirs,
            None,
            None,
            Command(&["cache", "rm", "*"]),
            Safe,
        ),
        tool(
            "deno",
            "deno",
            Dev,
            "deno",
            deno_dirs,
            None,
            None,
            Command(&["clean"]),
            Safe,
        ),
        tool(
            "go build cache",
            "go 构建缓存",
            Dev,
            "go",
            go_build_dirs,
            Some(Probe {
                args: &["env", "GOCACHE"],
            }),
            None,
            Command(&["clean", "-cache"]),
            Safe,
        ),
        tool(
            "NuGet http cache",
            "NuGet http 缓存",
            Dev,
            "dotnet",
            nuget_http_dirs,
            None,
            None,
            Command(&["nuget", "locals", "http-cache", "--clear"]),
            Safe,
        ),
        tool(
            "JetBrains caches",
            "JetBrains 缓存",
            Dev,
            "",
            jetbrains_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        tool(
            "VS Code caches",
            "VS Code 缓存",
            Dev,
            "code",
            vscode_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        tool(
            "cargo registry/git",
            "cargo registry/git",
            Dev,
            "cargo",
            cargo_dirs,
            None,
            Some(versions::cargo_versions),
            Delete,
            Redownload,
        ),
        tool(
            "go module cache",
            "go 模块缓存",
            Dev,
            "go",
            go_mod_dirs,
            Some(Probe {
                args: &["env", "GOMODCACHE"],
            }),
            Some(versions::go_mod_versions),
            Command(&["clean", "-modcache"]),
            Redownload,
        ),
        tool(
            "NuGet packages",
            "NuGet packages",
            Dev,
            "dotnet",
            nuget_pkg_dirs,
            None,
            Some(versions::nuget_versions),
            Command(&["nuget", "locals", "global-packages", "--clear"]),
            Redownload,
        ),
        tool(
            "gradle caches",
            "gradle 缓存",
            Dev,
            "gradle",
            gradle_dirs,
            None,
            Some(versions::gradle_versions),
            Delete,
            Redownload,
        ),
        tool(
            "maven repository",
            "Maven 仓库",
            Dev,
            "mvn",
            maven_dirs,
            None,
            Some(versions::maven_versions),
            Delete,
            Redownload,
        ),
        tool(
            "Hugging Face hub",
            "Hugging Face hub",
            Ai,
            "huggingface-cli",
            hf_dirs,
            None,
            Some(versions::hf_versions),
            Delete,
            Redownload,
        ),
        tool(
            "NVIDIA DXCache",
            "NVIDIA DXCache",
            Game,
            "",
            nv_dx_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        tool(
            "NVIDIA GLCache",
            "NVIDIA GLCache",
            Game,
            "",
            nv_gl_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        tool(
            "DirectX Shader Cache",
            "DirectX Shader Cache",
            Game,
            "",
            d3ds_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        tool(
            "Steam download cache",
            "Steam 下载缓存",
            Game,
            "",
            steam_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        tool(
            "Steam shader cache",
            "Steam 着色器缓存",
            Game,
            "",
            steam_shader_dirs,
            None,
            None,
            Delete,
            Redownload,
        ),
        tool(
            "Epic Games webcache",
            "Epic Games webcache",
            Game,
            "",
            epic_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        tool(
            "Windows temp files",
            "Windows 临时文件",
            System,
            "",
            temp_dirs,
            None,
            None,
            Delete,
            Safe,
        ),
        // 自动更新后旧版本整目录留在 Apps/；按版本删除，启动器标记的版本不可选
        // auto-updates leave whole old versions in Apps/; deleted per version, the launcher's version is locked
        tool(
            "JianyingPro",
            "剪映专业版",
            Apps,
            "",
            jianying_dirs,
            None,
            Some(versions::app_versions),
            Delete,
            Safe,
        ),
    ]
}

fn windows_or<T>(w: impl FnOnce() -> T, u: impl FnOnce() -> T) -> T {
    if cfg!(windows) { w() } else { u() }
}

/// 候选路径仅 Windows 存在 / candidates exist on Windows only
fn windows_only(dirs: impl FnOnce() -> Vec<PathBuf>) -> Vec<PathBuf> {
    if cfg!(windows) { dirs() } else { vec![] }
}

/// 列出 `root` 下名称以 `prefix` 开头的子目录 / subdirectories of `root` whose name starts with `prefix`
fn subdirs_matching(root: PathBuf, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(&root) else {
        return vec![];
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(prefix))
        })
        .collect()
}

fn npm_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("npm_config_cache")
            .unwrap_or_else(|| windows_or(|| e.local.join("npm-cache"), || e.home.join(".npm"))),
    ]
}

fn pnpm_dirs(e: &Env) -> Vec<PathBuf> {
    vec![e.local.join("pnpm").join("store")]
}

fn yarn_dirs(e: &Env) -> Vec<PathBuf> {
    windows_or(
        || vec![e.local.join("Yarn").join("Cache")],
        || {
            vec![
                e.home.join(".yarn").join("berry").join("cache"),
                e.cache.join("yarn"),
            ]
        },
    )
}

fn bun_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("BUN_INSTALL")
            .unwrap_or_else(|| e.home.join(".bun"))
            .join("install")
            .join("cache"),
    ]
}

fn pip_dirs(e: &Env) -> Vec<PathBuf> {
    vec![e.var_path("PIP_CACHE_DIR").unwrap_or_else(|| {
        windows_or(|| e.local.join("pip").join("cache"), || e.cache.join("pip"))
    })]
}

fn uv_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("UV_CACHE_DIR").unwrap_or_else(|| {
            windows_or(|| e.local.join("uv").join("cache"), || e.cache.join("uv"))
        }),
    ]
}

fn poetry_dirs(e: &Env) -> Vec<PathBuf> {
    vec![windows_or(
        || e.local.join("pypoetry").join("Cache"),
        || e.cache.join("pypoetry").join("cache"),
    )]
}

fn conda_dirs(e: &Env) -> Vec<PathBuf> {
    ["miniconda3", "anaconda3", "miniforge3", "mambaforge"]
        .iter()
        .map(|n| e.home.join(n).join("pkgs"))
        .collect()
}

fn scoop_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| {
        vec![
            e.var_path("SCOOP")
                .unwrap_or_else(|| e.home.join("scoop"))
                .join("cache"),
        ]
    })
}

fn deno_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("DENO_DIR")
            .unwrap_or_else(|| windows_or(|| e.local.join("deno"), || e.cache.join("deno"))),
    ]
}

fn go_build_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("GOCACHE").unwrap_or_else(|| {
            windows_or(|| e.local.join("go-build"), || e.cache.join("go-build"))
        }),
    ]
}

fn go_mod_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("GOMODCACHE")
            .unwrap_or_else(|| e.home.join("go").join("pkg").join("mod")),
    ]
}

fn cargo_dirs(e: &Env) -> Vec<PathBuf> {
    let home = e
        .var_path("CARGO_HOME")
        .unwrap_or_else(|| e.home.join(".cargo"));
    vec![home.join("registry"), home.join("git")]
}

fn nuget_http_dirs(e: &Env) -> Vec<PathBuf> {
    if cfg!(windows) {
        vec![
            e.local.join("NuGet").join("v3-cache"),
            e.local.join("NuGet").join("plugins-cache"),
        ]
    } else {
        vec![e.local.join("NuGet").join("http-cache")]
    }
}

fn nuget_pkg_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("NUGET_PACKAGES")
            .unwrap_or_else(|| e.home.join(".nuget").join("packages")),
    ]
}

fn gradle_dirs(e: &Env) -> Vec<PathBuf> {
    vec![
        e.var_path("GRADLE_USER_HOME")
            .unwrap_or_else(|| e.home.join(".gradle"))
            .join("caches"),
    ]
}

fn maven_dirs(e: &Env) -> Vec<PathBuf> {
    vec![e.home.join(".m2").join("repository")]
}

fn jetbrains_dirs(e: &Env) -> Vec<PathBuf> {
    let root = windows_or(|| e.local.join("JetBrains"), || e.cache.join("JetBrains"));
    let Ok(entries) = fs::read_dir(&root) else {
        return vec![];
    };
    let mut out = vec![];
    for product in entries.flatten().map(|e| e.path()) {
        if !product.is_dir() {
            continue;
        }
        if cfg!(windows) {
            for sub in ["caches", "index", "log"] {
                let d = product.join(sub);
                if d.is_dir() {
                    out.push(d);
                }
            }
        } else {
            out.push(product);
        }
    }
    out
}

fn vscode_dirs(e: &Env) -> Vec<PathBuf> {
    [
        "Cache",
        "Code Cache",
        "CachedData",
        "CachedExtensionVSIXs",
        "GPUCache",
    ]
    .iter()
    .map(|d| e.roaming.join("Code").join(d))
    .collect()
}

fn hf_dirs(e: &Env) -> Vec<PathBuf> {
    let base = e.var_path("HF_HOME").unwrap_or_else(|| {
        windows_or(
            || e.home.join(".cache").join("huggingface"),
            || e.cache.join("huggingface"),
        )
    });
    vec![base.join("hub")]
}

fn nv_dx_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| {
        vec![
            e.local.join("NVIDIA").join("DXCache"),
            e.local.join("NVIDIA Corporation").join("NV_Cache"),
        ]
    })
}

fn nv_gl_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| vec![e.local.join("NVIDIA").join("GLCache")])
}

fn d3ds_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| vec![e.local.join("D3DSCache")])
}

/// Steam 安装目录：注册表 `HKCU\Software\Valve\Steam\SteamPath`，兜底 `%ProgramFiles(x86)%\Steam`
/// Steam install dir: registry `HKCU\Software\Valve\Steam\SteamPath`, falling back to `%ProgramFiles(x86)%\Steam`
fn steam_dir(e: &Env) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let reg = e
        .var_path("SystemRoot")
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"))
        .join("System32")
        .join("reg.exe");
    let from_reg = cleaner::probe(
        &reg,
        &["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"],
        Duration::from_secs(5),
    )
    .and_then(|out| {
        out.lines()
            .find(|l| l.contains("REG_SZ"))
            .and_then(|l| l.split("REG_SZ").nth(1))
            .map(|p| PathBuf::from(p.trim()))
    })
    .filter(|p: &PathBuf| p.is_dir());
    from_reg.or_else(|| {
        let fallback = e.program_files_x86.join("Steam");
        fallback.is_dir().then_some(fallback)
    })
}

fn steam_dirs(e: &Env) -> Vec<PathBuf> {
    steam_dir(e)
        .map(|s| vec![s.join("appcache").join("httpcache")])
        .unwrap_or_default()
}

fn steam_shader_dirs(e: &Env) -> Vec<PathBuf> {
    steam_dir(e)
        .map(|s| vec![s.join("steamapps").join("shadercache")])
        .unwrap_or_default()
}

fn epic_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| subdirs_matching(e.local.join("EpicGamesLauncher").join("Saved"), "webcache"))
}

/// 临时文件：用户 `%TEMP%`、`%TMP%`，以及系统 `%SystemRoot%\Temp`。系统目录通常要管理员权限才能列出，
/// 列不出的候选在扫描阶段跳过（非管理员下不会显示一个永远清不掉的项）
/// Temp files: the user's `%TEMP%` / `%TMP%` and the system's `%SystemRoot%\Temp`. Listing the system one usually needs
/// elevation; candidates that cannot be listed are dropped while scanning.
fn temp_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| {
        let mut dirs = vec![e.temp.clone()];
        dirs.extend(e.var_path("TMP"));
        dirs.extend(e.var_path("SystemRoot").map(|root| root.join("Temp")));
        dirs
    })
}

/// 剪映专业版：`%LOCALAPPDATA%\JianyingPro\Apps\<version>` 每个版本一份完整程序，`Apps\` 根下是启动器
/// JianyingPro: a full copy per version under `Apps\<version>`; the launcher lives in `Apps\` itself
fn jianying_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| vec![e.local.join("JianyingPro").join("Apps")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_resolves_safe_absolute_paths() {
        let env = Env::from_env();
        let tools = registry();
        assert!(tools.len() >= 25);
        let mut with_paths = 0;
        for t in &tools {
            let dirs = (t.dirs)(&env);
            with_paths += usize::from(!dirs.is_empty());
            for d in &dirs {
                assert!(d.is_absolute(), "{}: {}", t.name_en, d.display());
                assert!(
                    d.parent().is_some(),
                    "{}: drive root {}",
                    t.name_en,
                    d.display()
                );
                assert_ne!(d, &env.home, "{}: home", t.name_en);
                assert_ne!(d, &env.local, "{}: AppData root", t.name_en);
                assert_ne!(d, &env.roaming, "{}: AppData root", t.name_en);
            }
            match t.clean {
                Clean::Command(args) => assert!(!args.is_empty(), "{}", t.name_en),
                Clean::Delete => {}
            }
        }
        // 枚举型条目（JetBrains / Epic / Steam）取决于本机安装；其余静态默认路径在 Windows 上必定有候选
        // Enumerated entries (JetBrains / Epic / Steam) depend on what is installed; static defaults always have candidates on Windows
        #[cfg(windows)]
        assert!(
            with_paths >= tools.len() - 4,
            "only {with_paths}/{} entries resolved paths",
            tools.len()
        );
    }

    #[test]
    fn names_are_per_language() {
        let tools = registry();
        let steam = tools
            .iter()
            .find(|t| t.name_en == "Steam download cache")
            .unwrap();
        assert_eq!(steam.name(Lang::En), "Steam download cache");
        assert_eq!(steam.name(Lang::Zh), "Steam 下载缓存");
        let npm = tools.iter().find(|t| t.name_en == "npm").unwrap();
        assert_eq!(npm.name(Lang::Zh), "npm");
        assert_eq!(Category::Game.label(Lang::En), "game");
        assert_eq!(Risk::Redownload.label(Lang::Zh), "需重新下载");
    }

    #[test]
    fn env_overrides_take_precedence() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = Env::from_env();
        env.vars.insert(
            "CARGO_HOME".into(),
            tmp.path().to_string_lossy().into_owned(),
        );
        env.vars.insert(
            "UV_CACHE_DIR".into(),
            tmp.path().join("uvcache").to_string_lossy().into_owned(),
        );
        env.vars.insert(
            "PIP_CACHE_DIR".into(),
            tmp.path().join("pipcache").to_string_lossy().into_owned(),
        );
        env.vars.insert(
            "GOMODCACHE".into(),
            tmp.path().join("gomod").to_string_lossy().into_owned(),
        );
        env.vars.insert(
            "NUGET_PACKAGES".into(),
            tmp.path().join("pkgs").to_string_lossy().into_owned(),
        );
        let get = |name: &str, f: fn(&Env) -> Vec<PathBuf>| {
            registry().into_iter().find(|t| t.name_en == name).unwrap();
            (f)(&env).remove(0)
        };
        assert_eq!(
            get("cargo registry/git", cargo_dirs).parent(),
            Some(tmp.path())
        );
        assert_eq!(get("uv", uv_dirs), tmp.path().join("uvcache"));
        assert_eq!(get("pip", pip_dirs), tmp.path().join("pipcache"));
        assert_eq!(
            get("go module cache", go_mod_dirs),
            tmp.path().join("gomod")
        );
        assert_eq!(
            get("NuGet packages", nuget_pkg_dirs),
            tmp.path().join("pkgs")
        );
    }

    #[cfg(windows)]
    #[test]
    fn temp_covers_user_tmp_and_system_temp() {
        let mut env = Env::from_env();
        env.vars.insert("TMP".into(), "D:\\scratch".into());
        env.vars.insert("SystemRoot".into(), "D:\\win".into());
        let dirs = temp_dirs(&env);
        assert!(dirs.contains(&env.temp), "%TEMP%");
        assert!(dirs.contains(&PathBuf::from("D:\\scratch")), "%TMP%");
        assert!(
            dirs.contains(&PathBuf::from("D:\\win\\Temp")),
            "system temp under %SystemRoot%"
        );
    }

    #[test]
    fn clean_delete_text_is_per_language() {
        assert_eq!(Lang::En.text().clean_delete, "delete directory contents");
        assert_eq!(Lang::Zh.text().clean_delete, "删除目录内容");
        assert_eq!(
            Lang::En.clean_delete_fallback("yarn"),
            "delete directory contents (yarn not on PATH)"
        );
    }
}
