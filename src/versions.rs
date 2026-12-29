// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

//! 多版本缓存：枚举同一名字下的多个版本、按版本归因大小、排序、默认选择策略，以及删除后的 blobs 清扫。
//! Multi-version caches: enumerate the versions behind one name, attribute sizes per version, sort, apply the
//! default selection policy, and sweep orphaned blobs after deletion.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::scan;

/// 「时间很久远」：非最新版本的修改时间早于此即默认选中 / non-newest versions not modified within this window are preselected
pub const OLD_VERSION_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sizing {
    /// 递归统计版本路径 / walk the version paths
    Walk,
    /// 快照目录里是指向 blobs 的符号链接，按链接目标归因（Hugging Face） / snapshots link into blobs
    BlobLinks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// 每组保留最新版本；其余且很久未修改的默认选中 / keep the newest version per group, preselect old ones
    KeepNewest,
    /// 只有未被引用的版本默认选中；被引用的删了要重新下载 / only unreferenced versions are preselected
    ReferencedOnly,
    /// 使用中的版本不可选；其余很久未修改的默认选中（应用的多版本安装）/ the version in use is locked, old ones are preselected
    KeepCurrent,
}

#[derive(Debug, Clone)]
pub struct Version {
    pub name: String,
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    /// 被 refs 引用（Hugging Face） / referenced by `refs/*`
    pub referenced: bool,
    /// 使用中的版本，任何操作都不能选中（应用的多版本安装）/ the version in use, never selectable by any means
    pub current: bool,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub struct Group {
    pub name: String,
    /// 最新在前 / newest first
    pub versions: Vec<Version>,
}

impl Group {
    pub fn bytes(&self) -> u64 {
        self.versions.iter().map(|v| v.bytes).sum()
    }

    pub fn selected_count(&self) -> usize {
        self.versions.iter().filter(|v| v.selected).count()
    }

    /// 全部可选版本都已选中（使用中的版本不计）/ every selectable version selected
    pub fn all_selected(&self) -> bool {
        self.versions.iter().all(|v| v.current || v.selected)
    }

    pub fn set_all(&mut self, selected: bool) {
        for v in &mut self.versions {
            v.selected = selected && !v.current;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Tree {
    /// 按占用降序 / largest first
    pub groups: Vec<Group>,
    pub sizing: Sizing,
    pub policy: Policy,
}

/// 从已解析的缓存目录枚举版本（只做目录枚举，不统计大小） / enumerate versions from resolved cache dirs
pub type Grouper = fn(&[PathBuf]) -> Option<Tree>;

impl Tree {
    pub fn any_selected(&self) -> bool {
        self.groups.iter().any(|g| g.selected_count() > 0)
    }

    pub fn all_selected(&self) -> bool {
        self.groups.iter().all(Group::all_selected)
    }

    pub fn selected_bytes(&self) -> u64 {
        self.groups
            .iter()
            .flat_map(|g| g.versions.iter())
            .filter(|v| v.selected)
            .map(|v| v.bytes)
            .sum()
    }

    pub fn selected_count(&self) -> usize {
        self.groups.iter().map(|g| g.selected_count()).sum()
    }

    pub fn total_count(&self) -> usize {
        self.groups.iter().map(|g| g.versions.len()).sum()
    }

    pub fn set_all(&mut self, selected: bool) {
        for g in &mut self.groups {
            g.set_all(selected);
        }
    }

    pub fn toggle_version(&mut self, group: usize, version: usize) {
        if let Some(v) = self
            .groups
            .get_mut(group)
            .and_then(|g| g.versions.get_mut(version))
            && !v.current
        {
            v.selected = !v.selected;
        }
    }

    /// 所选版本的路径 / paths of the selected versions
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.groups
            .iter()
            .flat_map(|g| g.versions.iter())
            .filter(|v| v.selected)
            .flat_map(|v| v.paths.iter().cloned())
            .collect()
    }

    /// 统计每个版本的大小与修改时间，并排序
    pub fn measure(&mut self, cancel: &AtomicBool) {
        for g in &mut self.groups {
            for v in &mut g.versions {
                v.bytes = 0;
                v.modified = None;
                for p in &v.paths {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Ok(m) = fs::metadata(p) {
                        v.modified = max_time(v.modified, m.modified().ok());
                    }
                    v.bytes += if self.sizing == Sizing::BlobLinks && p.is_dir() {
                        linked_bytes(p, cancel)
                    } else {
                        plain_bytes(p, cancel)
                    };
                }
            }
        }
        self.sort();
    }

    /// 组内最新在前；组按占用降序。Hugging Face 的修订没有版本语义，按时间排序
    fn sort(&mut self) {
        for g in &mut self.groups {
            g.versions.sort_by(|a, b| {
                let by_time = b.modified.cmp(&a.modified);
                if self.policy == Policy::ReferencedOnly {
                    by_time
                } else {
                    version_key(&b.name)
                        .cmp(&version_key(&a.name))
                        .then(by_time)
                }
            });
        }
        self.groups
            .sort_by(|a, b| b.bytes().cmp(&a.bytes()).then(a.name.cmp(&b.name)));
    }

    /// 默认选择。返回是否有选中项。
    /// `ReferencedOnly`：未被引用的修订，且同组被引用的修订确有数据（否则删了就得重新下载，不选）；
    /// `KeepNewest`：每组保留最新版本，其余修改时间早于 `OLD_VERSION_AGE` 的选中（修改时间未知视为很久远）；
    /// `KeepCurrent`：使用中的版本不可选，其余修改时间早于 `OLD_VERSION_AGE` 的选中。
    pub fn select_default(&mut self, now: SystemTime) -> bool {
        let mut any = false;
        for g in &mut self.groups {
            let referenced_bytes: u64 = g
                .versions
                .iter()
                .filter(|v| v.referenced)
                .map(|v| v.bytes)
                .sum();
            for (i, v) in g.versions.iter_mut().enumerate() {
                v.selected = match self.policy {
                    Policy::ReferencedOnly => !v.referenced && referenced_bytes > 0,
                    Policy::KeepNewest => i > 0 && is_old(v.modified, now),
                    Policy::KeepCurrent => !v.current && is_old(v.modified, now),
                };
                any |= v.selected;
            }
        }
        any
    }
}

fn max_time(a: Option<SystemTime>, b: Option<SystemTime>) -> Option<SystemTime> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        _ => b,
    }
}

pub(crate) fn is_old(modified: Option<SystemTime>, now: SystemTime) -> bool {
    modified
        .and_then(|t| now.duration_since(t).ok())
        .is_none_or(|age| age >= OLD_VERSION_AGE)
}

fn plain_bytes(path: &Path, cancel: &AtomicBool) -> u64 {
    if path.is_dir() {
        scan::walk(path, cancel, |_, _| {}).bytes
    } else {
        fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }
}

/// 递归收集 `dir` 下符号链接的路径 / collect the symlinks below `dir`
fn collect_links(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(ft) if ft.is_symlink() => out.push(path),
            Ok(ft) if ft.is_dir() => collect_links(&path, out),
            _ => {}
        }
    }
}

