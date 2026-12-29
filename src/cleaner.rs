// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// stderr 读取完成的等待上限：子进程已退出但孙进程仍持有管道时不无限等待
const STDERR_DRAIN: Duration = Duration::from_millis(500);

/// Windows: 子进程不继承控制台，避免干扰 TUI
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn command(exe: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// 运行官方「打印缓存路径」命令并返回 stdout；超时、非零退出或无法启动返回 `None`
pub fn probe(exe: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = command(exe, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                kill_tree(&mut child);
                let _ = child.wait();
                break false;
            }
        }
    };
    if !ok {
        return None;
    }
    reader
        .join()
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// 运行中的官方清理命令：stdout 丢弃，stderr 由独立线程收集（避免管道阻塞）
pub struct Running {
    child: std::process::Child,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_done: Arc<AtomicBool>,
}

/// 终止子进程整棵树（Windows 上 `.cmd` 垫片 → cmd.exe → 实际进程，仅 kill 父进程会留下孙进程占住管道）
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let tree_killed = command(Path::new("taskkill"), &["/PID", pid.as_str(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .and_then(|mut c| c.wait())
            .is_ok_and(|s| s.success());
        if !tree_killed {
            let _ = child.kill();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = child.kill();
    }
}

impl Running {
    pub fn spawn(exe: &Path, args: &[&str]) -> io::Result<Running> {
        let mut child = command(exe, args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let stderr_done = Arc::new(AtomicBool::new(false));
        if let Some(mut pipe) = child.stderr.take() {
            let (buf, done) = (Arc::clone(&stderr), Arc::clone(&stderr_done));
            std::thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                loop {
                    match pipe.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.lock().unwrap().extend_from_slice(&chunk[..n]),
                    }
                }
                done.store(true, Ordering::Relaxed);
            });
        } else {
            stderr_done.store(true, Ordering::Relaxed);
        }
        Ok(Running {
            child,
            stderr,
            stderr_done,
        })
    }

    /// 已结束返回退出状态
    pub fn poll(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    pub fn kill(&mut self) {
        kill_tree(&mut self.child);
    }

    /// 必须在 `poll` 返回 `Some` 之后调用；最多等待 `STDERR_DRAIN` 收齐 stderr
    pub fn take_stderr(&mut self) -> String {
        let deadline = Instant::now() + STDERR_DRAIN;
        while !self.stderr_done.load(Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let buf = std::mem::take(&mut *self.stderr.lock().unwrap());
        String::from_utf8_lossy(&buf).into_owned()
    }
}

/// 只读文件先清除只读属性再删（git 对象、go 模块缓存等在 Windows 上为只读）
#[allow(clippy::permissions_set_readonly_false)]
pub(crate) fn remove_file(path: &Path) -> io::Result<()> {
    let err = match fs::remove_file(path) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    if err.kind() != io::ErrorKind::PermissionDenied {
        return Err(err);
    }
    let mut perm = fs::metadata(path)?.permissions();
    perm.set_readonly(false);
    fs::set_permissions(path, perm)?;
    fs::remove_file(path)
}

/// 递归删除 `root` 的内容，保留 `root` 本身。
/// 符号链接只删链接本身；被占用 / 无权限的条目计入返回的 `errors`，不中断。
/// `on_progress` 周期回调累计已删字节数；`cancel` 为真时提前返回。
/// 返回 `(已删字节, 错误数)`。
pub fn delete_contents(
    root: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64),
) -> (u64, u32) {
    struct Node {
        path: PathBuf,
        emptied: bool,
    }
    let mut stack = vec![Node {
        path: root.to_path_buf(),
        emptied: false,
    }];
    let (mut errors, mut deleted, mut since) = (0u32, 0u64, 0u32);
    while let Some(node) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return (deleted, errors);
        }
        if node.emptied {
            if node.path != root && fs::remove_dir(&node.path).is_err() {
                errors += 1;
            }
            continue;
        }
        let entries = match fs::read_dir(&node.path) {
            Ok(e) => e,
            Err(_) => {
                errors += 1;
                continue;
            }
        };
        stack.push(Node {
            path: node.path,
            emptied: true,
        });
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => {
                    errors += 1;
                    continue;
                }
            };
            let path = entry.path();
            let ft = match entry.file_type() {
                Ok(t) => t,
                Err(_) => {
                    errors += 1;
                    continue;
                }
            };
            if ft.is_symlink() {
                if fs::remove_file(&path)
                    .or_else(|_| fs::remove_dir(&path))
                    .is_err()
                {
                    errors += 1;
                }
                continue;
            }
            if ft.is_dir() {
                stack.push(Node {
                    path,
                    emptied: false,
                });
                continue;
            }
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            match remove_file(&path) {
                Ok(()) => deleted += len,
                Err(_) => errors += 1,
            }
            since += 1;
            if since >= 32 {
                since = 0;
                if cancel.load(Ordering::Relaxed) {
                    return (deleted, errors);
                }
                on_progress(deleted);
            }
        }
    }
    on_progress(deleted);
    (deleted, errors)
}

