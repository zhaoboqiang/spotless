// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

//! 工具注册表：每个缓存条目的分类、路径解析、官方清理命令与风险等级。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crate::cleaner;
use crate::env::Env;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Dev,
    Ai,
    Game,
    System,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dev => "开发",
            Self::Ai => "AI",
            Self::Game => "游戏",
            Self::System => "系统",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Dev => 0,
            Self::Ai => 1,
            Self::Game => 2,
            Self::System => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// 可自动重建
    Safe,
    /// 清理后需要重新下载
    Redownload,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Self::Safe => "安全 · 可自动重建",
            Self::Redownload => "需重新下载",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Clean {
    /// 官方 CLI：可执行文件为 `Tool::exe`
    Command(&'static [&'static str]),
    /// 官方无 CLI：递归删除缓存目录内容，保留目录本身
    Delete,
}

impl Clean {
    pub fn label(self, exe: &str) -> String {
        match self {
            Self::Command(args) => format!("{exe} {}", args.join(" ")),
            Self::Delete => "删除目录内容".to_string(),
        }
    }
}

/// 官方「打印缓存路径」命令：stdout 每行一个路径
#[derive(Debug, Clone, Copy)]
pub struct Probe {
    pub args: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct Tool {
    pub name: &'static str,
    pub category: Category,
    /// PATH 中探测的可执行文件名；空串表示仅按目录探测
    pub exe: &'static str,
    /// 候选缓存目录（可含不存在的路径，扫描阶段过滤）
    pub dirs: fn(&Env) -> Vec<PathBuf>,
    pub probe: Option<Probe>,
    pub clean: Clean,
    pub risk: Risk,
}

const fn tool(
    name: &'static str,
    category: Category,
    exe: &'static str,
    dirs: fn(&Env) -> Vec<PathBuf>,
    probe: Option<Probe>,
    clean: Clean,
    risk: Risk,
) -> Tool {
    Tool {
        name,
        category,
        exe,
        dirs,
        probe,
        clean,
        risk,
    }
}

use Category::{Ai, Dev, Game, System};
use Clean::{Command, Delete};
use Risk::{Redownload, Safe};

pub fn registry() -> Vec<Tool> {
    vec![
        tool(
            "npm",
            Dev,
            "npm",
            npm_dirs,
            Some(Probe {
                args: &["config", "get", "cache"],
            }),
            Command(&["cache", "clean", "--force"]),
            Safe,
        ),
        tool(
            "pnpm",
            Dev,
            "pnpm",
            pnpm_dirs,
            Some(Probe {
                args: &["store", "path"],
            }),
            Command(&["store", "prune"]),
            Safe,
        ),
        tool(
            "yarn",
            Dev,
            "yarn",
            yarn_dirs,
            None,
            Command(&["cache", "clean"]),
            Safe,
        ),
        // `-g`：不依赖当前目录的 package.json（无 -g 时在项目外执行报错退出）
        tool(
            "bun",
            Dev,
            "bun",
            bun_dirs,
            None,
            Command(&["pm", "cache", "rm", "-g"]),
            Safe,
        ),
        tool(
            "pip",
            Dev,
            "pip",
            pip_dirs,
            Some(Probe {
                args: &["cache", "dir"],
            }),
            Command(&["cache", "purge"]),
            Safe,
        ),
        tool(
            "uv",
            Dev,
            "uv",
            uv_dirs,
            Some(Probe {
                args: &["cache", "dir"],
            }),
            Command(&["cache", "clean"]),
            Safe,
        ),
        tool(
            "poetry",
            Dev,
            "poetry",
            poetry_dirs,
            None,
            Command(&["cache", "clear", "pypi", "--all"]),
            Safe,
        ),
        tool(
            "conda",
            Dev,
            "conda",
            conda_dirs,
            None,
            Command(&["clean", "--all", "-y"]),
            Safe,
        ),
        tool(
            "scoop cache",
            Dev,
            "scoop",
            scoop_dirs,
            None,
            Command(&["cache", "rm", "*"]),
            Safe,
        ),
        tool(
            "deno",
            Dev,
            "deno",
            deno_dirs,
            None,
            Command(&["clean"]),
            Safe,
        ),
        tool(
            "go build cache",
            Dev,
            "go",
            go_build_dirs,
            Some(Probe {
                args: &["env", "GOCACHE"],
            }),
            Command(&["clean", "-cache"]),
            Safe,
        ),
        tool(
            "NuGet http cache",
            Dev,
            "dotnet",
            nuget_http_dirs,
            None,
            Command(&["nuget", "locals", "http-cache", "--clear"]),
            Safe,
        ),
        tool(
            "JetBrains caches",
            Dev,
            "",
            jetbrains_dirs,
            None,
            Delete,
            Safe,
        ),
        tool(
            "VS Code caches",
            Dev,
            "code",
            vscode_dirs,
            None,
            Delete,
            Safe,
        ),
        tool(
            "cargo registry/git",
            Dev,
            "cargo",
            cargo_dirs,
            None,
            Delete,
            Redownload,
        ),
        tool(
            "go module cache",
            Dev,
            "go",
            go_mod_dirs,
            Some(Probe {
                args: &["env", "GOMODCACHE"],
            }),
            Command(&["clean", "-modcache"]),
            Redownload,
        ),
        tool(
            "NuGet packages",
            Dev,
            "dotnet",
            nuget_pkg_dirs,
            None,
            Command(&["nuget", "locals", "global-packages", "--clear"]),
            Redownload,
        ),
        tool(
            "gradle caches",
            Dev,
            "gradle",
            gradle_dirs,
            None,
            Delete,
            Redownload,
        ),
        tool(
            "maven repository",
            Dev,
            "mvn",
            maven_dirs,
            None,
            Delete,
            Redownload,
        ),
        tool(
            "Hugging Face hub",
            Ai,
            "huggingface-cli",
            hf_dirs,
            None,
            Delete,
            Redownload,
        ),
        tool("NVIDIA DXCache", Game, "", nv_dx_dirs, None, Delete, Safe),
        tool("NVIDIA GLCache", Game, "", nv_gl_dirs, None, Delete, Safe),
        tool(
            "DirectX Shader Cache",
            Game,
            "",
            d3ds_dirs,
            None,
            Delete,
            Safe,
        ),
        tool("Steam 下载缓存", Game, "", steam_dirs, None, Delete, Safe),
        tool(
            "Steam 着色器缓存",
            Game,
            "",
            steam_shader_dirs,
            None,
            Delete,
            Redownload,
        ),
        tool(
            "Epic Games webcache",
            Game,
            "",
            epic_dirs,
            None,
            Delete,
            Safe,
        ),
        tool(
            "Windows 临时文件",
            System,
            "",
            temp_dirs,
            None,
            Delete,
            Safe,
        ),
    ]
}

fn windows_or<T>(w: impl FnOnce() -> T, u: impl FnOnce() -> T) -> T {
    if cfg!(windows) { w() } else { u() }
}

/// 候选路径仅 Windows 存在
fn windows_only(dirs: impl FnOnce() -> Vec<PathBuf>) -> Vec<PathBuf> {
    if cfg!(windows) { dirs() } else { vec![] }
}

/// 列出 `root` 下名称以 `prefix` 开头的子目录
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
fn steam_dir(e: &Env) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let reg = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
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

fn temp_dirs(e: &Env) -> Vec<PathBuf> {
    windows_only(|| vec![e.temp.clone()])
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
                assert!(d.is_absolute(), "{}: {}", t.name, d.display());
                assert!(d.parent().is_some(), "{}: 盘符根 {}", t.name, d.display());
                assert_ne!(d, &env.home, "{}: 用户目录", t.name);
                assert_ne!(d, &env.local, "{}: AppData 根", t.name);
                assert_ne!(d, &env.roaming, "{}: AppData 根", t.name);
            }
            match t.clean {
                Clean::Command(args) => assert!(!args.is_empty(), "{}", t.name),
                Clean::Delete => {}
            }
        }
        // 枚举型条目（JetBrains / Epic / Steam）取决于本机安装；其余静态默认路径在 Windows 上必定有候选
        #[cfg(windows)]
        assert!(
            with_paths >= tools.len() - 4,
            "仅 {with_paths}/{} 个条目解析出路径",
            tools.len()
        );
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
            registry().into_iter().find(|t| t.name == name).unwrap();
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

    #[test]
    fn clean_label_matches_command() {
        let npm = registry().into_iter().find(|t| t.name == "npm").unwrap();
        assert_eq!(npm.clean.label("npm"), "npm cache clean --force");
        assert_eq!(Clean::Delete.label("cargo"), "删除目录内容");
    }
}