/// 链接指向的文件（相对路径按链接所在目录解析）/ the file a link points to, relative to the link's own directory
fn link_target(link: &Path) -> Option<PathBuf> {
    let target = fs::read_link(link).ok()?;
    Some(match link.parent() {
        Some(base) if target.is_relative() => base.join(target),
        _ => target,
    })
}

/// 快照目录的归因大小：普通文件按自身大小（不跟随链接）+ 符号链接按目标文件大小
/// Attributed size of a snapshot directory: regular files by themselves (links not followed) + link targets
fn linked_bytes(dir: &Path, cancel: &AtomicBool) -> u64 {
    let mut bytes = scan::walk(dir, cancel, |_, _| {}).bytes;
    let mut links = Vec::new();
    collect_links(dir, &mut links);
    for link in links {
        if cancel.load(Ordering::Relaxed) {
            return 0;
        }
        bytes += link_target(&link)
            .and_then(|t| fs::metadata(t).ok())
            .map_or(0, |m| m.len());
    }
    bytes
}

/// 删除快照后清理不再被任何快照引用的 blob。返回 (字节, 错误数)。
/// After snapshots were deleted, remove blobs no snapshot links to anymore.
pub fn sweep_orphan_blobs(dirs: &[PathBuf], cancel: &AtomicBool) -> (u64, u32) {
    let Some(hub) = dirs.first() else {
        return (0, 0);
    };
    let (mut freed, mut errors) = (0u64, 0u32);
    for repo in subdirs(hub) {
        let blobs = repo.join("blobs");
        if !blobs.is_dir() {
            continue;
        }
        let mut referenced = HashSet::new();
        let mut links = Vec::new();
        collect_links(&repo.join("snapshots"), &mut links);
        referenced.extend(
            links
                .iter()
                .filter_map(|l| link_target(l))
                .filter_map(|t| t.file_name().map(|n| n.to_string_lossy().into_owned())),
        );
        let Ok(entries) = fs::read_dir(&blobs) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return (freed, errors);
            }
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if referenced.contains(&name) {
                continue;
            }
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            match crate::cleaner::remove_file(&entry.path()) {
                Ok(()) => freed += len,
                Err(_) => errors += 1,
            }
        }
    }
    (freed, errors)
}

/// 预发布判定：横线后的段以 alpha / beta / rc / snapshot / cr / pre / dev / milestone / preview 开头，或形如 `m1`
/// `-jre`、`-sources`、go 伪版本的 `-20200101-abcdef` 这类后缀不算预发布
fn is_prerelease(v: &str) -> bool {
    v.split('-').skip(1).any(|seg| {
        let s = seg.to_ascii_lowercase();
        const PREFIXES: [&str; 9] = [
            "alpha",
            "beta",
            "rc",
            "snapshot",
            "cr",
            "pre",
            "dev",
            "milestone",
            "preview",
        ];
        PREFIXES.iter().any(|p| s.starts_with(p))
            || s.strip_prefix('m')
                .is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()))
    })
}