/// 删除文件或整个目录（含目录本身）。返回 (字节, 错误数)。
/// Remove a file, or a directory including itself. Returns `(bytes, errors)`.
pub fn remove_path(path: &Path, cancel: &AtomicBool, on_progress: impl FnMut(u64)) -> (u64, u32) {
    if path.is_dir() {
        let (bytes, errors) = delete_contents(path, cancel, on_progress);
        if errors == 0 && fs::remove_dir(path).is_err() {
            return (bytes, errors + 1);
        }
        (bytes, errors)
    } else {
        let len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        match remove_file(path) {
            Ok(()) => (len, 0),
            Err(_) => (0, 1),
        }
    }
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
    fn remove_path_removes_files_and_whole_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("dir/a/f"), 10);
        write(&tmp.path().join("dir/b"), 5);
        write(&tmp.path().join("file.bin"), 7);
        assert_eq!(
            remove_path(&tmp.path().join("dir"), &AtomicBool::new(false), |_| {}),
            (15, 0)
        );
        assert_eq!(
            remove_path(
                &tmp.path().join("file.bin"),
                &AtomicBool::new(false),
                |_| {}
            ),
            (7, 0)
        );
        assert!(!tmp.path().join("dir").exists());
        assert_eq!(
            remove_path(&tmp.path().join("missing"), &AtomicBool::new(false), |_| {}),
            (0, 1)
        );
    }

    #[test]
    fn delete_contents_keeps_root_and_reports_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("cache");
        write(&root.join("a/b/f1"), 10);
        write(&root.join("a/f2"), 20);
        write(&root.join("f3"), 5);
        let mut last = 0;
        let (bytes, errors) = delete_contents(&root, &AtomicBool::new(false), |b| last = b);
        assert_eq!((bytes, errors), (35, 0));
        assert_eq!(last, 35);
        assert!(root.is_dir(), "根目录保留");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn delete_contents_cancel_keeps_files() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("f"), 10);
        let (bytes, _) = delete_contents(tmp.path(), &AtomicBool::new(true), |_| {});
        assert_eq!(bytes, 0);
        assert!(tmp.path().join("f").is_file());
    }

    #[cfg(windows)]
    #[test]
    fn delete_contents_counts_locked_file_and_clears_readonly() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let locked = tmp.path().join("locked");
        write(&locked, 10);
        let _hold = fs::OpenOptions::new()
            .write(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();
        let ro = tmp.path().join("readonly");
        write(&ro, 7);
        let mut perm = fs::metadata(&ro).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&ro, perm).unwrap();
        let (bytes, errors) = delete_contents(tmp.path(), &AtomicBool::new(false), |_| {});
        assert_eq!((bytes, errors), (7, 1));
        assert!(locked.is_file(), "被占用文件保留");
        assert!(!ro.exists(), "只读文件被删除");
    }

    #[test]
    fn probe_returns_stdout_or_none() {
        let (exe, args): (PathBuf, &[&str]) = if cfg!(windows) {
            (PathBuf::from("cmd"), &["/C", "echo", "hello"])
        } else {
            (PathBuf::from("sh"), &["-c", "echo hello"])
        };
        assert_eq!(
            probe(&exe, args, Duration::from_secs(10)),
            Some("hello\r\n".into())
        );
        let missing = if cfg!(windows) { "exit /b 3" } else { "exit 3" };
        let args_fail: &[&str] = if cfg!(windows) {
            &["/C", missing]
        } else {
            &["-c", missing]
        };
        assert_eq!(probe(&exe, args_fail, Duration::from_secs(10)), None);
        assert_eq!(
            probe(
                Path::new("definitely-missing-bin"),
                &[],
                Duration::from_secs(1)
            ),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn kill_terminates_process_tree_and_releases_pipe_promptly() {
        let mut running =
            Running::spawn(Path::new("cmd"), &["/C", "ping -n 20 127.0.0.1"]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        running.kill();
        let status = loop {
            if let Some(s) = running.poll() {
                break s;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "kill 后 cmd.exe 应很快退出"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(!status.success());
        let _ = running.take_stderr();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "孙进程不应继续占住 stderr 管道"
        );
    }

    #[test]
    fn running_collects_stderr_after_exit() {
        let (exe, args): (PathBuf, &[&str]) = if cfg!(windows) {
            (PathBuf::from("cmd"), &["/C", "echo oops 1>&2 & exit /b 2"])
        } else {
            (PathBuf::from("sh"), &["-c", "echo oops >&2; exit 2"])
        };
        let mut running = Running::spawn(&exe, args).unwrap();
        let status = loop {
            if let Some(s) = running.poll() {
                break s;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(status.code(), Some(2));
        assert_eq!(running.take_stderr().trim(), "oops");
    }
}
