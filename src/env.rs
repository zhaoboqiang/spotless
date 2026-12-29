// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

use std::collections::HashMap;
use std::path::PathBuf;

/// 与缓存位置相关的环境变量；`Env::from_env` 时快照，测试可直接构造
const ENV_KEYS: &[&str] = &[
    "PATH",
    "PATHEXT",
    "LOCALAPPDATA",
    "APPDATA",
    "TEMP",
    "TMP",
    "SystemRoot",
    "ProgramFiles(x86)",
    "CARGO_HOME",
    "UV_CACHE_DIR",
    "PIP_CACHE_DIR",
    "GRADLE_USER_HOME",
    "NUGET_PACKAGES",
    "GOMODCACHE",
    "GOCACHE",
    "HF_HOME",
    "BUN_INSTALL",
    "DENO_DIR",
    "npm_config_cache",
    "SCOOP",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
];

/// 环境快照：常用目录 + 相关环境变量
#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
    /// Windows `%LOCALAPPDATA%`；Linux `~/.local/share`；macOS `~/Library/Application Support`
    pub local: PathBuf,
    /// Windows `%APPDATA%`；Linux `~/.config`；macOS `~/Library/Application Support`
    pub roaming: PathBuf,
    /// Linux `~/.cache`；macOS `~/Library/Caches`；Windows 同 `local`
    pub cache: PathBuf,
    /// Windows `%TEMP%`；其他平台 `std::env::temp_dir()`
    pub temp: PathBuf,
    /// Windows `%ProgramFiles(x86)%`
    pub program_files_x86: PathBuf,
    pub vars: HashMap<String, String>,
}

impl Env {
    pub fn from_env() -> Env {
        let mut vars = HashMap::new();
        for key in ENV_KEYS {
            if let Ok(v) = std::env::var(key)
                && !v.is_empty()
            {
                vars.insert((*key).to_string(), v);
            }
        }
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let v = |k: &str| vars.get(k).map(PathBuf::from);

        #[cfg(windows)]
        let (local, roaming, cache, temp) = {
            let local = v("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
            let temp = v("TEMP").unwrap_or_else(|| local.join("Temp"));
            let roaming = v("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
            (local.clone(), roaming, local, temp)
        };
        #[cfg(target_os = "macos")]
        let (local, roaming, cache, temp) = {
            let lib = home.join("Library");
            (
                lib.join("Application Support"),
                lib.join("Application Support"),
                lib.join("Caches"),
                std::env::temp_dir(),
            )
        };
        #[cfg(not(any(windows, target_os = "macos")))]
        let (local, roaming, cache, temp) = (
            v("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share")),
            v("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            v("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")),
            std::env::temp_dir(),
        );

        let program_files_x86 =
            v("ProgramFiles(x86)").unwrap_or_else(|| PathBuf::from("C:\\Program Files (x86)"));
        Env {
            home,
            local,
            roaming,
            cache,
            temp,
            program_files_x86,
            vars,
        }
    }

    pub fn var(&self, key: &str) -> Option<&str> {
        self.vars.get(key).map(String::as_str)
    }

    pub fn var_path(&self, key: &str) -> Option<PathBuf> {
        self.vars.get(key).map(PathBuf::from)
    }

    fn path_dirs(&self) -> impl Iterator<Item = PathBuf> + '_ {
        let sep = if cfg!(windows) { ';' } else { ':' };
        self.var("PATH")
            .unwrap_or("")
            .split(sep)
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
    }

    /// 在 PATH 中解析可执行文件：Windows 按 PATHEXT（忽略无扩展名的 shell 脚本垫片），类 Unix 按可执行位
    pub fn find_exe(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() {
            return None;
        }
        let found;
        #[cfg(windows)]
        {
            let exts: Vec<String> = self
                .var("PATHEXT")
                .map(|p| {
                    p.split(';')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_else(|| {
                    [".COM", ".EXE", ".BAT", ".CMD"]
                        .iter()
                        .map(|s| s.to_string())
                        .collect()
                });
            found = Self::path_dirs(self)
                .flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}"))))
                .find(|p| p.is_file());
        }
        #[cfg(not(windows))]
        {
            found = Self::path_dirs(self)
                .map(|d| d.join(name))
                .find(|p| p.is_file() && is_executable(p));
        }
        found
    }
}

#[cfg(not(windows))]
fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn env_with_path(dir: &Path) -> Env {
        let mut vars = HashMap::new();
        vars.insert("PATH".to_string(), dir.to_string_lossy().into_owned());
        #[cfg(windows)]
        vars.insert("PATHEXT".to_string(), ".COM;.EXE;.BAT;.CMD".to_string());
        Env {
            home: dir.to_path_buf(),
            local: dir.to_path_buf(),
            roaming: dir.to_path_buf(),
            cache: dir.to_path_buf(),
            temp: dir.to_path_buf(),
            program_files_x86: dir.to_path_buf(),
            vars,
        }
    }

    #[test]
    #[cfg(windows)]
    fn find_exe_uses_pathext_and_skips_bare_shims() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("npm"), b"").unwrap();
        let env = env_with_path(tmp.path());
        assert_eq!(env.find_exe("npm"), None, "无扩展名的 sh 垫片不可执行");
        std::fs::write(tmp.path().join("npm.cmd"), b"").unwrap();
        assert_eq!(env.find_exe("npm"), Some(tmp.path().join("npm.CMD")));
        assert_eq!(env.find_exe(""), None);
        assert_eq!(env.find_exe("missing"), None);
    }

    #[test]
    #[cfg(not(windows))]
    fn find_exe_checks_executable_bit() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("tool");
        std::fs::write(&exe, b"").unwrap();
        let env = env_with_path(tmp.path());
        assert_eq!(env.find_exe("tool"), None);
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(env.find_exe("tool"), Some(exe));
    }

    #[test]
    fn from_env_has_absolute_home() {
        let env = Env::from_env();
        assert!(env.home.is_absolute(), "{}", env.home.display());
    }
}