/// 版本排序键：预发布 < 正式；数字段按数值比较；无法解析的部分按字符串比较；
/// 首段 ≥ 8 位数字是日期编码的旧命名（剪映 `20231011100919227_1`），排在所有 x.y.z 之后
fn version_key(v: &str) -> (bool, bool, Vec<u64>, String) {
    let release = !is_prerelease(v);
    let numbers: Vec<u64> = v
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(0))
        .collect();
    // a leading run of 8+ digits is a date-coded name and sorts below every x.y.z
    let dated = numbers.first().is_none_or(|n| *n >= 10_000_000);
    (release, !dated, numbers, v.to_string())
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

/// 查找名为 `name` 的目录（递归）
fn find_dirs_named(dir: &Path, name: &str, out: &mut Vec<PathBuf>) {
    for sub in subdirs(dir) {
        if file_name(&sub) == name {
            out.push(sub);
        } else {
            find_dirs_named(&sub, name, out);
        }
    }
}

fn read_refs(dir: &Path) -> HashSet<String> {
    let mut refs = HashSet::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return refs;
    };
    for entry in entries.flatten() {
        if entry.path().is_file()
            && let Ok(content) = fs::read_to_string(entry.path())
        {
            refs.insert(content.trim().to_string());
        }
    }
    refs
}

#[derive(Default)]
struct Builder {
    map: BTreeMap<String, BTreeMap<String, Version>>,
}

impl Builder {
    fn push(&mut self, group: &str, version: &str, path: PathBuf) {
        let v = self
            .map
            .entry(group.to_string())
            .or_default()
            .entry(version.to_string())
            .or_insert_with(|| Version {
                name: version.to_string(),
                paths: vec![],
                bytes: 0,
                modified: None,
                referenced: false,
                current: false,
                selected: false,
            });
        // 同一路径可能由多个条目推出（go 的解压目录按每个文件各推一次）/ the same path may be derived twice
        if !v.paths.contains(&path) {
            v.paths.push(path);
        }
    }

    fn mark_referenced(&mut self, group: &str, version: &str) {
        if let Some(v) = self.map.get_mut(group).and_then(|g| g.get_mut(version)) {
            v.referenced = true;
        }
    }

    fn build(self, sizing: Sizing, policy: Policy) -> Option<Tree> {
        (!self.map.is_empty()).then(|| Tree {
            groups: self
                .map
                .into_iter()
                .map(|(name, versions)| Group {
                    name,
                    versions: versions.into_values().collect(),
                })
                .collect(),
            sizing,
            policy,
        })
    }
}

/// Hugging Face hub：`hub/<models|datasets|spaces>--org--name/snapshots/<sha>`，`refs/*` 的内容是当前 sha
pub fn hf_versions(dirs: &[PathBuf]) -> Option<Tree> {
    let hub = dirs.first()?;
    let mut b = Builder::default();
    for repo in subdirs(hub) {
        let name = file_name(&repo);
        if !name.contains("--") {
            continue;
        }
        let refs = read_refs(&repo.join("refs"));
        for snap in subdirs(&repo.join("snapshots")) {
            let sha = file_name(&snap);
            b.push(&name, &sha, snap);
            if refs.contains(&sha) {
                b.mark_referenced(&name, &sha);
            }
        }
    }
    b.build(Sizing::BlobLinks, Policy::ReferencedOnly)
}

/// `serde-1.0.219`、`abistr-0.2.0-rc3` → (`serde`, `1.0.219`)：在最右侧的「-数字」处切分
fn split_crate_version(s: &str) -> Option<(&str, &str)> {
    for (i, _) in s.match_indices('-').rev() {
        let rest = &s[i + 1..];
        if rest.starts_with(|c: char| c.is_ascii_digit()) {
            return Some((&s[..i], rest));
        }
    }
    None
}

/// cargo：`registry/{src,cache}/<index>/<crate>-<version>[.crate]`
pub fn cargo_versions(dirs: &[PathBuf]) -> Option<Tree> {
    let registry = dirs.iter().find(|d| file_name(d) == "registry")?;
    let mut b = Builder::default();
    for sub in ["src", "cache"] {
        for index in subdirs(&registry.join(sub)) {
            let Ok(entries) = fs::read_dir(&index) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = file_name(&entry.path());
                let stem = name.strip_suffix(".crate").unwrap_or(&name);
                if let Some((name, version)) = split_crate_version(stem) {
                    b.push(name, version, entry.path());
                }
            }
        }
    }
    b.build(Sizing::Walk, Policy::KeepNewest)
}

/// NuGet：`packages/<Id>/<version>/`
pub fn nuget_versions(dirs: &[PathBuf]) -> Option<Tree> {
    let packages = dirs.first()?;
    let mut b = Builder::default();
    for pkg in subdirs(packages) {
        let id = file_name(&pkg);
        for ver in subdirs(&pkg) {
            b.push(&id, &file_name(&ver), ver);
        }
    }
    b.build(Sizing::Walk, Policy::KeepNewest)
}

