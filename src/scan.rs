// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// 每处理多少个条目回报一次进度并检查取消
const BATCH: u32 = 256;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WalkResult {
    pub bytes: u64,
    pub files: u64,
    pub errors: u32,
}

/// 递归统计 `root` 下文件总字节数。
/// 不跟随符号链接 / junction；`on_progress(bytes, files)` 在遍历中周期回调累计值。
/// `cancel` 为真时提前返回（结果为已统计的部分）。无法读取的条目计入 `errors`。
pub fn walk(root: &Path, cancel: &AtomicBool, mut on_progress: impl FnMut(u64, u64)) -> WalkResult {
    let mut res = WalkResult::default();
    let mut stack = vec![root.to_path_buf()];
    let mut since = 0u32;
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return res;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => {
                res.errors += 1;
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => {
                    res.errors += 1;
                    continue;
                }
            };
            let ft = match entry.file_type() {
                Ok(t) => t,
                Err(_) => {
                    res.errors += 1;
                    continue;
                }
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
                continue;
            }
            if ft.is_file() {
                match entry.metadata() {
                    Ok(m) => res.bytes += m.len(),
                    Err(_) => res.errors += 1,
                }
                res.files += 1;
            }
            since += 1;
            if since >= BATCH {
                since = 0;
                if cancel.load(Ordering::Relaxed) {
                    return res;
                }
                on_progress(res.bytes, res.files);
            }
        }
    }
    res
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

    #[test]
    fn walk_sums_nested_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(&root.join("a/f1"), 100);
        write(&root.join("a/b/f2"), 30);
        write(&root.join("top"), 5);
        let mut reports = 0;
        let r = walk(root, &AtomicBool::new(false), |_, _| reports += 1);
        assert_eq!(
            r,
            WalkResult {
                bytes: 135,
                files: 3,
                errors: 0
            }
        );
        assert_eq!(reports, 0, "不足一个批次不回报");
    }

    #[test]
    fn walk_missing_dir_is_one_error() {
        let tmp = tempfile::tempdir().unwrap();
        let r = walk(&tmp.path().join("nope"), &AtomicBool::new(false), |_, _| {});
        assert_eq!(
            r,
            WalkResult {
                errors: 1,
                ..WalkResult::default()
            }
        );
    }

    #[test]
    fn walk_reports_progress_every_batch() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..600 {
            write(&tmp.path().join(format!("f{i}")), 1);
        }
        let (mut reports, mut last) = (0, 0);
        walk(tmp.path(), &AtomicBool::new(false), |bytes, _| {
            reports += 1;
            last = bytes;
        });
        assert_eq!(reports, 2);
        assert_eq!(last, 512);
    }

    #[test]
    fn walk_cancel_stops_immediately() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("f"), 10);
        let r = walk(tmp.path(), &AtomicBool::new(true), |_, _| {
            panic!("取消后不应回报")
        });
        assert_eq!(r, WalkResult::default());
    }

    #[cfg(unix)]
    #[test]
    fn walk_does_not_follow_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("big"), 1000);
        std::os::unix::fs::symlink(outside.path(), tmp.path().join("link")).unwrap();
        let r = walk(tmp.path(), &AtomicBool::new(false), |_, _| {});
        assert_eq!(r, WalkResult::default());
    }

    #[cfg(windows)]
    #[test]
    fn walk_does_not_follow_junctions() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("big"), 1000);
        let link = tmp.path().join("link");
        let out = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let r = walk(tmp.path(), &AtomicBool::new(false), |_, _| {});
        assert_eq!(r, WalkResult::default());
        std::fs::remove_dir(&link).unwrap();
    }
}