/// `<tag … value="X" …>` 里的 value
fn xml_attr(xml: &str, tag: &str) -> Option<String> {
    let after = xml.split(&format!("<{tag} ")).nth(1)?;
    after
        .split("value=\"")
        .nth(1)?
        .split('"')
        .next()
        .map(str::to_string)
}

/// 启动器要启动的版本：`*Packet.xml` 的 `full_appver`、`appver`，其次 `Configure.ini` 的 `last_version`。
/// The version the launcher starts: `full_appver` / `appver` from `*Packet.xml`, else `last_version` from `Configure.ini`.
fn launcher_version(apps: &Path) -> Option<String> {
    let entries = fs::read_dir(apps).ok()?;
    let mut ini_version = None;
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path()) else {
            continue;
        };
        if entry.path().extension().is_some_and(|e| e == "xml") {
            for tag in ["full_appver", "appver"] {
                if let Some(v) = xml_attr(&text, tag) {
                    return Some(v);
                }
            }
        } else if ini_version.is_none() {
            ini_version = text
                .lines()
                .find_map(|l| l.trim().strip_prefix("last_version="))
                .map(str::to_string);
        }
    }
    ini_version
}

/// 目录名与启动器标记匹配：完全相同，或只多出 `.build` 后缀（`appver=11.5.0` ↔ `11.5.0.14471`）
fn is_marked_version(dir: &str, mark: &str) -> bool {
    dir == mark || dir.strip_prefix(mark).is_some_and(|r| r.starts_with('.'))
}

/// 应用多版本安装（剪映专业版）：`<App>/Apps/<version>/` 每个版本一份完整程序，`Apps/` 根下是启动器及其配置。
/// 启动器标记的版本是使用中的版本；没有标记时取最新。
/// Applications that keep every version (JianyingPro): `<App>/Apps/<version>/`. The version the launcher
/// marks is in use; without a mark the newest one is.
pub fn app_versions(dirs: &[PathBuf]) -> Option<Tree> {
    let apps = dirs.first()?;
    let group = apps.parent().map(file_name).unwrap_or_default();
    let mut b = Builder::default();
    for ver in subdirs(apps) {
        let name = file_name(&ver);
        if looks_like_version(&name) {
            b.push(&group, &name, ver);
        }
    }
    let mut tree = b.build(Sizing::Walk, Policy::KeepCurrent)?;
    let versions = &mut tree.groups[0].versions;
    let marked = launcher_version(apps).and_then(|mark| {
        versions
            .iter()
            .position(|v| is_marked_version(&v.name, &mark))
    });
    let current = marked.or_else(|| {
        versions
            .iter()
            .enumerate()
            .max_by_key(|(_, v)| version_key(&v.name))
            .map(|(i, _)| i)
    })?;
    versions[current].current = true;
    Some(tree)
}

/// gradle：`caches/modules-2/files-2.1/<group>/<artifact>/<version>/`
pub fn gradle_versions(dirs: &[PathBuf]) -> Option<Tree> {
    let caches = dirs.first()?;
    let mut b = Builder::default();
    for group in subdirs(&caches.join("modules-2").join("files-2.1")) {
        for artifact in subdirs(&group) {
            let name = format!("{}:{}", file_name(&group), file_name(&artifact));
            for ver in subdirs(&artifact) {
                b.push(&name, &file_name(&ver), ver);
            }
        }
    }
    b.build(Sizing::Walk, Policy::KeepNewest)
}

fn looks_like_version(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_digit())
}

/// 某目录的子目录全是版本号时，它就是 artifact 目录，组名为 `<group.path>:<artifact>`；否则继续向下
fn walk_maven(dir: &Path, group: &str, b: &mut Builder) {
    let subs = subdirs(dir);
    if !subs.is_empty() && subs.iter().all(|p| looks_like_version(&file_name(p))) {
        let artifact = file_name(dir);
        let name = if group.is_empty() {
            artifact
        } else {
            format!("{group}:{artifact}")
        };
        for v in subs {
            b.push(&name, &file_name(&v), v);
        }
        return;
    }
    let own = file_name(dir);
    let child_group = if group.is_empty() {
        own
    } else {
        format!("{group}.{own}")
    };
    for s in &subs {
        walk_maven(s, &child_group, b);
    }
}

/// maven：`repository/<group/path>/<artifact>/<version>/`
pub fn maven_versions(dirs: &[PathBuf]) -> Option<Tree> {
    let repo = dirs.first()?;
    let mut b = Builder::default();
    for top in subdirs(repo) {
        walk_maven(&top, "", &mut b);
    }
    b.build(Sizing::Walk, Policy::KeepNewest)
}

/// go 模块缓存：`cache/download/<module>/@v/<version>.{zip,ziphash,mod,info}` + 解压目录 `<module>@<version>`
pub fn go_mod_versions(dirs: &[PathBuf]) -> Option<Tree> {
    let mod_root = dirs.first()?;
    let download = mod_root.join("cache").join("download");
    let mut at_v_dirs = vec![];
    find_dirs_named(&download, "@v", &mut at_v_dirs);
    let mut b = Builder::default();
    for at_v in at_v_dirs {
        let Some(parent) = at_v.parent() else {
            continue;
        };
        let Ok(module) = parent.strip_prefix(&download) else {
            continue;
        };
        let module = module.to_string_lossy().replace('\\', "/");
        let Ok(entries) = fs::read_dir(&at_v) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = file_name(&entry.path());
            let Some((version, _)) = name.rsplit_once('.') else {
                continue;
            };
            b.push(&module, version, entry.path());
            let extracted = mod_root.join(format!("{module}@{version}"));
            if extracted.is_dir() {
                b.push(&module, version, extracted);
            }
        }
    }
    b.build(Sizing::Walk, Policy::KeepNewest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, len: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, vec![0u8; len]).unwrap();
    }

    fn set_old(path: &Path) {
        fs::set_times(
            path,
            fs::FileTimes::new().set_modified(SystemTime::now() - 90 * OLD_VERSION_AGE),
        )
        .unwrap();
    }

    fn names(tree: &Tree) -> Vec<(String, Vec<String>)> {
        tree.groups
            .iter()
            .map(|g| {
                (
                    g.name.clone(),
                    g.versions.iter().map(|v| v.name.clone()).collect(),
                )
            })
            .collect()
    }

    fn selections(tree: &Tree) -> Vec<Vec<bool>> {
        tree.groups
            .iter()
            .map(|g| g.versions.iter().map(|v| v.selected).collect())
            .collect()
    }

    #[test]
    fn version_key_orders_numbers_and_prereleases() {
        assert!(version_key("1.10.0") > version_key("1.9.9"));
        assert!(version_key("33.0-jre") > version_key("32.0.1"));
        assert!(version_key("0.2.0") > version_key("0.2.0-rc3"));
        assert!(
            version_key("33.0-jre") > version_key("33.0-android"),
            "同为正式版时按字符串比较"
        );
        assert!(
            version_key("2.0.0") > version_key("2.0.0-M1"),
            "M1 里程碑为预发布"
        );
        assert!(is_prerelease("1.0-SNAPSHOT") && is_prerelease("1.0.2-beta.1"));
        assert!(!is_prerelease("33.0-jre") && !is_prerelease("v0.9.0-20200101000000-abcdef123456"));
        assert_eq!(version_key("v1"), version_key("v1"));
        assert!(
            version_key("4.8.0") > version_key("20231011100919227_1"),
            "日期编码的旧命名排在所有 x.y.z 之后"
        );
    }

    #[test]
    fn split_crate_version_uses_rightmost_digit_hyphen() {
        assert_eq!(
            split_crate_version("serde-1.0.219"),
            Some(("serde", "1.0.219"))
        );
        assert_eq!(
            split_crate_version("abistr-0.2.0-rc3"),
            Some(("abistr", "0.2.0-rc3"))
        );
        assert_eq!(
            split_crate_version("windows-sys-0.2.28"),
            Some(("windows-sys", "0.2.28"))
        );
        assert_eq!(split_crate_version("serde"), None);
        assert_eq!(
            split_crate_version("serde-rc3"),
            None,
            "横线后不是数字则不是版本"
        );
    }

    #[test]
    fn cargo_tree_keeps_newest_and_preselects_old_versions() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = tmp.path().join("registry");
        let index = registry.join("src").join("index");
        write(&index.join("serde-1.0.0/src/lib.rs"), 100);
        write(&index.join("serde-1.0.2/src/lib.rs"), 200);
        write(&index.join("serde-1.0.1/src/lib.rs"), 300);
        write(
            &registry
                .join("cache")
                .join("index")
                .join("serde-1.0.2.crate"),
            50,
        );
        write(&index.join("windows-sys-0.2.28/src/lib.rs"), 10);
        set_old(&index.join("serde-1.0.0"));
        set_old(&index.join("serde-1.0.1"));
        let mut tree = cargo_versions(std::slice::from_ref(&registry)).unwrap();
        tree.measure(&AtomicBool::new(false));
        tree.select_default(SystemTime::now());
        assert_eq!(
            names(&tree),
            vec![
                (
                    "serde".to_string(),
                    vec!["1.0.2".into(), "1.0.1".into(), "1.0.0".into()]
                ),
                ("windows-sys".to_string(), vec!["0.2.28".into()]),
            ]
        );
        assert_eq!(
            selections(&tree),
            vec![vec![false, true, true], vec![false]],
            "最新版本与单版本组不选"
        );
        let newest = &tree.groups[0].versions[0];
        assert_eq!(
            (newest.bytes, newest.paths.len()),
            (250, 2),
            "src 目录与 .crate 文件合并到同一版本"
        );
        assert_eq!(tree.selected_bytes(), 400);
        assert_eq!(tree.selected_paths().len(), 2);
    }

    #[test]
    fn recent_non_newest_versions_stay_unselected() {
        let tmp = tempfile::tempdir().unwrap();
        let packages = tmp.path().join("packages");
        write(&packages.join("Serde/1.0.0/a.dll"), 10);
        write(&packages.join("Serde/1.0.1/a.dll"), 10);
        write(&packages.join("Serde/1.0.2-beta.1/a.dll"), 10);
        let mut tree = nuget_versions(&[packages]).unwrap();
        tree.measure(&AtomicBool::new(false));
        assert!(
            !tree.select_default(SystemTime::now()),
            "刚修改的旧版本不选"
        );
        assert_eq!(
            names(&tree)[0].1,
            vec!["1.0.1", "1.0.0", "1.0.2-beta.1"],
            "预发布排在所有正式版之后"
        );
    }

    #[test]
    fn app_tree_locks_the_launcher_version_and_preselects_old_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let apps = tmp.path().join("JianyingPro").join("Apps");
        write(&apps.join("11.5.0.14471/JianyingPro.exe"), 300);
        write(&apps.join("11.1.0.14287/JianyingPro.exe"), 200);
        write(&apps.join("4.8.0.10791/JianyingPro.exe"), 100);
        write(&apps.join("20231011100919227_1/leftover"), 5);
        write(&apps.join("JianyingPro.exe"), 50);
        write(&apps.join("Shared/lib.dll"), 999);
        fs::write(
            apps.join("JianyingProPacket.xml"),
            "<packet><appver value=\"11.5.0\" /><full_appver value=\"11.5.0.14471\" /></packet>",
        )
        .unwrap();
        fs::write(
            apps.join("Configure.ini"),
            "\u{feff}[jianyingpro]\nlast_version=11.1.0.14287\n",
        )
        .unwrap();
        for old in ["11.1.0.14287", "4.8.0.10791", "20231011100919227_1"] {
            set_old(&apps.join(old));
        }
        let mut tree = app_versions(std::slice::from_ref(&apps)).unwrap();
        tree.measure(&AtomicBool::new(false));
        assert!(tree.select_default(SystemTime::now()));
        let group = &tree.groups[0];
        assert_eq!(group.name, "JianyingPro", "组名取应用目录名");
        assert_eq!(
            group
                .versions
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>(),
            [
                "11.5.0.14471",
                "11.1.0.14287",
                "4.8.0.10791",
                "20231011100919227_1"
            ],
            "日期编码的旧命名排在最后；启动器文件与非版本目录不计"
        );
        assert!(
            group.versions[0].current,
            "Packet.xml 的 full_appver 是使用中的版本"
        );
        assert_eq!(
            selections(&tree),
            vec![vec![false, true, true, true]],
            "只有非当前且很久未修改的选中"
        );
        assert_eq!(
            (tree.selected_bytes(), tree.selected_paths().len()),
            (305, 3)
        );

        tree.set_all(true);
        assert_eq!(
            selections(&tree),
            vec![vec![false, true, true, true]],
            "使用中的版本不可选"
        );
        assert!(tree.all_selected(), "使用中的版本不计入「全部选中」");
        tree.toggle_version(0, 0);
        assert!(!tree.groups[0].versions[0].selected);
        tree.set_all(false);
        assert_eq!(selections(&tree), vec![vec![false; 4]]);
        assert!(!tree.all_selected());
    }

    #[test]
    fn app_tree_falls_back_to_ini_then_newest() {
        let tmp = tempfile::tempdir().unwrap();
        let apps = tmp.path().join("CapCut").join("Apps");
        write(&apps.join("20231011100919227_1/a"), 1);
        write(&apps.join("11.5.0.14471/a"), 2);
        fs::write(
            apps.join("Configure.ini"),
            "last_version=20231011100919227_1\n",
        )
        .unwrap();
        let tree = app_versions(std::slice::from_ref(&apps)).unwrap();
        assert_eq!(tree.groups[0].name, "CapCut");
        assert!(
            tree.groups[0]
                .versions
                .iter()
                .find(|v| v.name == "20231011100919227_1")
                .unwrap()
                .current,
            "没有 Packet.xml 时用 Configure.ini 的 last_version"
        );

        fs::remove_file(apps.join("Configure.ini")).unwrap();
        let mut tree = app_versions(std::slice::from_ref(&apps)).unwrap();
        tree.measure(&AtomicBool::new(false));
        let newest = &tree.groups[0].versions[0];
        assert!(
            newest.current && newest.name == "11.5.0.14471",
            "没有任何标记时取最新版本，日期编码名不算最新"
        );
        assert!(!tree.select_default(SystemTime::now()), "刚修改的版本不选");
    }

    #[test]
    fn maven_tree_groups_by_dotted_path() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repository");
        write(
            &repo.join("com/google/guava/guava/33.0-jre/guava-33.0-jre.jar"),
            10,
        );
        write(
            &repo.join("com/google/guava/guava/32.1.3-jre/guava-32.1.3-jre.jar"),
            10,
        );
        write(
            &repo.join("aopalliance/aopalliance/1.0/aopalliance-1.0.jar"),
            10,
        );
        write(
            &repo.join("com/google/guava/guava/maven-metadata-local.xml"),
            1,
        );
        let mut tree = maven_versions(&[repo]).unwrap();
        tree.measure(&AtomicBool::new(false));
        let mut got = names(&tree);
        got.sort();
        assert_eq!(
            got,
            vec![
                (
                    "aopalliance:aopalliance".to_string(),
                    vec!["1.0".to_string()]
                ),
                (
                    "com.google.guava:guava".to_string(),
                    vec!["33.0-jre".to_string(), "32.1.3-jre".to_string()]
                ),
            ]
        );
    }

    #[test]
    fn gradle_tree_uses_three_fixed_levels() {
        let tmp = tempfile::tempdir().unwrap();
        let caches = tmp.path().join("caches");
        write(
            &caches.join("modules-2/files-2.1/org.slf4j/slf4j-api/2.0.13/abc/slf4j-api-2.0.13.jar"),
            10,
        );
        write(
            &caches.join("modules-2/files-2.1/org.slf4j/slf4j-api/2.0.9/def/slf4j-api-2.0.9.jar"),
            10,
        );
        let mut tree = gradle_versions(&[caches]).unwrap();
        tree.measure(&AtomicBool::new(false));
        assert_eq!(
            names(&tree),
            vec![(
                "org.slf4j:slf4j-api".to_string(),
                vec!["2.0.13".to_string(), "2.0.9".to_string()]
            )]
        );
    }

    #[test]
    fn go_tree_merges_archive_and_extracted_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("mod");
        let at_v = root
            .join("cache")
            .join("download")
            .join("github.com")
            .join("pkg")
            .join("errors")
            .join("@v");
        write(&at_v.join("v0.9.1.zip"), 10);
        write(&at_v.join("v0.9.1.mod"), 2);
        write(&at_v.join("v0.9.1.info"), 1);
        write(&at_v.join("v0.9.0.zip"), 10);
        write(&at_v.join("list"), 3);
        write(&root.join("github.com/pkg/errors@v0.9.1/errors.go"), 5);
        let mut tree = go_mod_versions(&[root]).unwrap();
        tree.measure(&AtomicBool::new(false));
        assert_eq!(
            names(&tree),
            vec![(
                "github.com/pkg/errors".to_string(),
                vec!["v0.9.1".to_string(), "v0.9.0".to_string()]
            )]
        );
        assert_eq!(
            tree.groups[0].versions[0].paths.len(),
            4,
            "zip/mod/info + 解压目录"
        );
        assert_eq!(tree.groups[0].versions[0].bytes, 18);
    }

    #[test]
    fn hf_tree_preselects_only_unreferenced_revisions_and_sweeps_orphans() {
        let tmp = tempfile::tempdir().unwrap();
        let hub = tmp.path().join("hub");
        let repo = hub.join("models--org--model");
        let blobs = repo.join("blobs");
        write(&blobs.join("aaaa"), 100);
        write(&blobs.join("bbbb"), 500);
        write(&blobs.join("cccc"), 300);
        write(&repo.join("refs").join("main"), 0);
        fs::write(repo.join("refs").join("main"), "bbbbbbbb\n").unwrap();
        // 复制模式（无符号链接）：快照里是普通文件
        write(&repo.join("snapshots").join("bbbbbbbb").join("w.bin"), 500);
        write(&repo.join("snapshots").join("aaaaaaaa").join("w.bin"), 100);
        write(
            &repo.join("snapshots").join("aaaaaaaa").join("extra.bin"),
            300,
        );
        fs::create_dir_all(
            hub.join("models--org--other")
                .join("snapshots")
                .join("cccc"),
        )
        .unwrap();
        let mut tree = hf_versions(std::slice::from_ref(&hub)).unwrap();
        tree.measure(&AtomicBool::new(false));
        assert!(tree.select_default(SystemTime::now()));
        let got = names(&tree);
        assert_eq!(got.len(), 2);
        let model = &got
            .iter()
            .find(|(n, _)| n == "models--org--model")
            .unwrap()
            .1;
        assert_eq!(model.len(), 2);
        assert!(
            tree.groups
                .iter()
                .find(|g| g.name == "models--org--model")
                .unwrap()
                .versions
                .iter()
                .any(|v| v.referenced && !v.selected)
        );
        assert!(
            tree.groups
                .iter()
                .find(|g| g.name == "models--org--model")
                .unwrap()
                .versions
                .iter()
                .any(|v| !v.referenced && v.selected)
        );
        assert!(
            !tree
                .groups
                .iter()
                .find(|g| g.name == "models--org--other")
                .unwrap()
                .versions[0]
                .selected,
            "被引用修订没有数据时，未引用修订是唯一的数据，不选"
        );
        let (freed, errors) = sweep_orphan_blobs(&[hub], &AtomicBool::new(false));
        assert_eq!(
            (freed, errors),
            (900, 0),
            "复制模式下没有链接，所有 blob 都视为孤儿"
        );
        assert!(!blobs.join("aaaa").exists());
    }

    #[cfg(unix)]
    #[test]
    fn hf_links_attribute_blob_sizes_and_sweep_keeps_referenced() {
        let tmp = tempfile::tempdir().unwrap();
        let hub = tmp.path().join("hub");
        let repo = hub.join("models--org--model");
        let blobs = repo.join("blobs");
        write(&blobs.join("aaaa"), 100);
        write(&blobs.join("bbbb"), 500);
        write(&blobs.join("cccc"), 300);
        let snap_b = repo.join("snapshots").join("bbbbbbbb");
        let snap_a = repo.join("snapshots").join("aaaaaaaa");
        fs::create_dir_all(&snap_b).unwrap();
        fs::create_dir_all(&snap_a).unwrap();
        std::os::unix::fs::symlink("../../blobs/bbbb", snap_b.join("w.bin")).unwrap();
        std::os::unix::fs::symlink("../../blobs/aaaa", snap_a.join("w.bin")).unwrap();
        std::os::unix::fs::symlink("../../blobs/cccc", snap_a.join("x.bin")).unwrap();
        fs::create_dir_all(repo.join("refs")).unwrap();
        fs::write(repo.join("refs").join("main"), "bbbbbbbb\n").unwrap();
        let mut tree = hf_versions(std::slice::from_ref(&hub)).unwrap();
        tree.measure(&AtomicBool::new(false));
        tree.select_default(SystemTime::now());
        let group = &tree.groups[0];
        let by_name = |n: &str| group.versions.iter().find(|v| v.name == n).unwrap();
        assert_eq!(by_name("bbbbbbbb").bytes, 500);
        assert_eq!(by_name("aaaaaaaa").bytes, 400, "符号链接按目标大小归因");
        assert_eq!(tree.selected_bytes(), 400);
        // 删除所选快照后清扫：aaaa / cccc 成为孤儿被删，bbbb 仍被 bbbbbbbb 引用而保留
        fs::remove_dir_all(&snap_a).unwrap();
        let (freed, errors) = sweep_orphan_blobs(&[hub], &AtomicBool::new(false));
        assert_eq!((freed, errors), (400, 0));
        assert!(blobs.join("bbbb").exists());
        assert!(!blobs.join("cccc").exists());
        assert!(!blobs.join("aaaa").exists());
    }

    #[test]
    fn hf_keeps_unreferenced_revision_when_referenced_one_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("hub").join("models--org--m");
        fs::create_dir_all(repo.join("refs")).unwrap();
        fs::write(repo.join("refs").join("main"), "bbbbbbbb\n").unwrap();
        fs::create_dir_all(repo.join("snapshots").join("bbbbbbbb")).unwrap();
        write(
            &repo.join("snapshots").join("aaaaaaaa").join("w.bin"),
            3_000,
        );
        let mut tree = hf_versions(&[tmp.path().join("hub")]).unwrap();
        tree.measure(&AtomicBool::new(false));
        assert!(
            !tree.select_default(SystemTime::now()),
            "main 指向空快照：旧修订是唯一的数据，默认不选"
        );
        let bytes_of = |name: &str| {
            tree.groups[0]
                .versions
                .iter()
                .find(|v| v.name == name)
                .unwrap()
                .bytes
        };
        assert_eq!((bytes_of("bbbbbbbb"), bytes_of("aaaaaaaa")), (0, 3_000));
    }

    #[test]
    fn toggles_and_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = tmp.path().join("registry");
        write(&registry.join("src").join("i").join("a-1.0.0/f"), 10);
        write(&registry.join("src").join("i").join("a-1.0.1/f"), 10);
        write(&registry.join("src").join("i").join("b-2.0/f"), 10);
        let mut tree = cargo_versions(&[registry]).unwrap();
        tree.measure(&AtomicBool::new(false));
        tree.set_all(true);
        assert!(tree.all_selected() && tree.selected_count() == 3);
        tree.toggle_version(0, 1);
        assert_eq!(tree.selected_count(), 2);
        tree.groups[0].set_all(false);
        assert_eq!(tree.selected_count(), 1);
        assert_eq!(tree.selected_paths().len(), 1);
        tree.set_all(false);
        assert!(!tree.any_selected() && tree.selected_paths().is_empty());
    }

    #[test]
    fn empty_dirs_yield_no_tree() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(cargo_versions(&[tmp.path().join("registry")]).is_none());
        assert!(hf_versions(&[tmp.path().join("hub")]).is_none());
        assert!(nuget_versions(&[tmp.path().join("packages")]).is_none());
        assert!(gradle_versions(&[tmp.path().join("caches")]).is_none());
        assert!(maven_versions(&[tmp.path().join("repository")]).is_none());
        assert!(go_mod_versions(&[tmp.path().join("mod")]).is_none());
    }
}
