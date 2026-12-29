// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::cleaner::{self, Running};
use crate::env::Env;
use crate::i18n::Lang;
use crate::registry::{Clean, Risk, Tool};
use crate::scan;
use crate::util::fmt_bytes;
use crate::versions::{self, Sizing, Tree};

/// 主循环 tick
pub const TICK: Duration = Duration::from_millis(100);
/// 官方「打印缓存路径」子进程超时
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// 并发扫描线程数
const SCAN_WORKERS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanKind {
    Initial,
    Post,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Cleaned,
    /// 部分文件被占用 / 无权限，已跳过
    Partial,
    Failed,
}

/// 失败原因，语言无关；渲染时由 `Note::render` 翻译 / language-neutral failure reason
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// 官方命令无法启动 / the official command could not be started
    Spawn { exe: String, error: String },
    /// 官方命令非零退出：`status` 为 ExitStatus 的 Display 输出，`stderr` 为首行
    Exit { status: String, stderr: String },
}

impl Note {
    pub fn render(&self, lang: Lang) -> String {
        match self {
            Note::Spawn { exe, error } => lang.note_spawn(exe, error),
            Note::Exit { status, stderr } => lang.note_exit(status, stderr),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub freed: u64,
    pub errors: u32,
    pub elapsed: Duration,
    pub note: Option<Note>,
    pub status: Status,
}

/// 底部状态消息，语言无关；`App::status_text` 渲染 / footer status, language-neutral
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMsg {
    Selected {
        n: usize,
        bytes: u64,
    },
    NothingSelected,
    Cancelling,
    Finished {
        cancelled: bool,
        n: usize,
        freed: u64,
    },
}

pub struct Item {
    pub tool: Tool,
    pub exe: Option<PathBuf>,
    /// 已去重、实际存在的缓存目录
    pub dirs: Vec<PathBuf>,
    pub bytes: u64,
    pub files: u64,
    pub errors: u32,
    pub scanned: bool,
    pub selected: bool,
    pub outcome: Option<Outcome>,
    /// 同名多版本缓存（有则按版本选择与清理） / same-name versions, selected and cleaned per version
    pub tree: Option<Tree>,
}

impl Item {
    fn new(tool: Tool) -> Item {
        Item {
            tool,
            exe: None,
            dirs: vec![],
            bytes: 0,
            files: 0,
            errors: 0,
            scanned: false,
            selected: false,
            outcome: None,
            tree: None,
        }
    }

    fn reset_scan(&mut self) {
        self.exe = None;
        self.dirs.clear();
        self.bytes = 0;
        self.files = 0;
        self.errors = 0;
        self.scanned = false;
        self.selected = false;
        self.outcome = None;
        self.tree = None;
    }

    pub fn installed(&self) -> bool {
        self.exe.is_some() || !self.dirs.is_empty()
    }

    /// 所选项占用的字节：多版本条目只计所选版本 / bytes backing the selection (selected versions only for trees)
    pub fn selected_bytes(&self) -> u64 {
        self.tree
            .as_ref()
            .map_or(self.bytes, |t| t.selected_bytes())
    }

    /// 是否全部选中（`a` 键的判断依据） / every cleanable unit selected
    pub fn is_fully_selected(&self) -> bool {
        self.tree
            .as_ref()
            .map_or(self.selected, |t| t.all_selected())
    }

    /// 实际采用的清理策略：多版本条目按版本删除；官方命令需要可执行文件在 PATH 中，否则退化为删除目录内容
    pub fn effective_clean(&self) -> Clean {
        match self.tool.clean {
            Clean::Command(_) if self.exe.is_some() && self.tree.is_none() => self.tool.clean,
            _ => Clean::Delete,
        }
    }
}

/// 清单中的一行：条目、版本组或版本 / one row of the list: item, version group or version
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowRef {
    Item(usize),
    Group(usize, usize),
    Version(usize, usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Scanning,
    Idle,
    Cleaning,
}

pub enum Step {
    Command { running: Running },
    Delete,
    PostScan,
}

pub struct Cleaning {
    pub queue: Vec<usize>,
    pub pos: usize,
    pub item_started: Instant,
    /// 进度条分母：条目总量或多版本条目所选版本量 / progress denominator
    pub before: u64,
    /// 清理前的条目总量，用于计算实际释放 / item total before cleaning, for the freed figure
    pub item_total_before: u64,
    pub deleted: u64,
    pub item_errors: u32,
    pub item_note: Option<Note>,
    pub step: Step,
    pub freed_total: u64,
    pub cancel_requested: bool,
}

enum Msg {
    Resolved {
        generation: u64,
        id: usize,
        exe: Option<PathBuf>,
        dirs: Vec<PathBuf>,
    },
    Scan {
        generation: u64,
        id: usize,
        kind: ScanKind,
        bytes: u64,
        files: u64,
        errors: u32,
        done: bool,
    },
    /// 多版本树已枚举并测量；`None` 表示没有版本 / the version tree was measured; `None` = no versions
    Tree {
        generation: u64,
        id: usize,
        tree: Option<Tree>,
    },
    Delete {
        generation: u64,
        id: usize,
        bytes: u64,
        done: bool,
        errors: u32,
    },
}

pub struct App {
    pub tools: Arc<Vec<Tool>>,
    pub env: Env,
    pub items: Vec<Item>,
    pub cursor: usize,
    pub phase: Phase,
    pub generation: u64,
    /// 未完成的初始扫描数
    pub pending: usize,
    pub cleaning: Option<Cleaning>,
    pub lang: Lang,
    pub status: Option<StatusMsg>,
    /// 已展开的 (条目, 版本组)；组为 None 表示条目本身 / expanded (item, group) nodes
    pub expanded: HashSet<(usize, Option<usize>)>,
    pub ticks: u64,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
}

impl App {
    pub fn new(tools: Vec<Tool>, env: Env, lang: Lang) -> App {
        let (tx, rx) = channel();
        let items = tools.iter().map(|t| Item::new(*t)).collect();
        let mut app = App {
            tools: Arc::new(tools),
            env,
            items,
            cursor: 0,
            phase: Phase::Idle,
            generation: 0,
            pending: 0,
            cleaning: None,
            lang,
            status: None,
            expanded: HashSet::new(),
            ticks: 0,
            tx,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        app.start_scan();
        app
    }

    pub fn start_scan(&mut self) {
        self.generation += 1;
        self.cancel.store(false, Ordering::Relaxed);
        for it in &mut self.items {
            it.reset_scan();
        }
        self.pending = self.items.len();
        self.phase = Phase::Scanning;
        self.status = None;
        self.expanded.clear();
        let jobs: Vec<usize> = (0..self.items.len()).collect();
        spawn_scan(
            jobs,
            Arc::clone(&self.tools),
            self.env.clone(),
            self.tx.clone(),
            self.generation,
            ScanKind::Initial,
            Arc::clone(&self.cancel),
        );
    }

    pub fn total_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }

    pub fn selected_summary(&self) -> (usize, u64) {
        self.items
            .iter()
            .filter(|i| i.selected)
            .fold((0, 0), |(n, b), i| (n + 1, b + i.selected_bytes()))
    }

    /// 当前可见的清单行（展开的树节点插入其中） / visible rows, with expanded tree nodes interleaved
    pub fn rows(&self) -> Vec<RowRef> {
        let mut rows = Vec::with_capacity(self.items.len());
        for (i, it) in self.items.iter().enumerate() {
            rows.push(RowRef::Item(i));
            if let Some(tree) = &it.tree
                && self.expanded.contains(&(i, None))
            {
                // 只有一个版本组的树（应用多版本安装）不显示组行，版本直接挂在条目下
                // single-group trees (application versions) skip the group row
                let single = tree.groups.len() == 1;
                for (g, group) in tree.groups.iter().enumerate() {
                    if !single {
                        rows.push(RowRef::Group(i, g));
                    }
                    if single || self.expanded.contains(&(i, Some(g))) {
                        rows.extend((0..group.versions.len()).map(|v| RowRef::Version(i, g, v)));
                    }
                }
            }
        }
        rows
    }

    /// 底部状态栏文本（空表示无消息）
    pub fn status_text(&self) -> String {
        match self.status {
            None => String::new(),
            Some(StatusMsg::Selected { n, bytes }) => {
                self.lang.status_selected(n, &fmt_bytes(bytes))
            }
            Some(StatusMsg::NothingSelected) => {
                self.lang.text().status_nothing_selected.to_string()
            }
            Some(StatusMsg::Cancelling) => self.lang.text().status_cancelling.to_string(),
            Some(StatusMsg::Finished {
                cancelled,
                n,
                freed,
            }) => self.lang.status_finished(cancelled, n, &fmt_bytes(freed)),
        }
    }

    /// 处理后台消息；扫描完成时排序并进入 Idle
    pub fn drain_msgs(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Resolved {
                    generation,
                    id,
                    exe,
                    dirs,
                } if generation == self.generation => {
                    let it = &mut self.items[id];
                    it.exe = exe;
                    it.dirs = dirs;
                }
                Msg::Scan {
                    generation,
                    id,
                    kind,
                    bytes,
                    files,
                    errors,
                    done,
                } if generation == self.generation => {
                    {
                        let it = &mut self.items[id];
                        it.bytes = bytes;
                        it.files = files;
                        it.errors = errors;
                    }
                    if !done {
                        continue;
                    }
                    match kind {
                        ScanKind::Initial => {
                            self.items[id].scanned = true;
                            self.pending -= 1;
                            if self.pending == 0 {
                                self.on_scan_complete();
                            }
                        }
                        ScanKind::Post => self.on_post_scan(id, bytes, errors),
                    }
                }
                Msg::Tree {
                    generation,
                    id,
                    tree,
                } if generation == self.generation => {
                    let it = &mut self.items[id];
                    it.tree = tree;
                    if it.tree.is_some() {
                        it.selected = it.tree.as_ref().is_some_and(|t| t.any_selected());
                    }
                }
                Msg::Delete {
                    generation,
                    id,
                    bytes,
                    done,
                    errors,
                } if generation == self.generation => {
                    let Some(c) = self.cleaning.as_mut() else {
                        continue;
                    };
                    if c.queue[c.pos] != id {
                        continue;
                    }
                    if !done {
                        c.deleted = bytes;
                    } else {
                        self.on_delete_done(id, errors);
                    }
                }
                _ => {}
            }
        }
    }

    fn on_scan_complete(&mut self) {
        for it in &mut self.items {
            it.selected = match &it.tree {
                // 多版本条目的默认选择由版本策略决定（扫描线程已应用）
                Some(tree) => tree.any_selected(),
                None => it.installed() && it.bytes > 0 && it.tool.risk == Risk::Safe,
            };
        }
        self.expanded.clear();
        self.items.sort_by(|a, b| {
            a.tool
                .category
                .rank()
                .cmp(&b.tool.category.rank())
                .then(b.bytes.cmp(&a.bytes))
                .then(a.tool.name_en.cmp(b.tool.name_en))
        });
        self.cursor = 0;
        self.phase = Phase::Idle;
        self.refresh_status();
    }

    /// 返回 true 退出程序
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('c') if ctrl || key.code == KeyCode::Char('q') => {
                if self.phase == Phase::Cleaning {
                    self.cancel_clean();
                } else {
                    return true;
                }
            }
            KeyCode::Esc if self.phase == Phase::Cleaning => self.cancel_clean(),
            KeyCode::Char('l') => self.lang = self.lang.toggle(),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Right if self.phase == Phase::Idle => self.expand_current(Some(true)),
            KeyCode::Left if self.phase == Phase::Idle => self.expand_current(Some(false)),
            KeyCode::Enter if self.phase == Phase::Idle => self.expand_current(None),
            KeyCode::Char(' ') if self.phase == Phase::Idle => self.toggle_current_row(),
            KeyCode::Char('a') if self.phase == Phase::Idle => self.toggle_all(),
            KeyCode::Char('c') if self.phase == Phase::Idle => self.start_clean(),
            KeyCode::Char('r') if self.phase == Phase::Idle => self.start_scan(),
            _ => {}
        }
        false
    }

    fn move_cursor(&mut self, delta: isize) {
        let n = self.rows().len();
        if n == 0 {
            return;
        }
        self.cursor = (self.cursor as isize + delta).clamp(0, n as isize - 1) as usize;
    }

    fn clamp_cursor(&mut self) {
        let n = self.rows().len();
        if self.cursor >= n {
            self.cursor = n.saturating_sub(1);
        }
    }

    /// 展开 / 折叠光标处的条目或版本组；`None` 为切换 / expand or collapse the node under the cursor
    fn expand_current(&mut self, open: Option<bool>) {
        let Some(row) = self.rows().get(self.cursor).copied() else {
            return;
        };
        let key = match row {
            RowRef::Item(i) if self.items[i].tree.is_some() => (i, None),
            RowRef::Group(i, g) => (i, Some(g)),
            _ => return,
        };
        let open = open.unwrap_or(!self.expanded.contains(&key));
        if open {
            self.expanded.insert(key);
        } else {
            self.expanded.remove(&key);
        }
        self.clamp_cursor();
    }

    fn toggle_current_row(&mut self) {
        let Some(row) = self.rows().get(self.cursor).copied() else {
            return;
        };
        match row {
            RowRef::Item(i) => {
                if self.items[i].installed() {
                    if let Some(tree) = &mut self.items[i].tree {
                        let all = tree.all_selected();
                        tree.set_all(!all);
                    } else {
                        self.items[i].selected = !self.items[i].selected;
                    }
                    self.sync_item_selection(i);
                }
            }
            RowRef::Group(i, g) => {
                if let Some(group) = self.items[i]
                    .tree
                    .as_mut()
                    .and_then(|t| t.groups.get_mut(g))
                {
                    let all = group.all_selected();
                    group.set_all(!all);
                }
                self.sync_item_selection(i);
            }
            RowRef::Version(i, g, v) => {
                if let Some(tree) = &mut self.items[i].tree {
                    tree.toggle_version(g, v);
                }
                self.sync_item_selection(i);
            }
        }
        self.refresh_status();
    }

    /// 条目级 `selected` 跟随其版本树 / keep the item-level flag in sync with its tree
    fn sync_item_selection(&mut self, i: usize) {
        let it = &mut self.items[i];
        if let Some(tree) = &it.tree {
            it.selected = tree.any_selected();
        }
    }

    fn toggle_all(&mut self) {
        let all_selected = self
            .items
            .iter()
            .filter(|i| i.installed())
            .all(|i| i.is_fully_selected());
        for it in &mut self.items {
            if !it.installed() {
                continue;
            }
            if let Some(tree) = &mut it.tree {
                tree.set_all(!all_selected);
                it.selected = tree.any_selected();
            } else {
                it.selected = !all_selected;
            }
        }
        self.refresh_status();
    }

    fn refresh_status(&mut self) {
        let (n, bytes) = self.selected_summary();
        self.status = (n > 0).then_some(StatusMsg::Selected { n, bytes });
    }

    fn start_clean(&mut self) {
        let queue: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.selected && i.installed())
            .map(|(id, _)| id)
            .collect();
        if queue.is_empty() {
            self.status = Some(StatusMsg::NothingSelected);
            return;
        }
        self.phase = Phase::Cleaning;
        self.status = None;
        self.cleaning = Some(Cleaning {
            queue,
            pos: 0,
            item_started: Instant::now(),
            before: 0,
            item_total_before: 0,
            deleted: 0,
            item_errors: 0,
            item_note: None,
            step: Step::PostScan,
            freed_total: 0,
            cancel_requested: false,
        });
        self.begin_item();
    }

    fn begin_item(&mut self) {
        let id = self.cleaning.as_ref().map(|c| c.queue[c.pos]).unwrap_or(0);
        self.cancel.store(false, Ordering::Relaxed);
        let mut spawn_error = None;
        let step = {
            let it = &self.items[id];
            let Some(c) = self.cleaning.as_mut() else {
                return;
            };
            c.before = it.bytes;
            c.item_total_before = it.bytes;
            c.deleted = 0;
            c.item_errors = 0;
            c.item_note = None;
            c.item_started = Instant::now();
            match it.effective_clean() {
                Clean::Command(args) => {
                    let spawned = match it.exe.as_deref() {
                        Some(exe) => Running::spawn(exe, args),
                        None => Err(io::Error::new(io::ErrorKind::NotFound, "not found on PATH")),
                    };
                    match spawned {
                        Ok(running) => Step::Command { running },
                        Err(e) => {
                            spawn_error = Some((it.tool.exe.to_string(), e));
                            Step::PostScan
                        }
                    }
                }
                Clean::Delete => {
                    // 多版本条目只删所选版本的路径，随后清扫孤儿 blob；进度条分母是所选版本量
                    let (paths, selected_bytes, sweep) = match &it.tree {
                        Some(tree) => (
                            tree.selected_paths(),
                            tree.selected_bytes(),
                            tree.sizing == Sizing::BlobLinks,
                        ),
                        None => (it.dirs.clone(), it.bytes, false),
                    };
                    c.before = selected_bytes;
                    let (tx, cancel, generation, dirs) = (
                        self.tx.clone(),
                        Arc::clone(&self.cancel),
                        self.generation,
                        it.dirs.clone(),
                    );
                    // 多版本条目删除版本路径本身；普通条目只清空缓存目录内容、保留目录（如 %TEMP%）
                    let remove_roots = it.tree.is_some();
                    thread::spawn(move || {
                        let mut total = 0u64;
                        let mut errors = 0u32;
                        for p in &paths {
                            let on_progress = |bytes: u64| {
                                let _ = tx.send(Msg::Delete {
                                    generation,
                                    id,
                                    bytes: total + bytes,
                                    done: false,
                                    errors: 0,
                                });
                            };
                            let (b, e) = if remove_roots {
                                cleaner::remove_path(p, &cancel, on_progress)
                            } else {
                                cleaner::delete_contents(p, &cancel, on_progress)
                            };
                            total += b;
                            errors += e;
                        }
                        if sweep {
                            let (b, e) = versions::sweep_orphan_blobs(&dirs, &cancel);
                            total += b;
                            errors += e;
                        }
                        let _ = tx.send(Msg::Delete {
                            generation,
                            id,
                            bytes: total,
                            done: true,
                            errors,
                        });
                    });
                    Step::Delete
                }
            }
        };
        if let Some(c) = self.cleaning.as_mut() {
            c.step = step;
            if let Some((exe, error)) = spawn_error {
                c.item_note = Some(Note::Spawn {
                    exe,
                    error: error.to_string(),
                });
                let (id, before) = (c.queue[c.pos], c.before);
                self.on_post_scan(id, before, 1);
            }
        }
    }

    fn cancel_clean(&mut self) {
        let Some(c) = self.cleaning.as_mut() else {
            return;
        };
        if c.cancel_requested {
            return;
        }
        c.cancel_requested = true;
        match &mut c.step {
            Step::Command { running } => running.kill(),
            Step::Delete => self.cancel.store(true, Ordering::Relaxed),
            Step::PostScan => {}
        }
        self.status = Some(StatusMsg::Cancelling);
    }

    /// 每个 tick：推进动画、轮询官方命令子进程；退出后记录退出码并重扫
    pub fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        let exited = match self.cleaning.as_mut() {
            Some(Cleaning {
                step: Step::Command { running },
                ..
            }) => running.poll().map(|status| (status, running.take_stderr())),
            _ => None,
        };
        let Some((status, stderr)) = exited else {
            return;
        };
        let Some(c) = self.cleaning.as_mut() else {
            return;
        };
        if !status.success() && !c.cancel_requested {
            let first = stderr.lines().next().unwrap_or("").trim().to_string();
            c.item_note = Some(Note::Exit {
                status: status.to_string(),
                stderr: first,
            });
        }
        let id = c.queue[c.pos];
        self.start_post_scan(id);
    }

    fn on_delete_done(&mut self, id: usize, errors: u32) {
        if let Some(c) = self.cleaning.as_mut() {
            c.item_errors = errors;
        }
        self.start_post_scan(id);
    }

    fn start_post_scan(&mut self, id: usize) {
        self.cancel.store(false, Ordering::Relaxed);
        spawn_scan(
            vec![id],
            Arc::clone(&self.tools),
            self.env.clone(),
            self.tx.clone(),
            self.generation,
            ScanKind::Post,
            Arc::clone(&self.cancel),
        );
        if let Some(c) = self.cleaning.as_mut() {
            c.step = Step::PostScan;
        }
    }

    fn on_post_scan(&mut self, id: usize, after: u64, errors: u32) {
        let Some(c) = self.cleaning.as_mut() else {
            return;
        };
        if c.queue[c.pos] != id {
            return;
        }
        let freed = c.item_total_before.saturating_sub(after);
        let total_errors = c.item_errors + errors;
        let note = c.item_note.take();
        let status = if note.is_some() {
            Status::Failed
        } else if total_errors > 0 {
            Status::Partial
        } else {
            Status::Cleaned
        };
        let outcome = Outcome {
            freed,
            errors: total_errors,
            elapsed: c.item_started.elapsed(),
            note,
            status,
        };
        c.freed_total += freed;
        let it = &mut self.items[id];
        it.outcome = Some(outcome);
        it.selected = false;
        self.finish_item();
    }

    /// 当前项结束：推进到下一项或结束清理
    fn finish_item(&mut self) {
        let Some(c) = self.cleaning.as_mut() else {
            return;
        };
        let cancel = c.cancel_requested;
        let freed = c.freed_total;
        let (pos, n) = (c.pos, c.queue.len());
        let finished = cancel || pos + 1 >= n;
        if finished {
            self.phase = Phase::Idle;
            self.cleaning = None;
            self.status = Some(StatusMsg::Finished {
                cancelled: cancel,
                n: pos + 1,
                freed,
            });
            return;
        }
        c.pos += 1;
        self.begin_item();
    }
}

/// 固定数量 worker 从队列取 Job 并扫描；每个 Job：定位 → 过滤 → 去重 → 遍历
fn spawn_scan(
    jobs: Vec<usize>,
    tools: Arc<Vec<Tool>>,
    env: Env,
    tx: Sender<Msg>,
    generation: u64,
    kind: ScanKind,
    cancel: Arc<AtomicBool>,
) {
    let workers = jobs.len().clamp(1, SCAN_WORKERS);
    let queue = Arc::new(Mutex::new(jobs.into_iter().collect::<VecDeque<_>>()));
    for _ in 0..workers {
        let (queue, tools, env, tx, cancel) = (
            Arc::clone(&queue),
            Arc::clone(&tools),
            env.clone(),
            tx.clone(),
            Arc::clone(&cancel),
        );
        thread::spawn(move || {
            loop {
                let job = queue.lock().unwrap().pop_front();
                let Some(id) = job else { break };
                scan_item(&tools[id], &env, id, generation, kind, &tx, &cancel);
            }
        });
    }
}

/// 盘符根 / 用户目录 / AppData 根永不作为缓存目录
fn is_protected(d: &Path, env: &Env) -> bool {
    d.parent().is_none()
        || d == env.home.as_path()
        || d == env.local.as_path()
        || d == env.roaming.as_path()
}

/// 去重并剔除被其他路径包含的子目录（大小写 / 分隔符差异经 canonicalize 统一）
fn dedupe(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut keyed: Vec<(PathBuf, PathBuf)> = dirs
        .into_iter()
        .map(|d| {
            let key = d.canonicalize().unwrap_or_else(|_| d.clone());
            (key, d)
        })
        .collect();
    keyed.sort_by_key(|(k, _)| k.as_os_str().len());
    let mut keys: Vec<PathBuf> = Vec::with_capacity(keyed.len());
    let mut out: Vec<PathBuf> = Vec::with_capacity(keyed.len());
    for (key, d) in keyed {
        if keys.iter().any(|k| key.starts_with(k)) {
            continue;
        }
        keys.push(key);
        out.push(d);
    }
    out
}

fn scan_item(
    tool: &Tool,
    env: &Env,
    id: usize,
    generation: u64,
    kind: ScanKind,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
) {
    let exe = env.find_exe(tool.exe);
    let mut candidates = (tool.dirs)(env);
    if let (Some(exe), Some(probe)) = (&exe, tool.probe)
        && let Some(out) = cleaner::probe(exe, probe.args, PROBE_TIMEOUT)
    {
        candidates.extend(
            out.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(PathBuf::from),
        );
    }
    // 列不出内容的目录既不能测量也不能清理（如非管理员下的 C:\Windows\Temp），直接跳过
    // a directory that cannot be listed can neither be measured nor cleaned (C:\Windows\Temp without elevation)
    let dirs = dedupe(
        candidates
            .into_iter()
            .filter(|d| {
                d.is_absolute()
                    && d.is_dir()
                    && std::fs::read_dir(d).is_ok()
                    && !is_protected(d, env)
            })
            .collect(),
    );
    let _ = tx.send(Msg::Resolved {
        generation,
        id,
        exe,
        dirs: dirs.clone(),
    });
    let (mut bytes, mut files, mut errors) = (0u64, 0u64, 0u32);
    for d in &dirs {
        let r = scan::walk(d, cancel, |b, f| {
            let _ = tx.send(Msg::Scan {
                generation,
                id,
                kind,
                bytes: bytes + b,
                files: files + f,
                errors,
                done: false,
            });
        });
        bytes += r.bytes;
        files += r.files;
        errors += r.errors;
    }
    // 多版本条目：枚举版本、归因大小并应用默认选择；先于 done 发出，Idle / 重扫处理时树已就绪
    if let Some(mut tree) = tool.versions.and_then(|group| group(&dirs)) {
        tree.measure(cancel);
        tree.select_default(SystemTime::now());
        let _ = tx.send(Msg::Tree {
            generation,
            id,
            tree: Some(tree),
        });
    } else if tool.versions.is_some() {
        let _ = tx.send(Msg::Tree {
            generation,
            id,
            tree: None,
        });
    }
    let _ = tx.send(Msg::Scan {
        generation,
        id,
        kind,
        bytes,
        files,
        errors,
        done: true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Category;
    use std::collections::HashMap;
    use std::fs;

    fn write(path: &Path, len: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, vec![0u8; len]).unwrap();
    }

    fn test_env(root: &Path) -> Env {
        let mut vars = HashMap::new();
        vars.insert("PATH".into(), std::env::var("PATH").unwrap_or_default());
        Env {
            home: root.to_path_buf(),
            local: root.join("local"),
            roaming: root.join("roaming"),
            cache: root.join("cache"),
            temp: root.join("temp"),
            program_files_x86: root.join("pf"),
            vars,
        }
    }

    fn cache_dirs(e: &Env) -> Vec<PathBuf> {
        vec![e.home.join("cache")]
    }

    fn registry_dirs(e: &Env) -> Vec<PathBuf> {
        vec![e.home.join("registry")]
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::from(code)
    }

    /// 循环处理消息直到离开当前阶段（上限 15 s）
    fn settle(app: &mut App, phase: Phase) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.phase == phase {
            app.drain_msgs();
            app.tick();
            assert!(Instant::now() < deadline, "等待离开 {phase:?} 超时");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn scan_then_delete_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("cache/a/f1"), 100);
        write(&tmp.path().join("cache/f2"), 50);
        let tool = Tool {
            name_en: "t-cache",
            name_zh: "t-cache",
            category: Category::Dev,
            exe: "",
            dirs: cache_dirs,
            probe: None,
            versions: None,
            clean: Clean::Delete,
            risk: Risk::Safe,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        assert_eq!(app.phase, Phase::Scanning);
        settle(&mut app, Phase::Scanning);
        assert_eq!(app.phase, Phase::Idle);
        let it = &app.items[0];
        assert_eq!((it.bytes, it.files, it.errors), (150, 2, 0));
        assert_eq!(it.dirs, vec![tmp.path().join("cache")]);
        assert!(it.selected, "Safe 且非空的项默认选中");

        app.start_clean();
        assert_eq!(app.phase, Phase::Cleaning);
        settle(&mut app, Phase::Cleaning);
        assert_eq!(app.phase, Phase::Idle);
        assert_eq!(
            app.status,
            Some(StatusMsg::Finished {
                cancelled: false,
                n: 1,
                freed: 150
            })
        );
        assert_eq!(app.status_text(), "done: 1 item(s) processed, 150 B freed");
        app.lang = Lang::Zh;
        assert_eq!(app.status_text(), "清理完成：处理 1 项，释放 150 B");
        app.lang = Lang::En;
        let it = &app.items[0];
        let o = it.outcome.as_ref().unwrap();
        assert_eq!((o.freed, o.status, o.errors), (150, Status::Cleaned, 0));
        assert!(!it.selected);
        let cache = tmp.path().join("cache");
        assert!(cache.is_dir(), "根目录保留");
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    }

    #[test]
    fn redownload_items_need_explicit_selection() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("cache/f"), 10);
        let tool = Tool {
            name_en: "redl",
            name_zh: "redl",
            category: Category::Dev,
            exe: "",
            dirs: cache_dirs,
            probe: None,
            versions: None,
            clean: Clean::Delete,
            risk: Risk::Redownload,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        settle(&mut app, Phase::Scanning);
        assert!(!app.items[0].selected);
        assert!(!app.handle_key(KeyCode::Char('c').into()), "清理不退出程序");
        assert_eq!(app.phase, Phase::Idle);
        assert_eq!(app.status, Some(StatusMsg::NothingSelected));
        assert_eq!(app.status_text(), "nothing selected to clean");
    }

    #[test]
    fn official_command_runs_and_rescan_reports_zero_freed() {
        let (exe, args): (&str, &[&str]) = if cfg!(windows) {
            ("cmd", &["/C", "echo done"])
        } else {
            ("sh", &["-c", "echo done"])
        };
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("cache/f"), 10);
        let tool = Tool {
            name_en: "cmd-tool",
            name_zh: "cmd-tool",
            category: Category::Dev,
            exe,
            dirs: cache_dirs,
            probe: None,
            versions: None,
            clean: Clean::Command(args),
            risk: Risk::Safe,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        settle(&mut app, Phase::Scanning);
        assert!(app.items[0].exe.is_some(), "PATH 中应能解析 {exe}");
        app.start_clean();
        settle(&mut app, Phase::Cleaning);
        let o = app.items[0].outcome.as_ref().unwrap();
        assert_eq!((o.freed, o.status), (0, Status::Cleaned));
        assert!(o.note.is_none());
        assert!(
            tmp.path().join("cache/f").is_file(),
            "命令未删除文件，重扫后字节不变"
        );
    }

    #[test]
    fn failing_command_is_recorded() {
        let (exe, args): (&str, &[&str]) = if cfg!(windows) {
            ("cmd", &["/C", "echo boom 1>&2 & exit /b 3"])
        } else {
            ("sh", &["-c", "echo boom >&2; exit 3"])
        };
        let tmp = tempfile::tempdir().unwrap();
        let tool = Tool {
            name_en: "bad",
            name_zh: "bad",
            category: Category::Dev,
            exe,
            dirs: cache_dirs,
            probe: None,
            versions: None,
            clean: Clean::Command(args),
            risk: Risk::Safe,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        settle(&mut app, Phase::Scanning);
        app.items[0].selected = true;
        app.start_clean();
        settle(&mut app, Phase::Cleaning);
        let o = app.items[0].outcome.as_ref().unwrap();
        assert_eq!(o.status, Status::Failed);
        let Note::Exit { status, stderr } = o.note.as_ref().unwrap() else {
            panic!("expected exit note, got {:?}", o.note);
        };
        assert!(
            status.contains('3') && stderr.contains("boom"),
            "{status} {stderr}"
        );
        assert!(
            o.note
                .as_ref()
                .unwrap()
                .render(Lang::En)
                .starts_with("command exited with")
        );
    }

    #[test]
    fn esc_cancels_running_command_promptly() {
        let (exe, args): (&str, &[&str]) = if cfg!(windows) {
            ("cmd", &["/C", "ping -n 20 127.0.0.1 >nul"])
        } else {
            ("sh", &["-c", "sleep 20"])
        };
        let tmp = tempfile::tempdir().unwrap();
        let tool = Tool {
            name_en: "slow",
            name_zh: "slow",
            category: Category::Dev,
            exe,
            dirs: cache_dirs,
            probe: None,
            versions: None,
            clean: Clean::Command(args),
            risk: Risk::Safe,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        settle(&mut app, Phase::Scanning);
        app.items[0].selected = true;
        app.start_clean();
        thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        assert!(!app.handle_key(KeyEvent::from(KeyCode::Esc)));
        assert_eq!(app.status, Some(StatusMsg::Cancelling));
        settle(&mut app, Phase::Cleaning);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "kill 后应很快结束"
        );
        assert_eq!(
            app.status,
            Some(StatusMsg::Finished {
                cancelled: true,
                n: 1,
                freed: 0
            })
        );
        assert_eq!(
            app.items[0].outcome.as_ref().unwrap().status,
            Status::Cleaned
        );
    }

    #[test]
    fn l_key_toggles_language_without_disturbing_state() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("cache/f"), 10);
        let tool = Tool {
            name_en: "t",
            name_zh: "t",
            category: Category::Dev,
            exe: "",
            dirs: cache_dirs,
            probe: None,
            versions: None,
            clean: Clean::Delete,
            risk: Risk::Safe,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        settle(&mut app, Phase::Scanning);
        assert_eq!(app.items[0].tool.name(app.lang), "t");
        assert!(!app.handle_key(KeyCode::Char('l').into()));
        assert_eq!(app.lang, Lang::Zh);
        assert_eq!(app.status_text(), "已选 1 项 · 可释放 10 B");
        assert!(!app.handle_key(KeyCode::Char('l').into()));
        assert_eq!(app.lang, Lang::En);
        assert_eq!(app.phase, Phase::Idle);
    }

    #[test]
    fn version_tree_expands_toggles_and_cleans_selected_versions_only() {
        let tmp = tempfile::tempdir().unwrap();
        let index = tmp.path().join("registry").join("src").join("index");
        write(&index.join("serde-1.0.0/src/lib.rs"), 100);
        write(&index.join("serde-1.0.2/src/lib.rs"), 200);
        write(&index.join("once-1.0.0/src/lib.rs"), 50);
        let old = SystemTime::now() - 90 * crate::versions::OLD_VERSION_AGE;
        fs::set_times(
            index.join("serde-1.0.0"),
            fs::FileTimes::new().set_modified(old),
        )
        .unwrap();
        fs::set_times(
            index.join("once-1.0.0"),
            fs::FileTimes::new().set_modified(old),
        )
        .unwrap();
        let tool = Tool {
            name_en: "cargo",
            name_zh: "cargo",
            category: Category::Dev,
            exe: "",
            dirs: registry_dirs,
            probe: None,
            versions: Some(crate::versions::cargo_versions),
            clean: Clean::Delete,
            risk: Risk::Redownload,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        settle(&mut app, Phase::Scanning);
        let it = &app.items[0];
        assert_eq!(it.bytes, 350);
        let tree = it.tree.as_ref().unwrap();
        assert_eq!(
            (tree.total_count(), tree.selected_count()),
            (3, 1),
            "只选中很久未修改的非最新版本"
        );
        assert!(it.selected, "Redownload 条目里有默认选中的旧版本");
        assert_eq!(app.selected_summary(), (1, 100));
        assert_eq!(app.rows(), vec![RowRef::Item(0)]);

        // → 展开条目与组，↓ ↓ space 选中最新版本，← 折叠组
        assert!(!app.handle_key(key(KeyCode::Right)));
        assert_eq!(
            app.rows(),
            vec![RowRef::Item(0), RowRef::Group(0, 0), RowRef::Group(0, 1)]
        );
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.cursor, 1, "光标在第一个组上");
        assert!(!app.handle_key(key(KeyCode::Right)));
        assert_eq!(
            app.rows(),
            vec![
                RowRef::Item(0),
                RowRef::Group(0, 0),
                RowRef::Version(0, 0, 0),
                RowRef::Version(0, 0, 1),
                RowRef::Group(0, 1)
            ]
        );
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.cursor, 2, "最新版本行");
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.selected_summary(), (1, 300));
        app.handle_key(key(KeyCode::Up));
        assert_eq!(app.cursor, 1);
        app.handle_key(key(KeyCode::Left));
        assert_eq!(
            app.rows(),
            vec![RowRef::Item(0), RowRef::Group(0, 0), RowRef::Group(0, 1)]
        );
        assert_eq!(app.cursor, 1, "折叠后光标仍停在组行");

        // a：单版本组尚未选中 → a 全部选中 → 再 a 全部取消 → 再 a 全部选中
        assert!(!app.items[0].tree.as_ref().unwrap().all_selected());
        app.handle_key(key(KeyCode::Char('a')));
        assert_eq!(app.selected_summary(), (1, 350));
        app.handle_key(key(KeyCode::Char('a')));
        assert_eq!(app.selected_summary(), (0, 0));
        assert!(!app.items[0].tree.as_ref().unwrap().all_selected());
        app.handle_key(key(KeyCode::Char('a')));
        assert_eq!(app.selected_summary(), (1, 350));

        app.start_clean();
        assert_eq!(app.phase, Phase::Cleaning);
        settle(&mut app, Phase::Cleaning);
        assert_eq!(
            app.status,
            Some(StatusMsg::Finished {
                cancelled: false,
                n: 1,
                freed: 350
            })
        );
        assert_eq!(
            fs::read_dir(&index).unwrap().count(),
            0,
            "版本目录本身被删除，索引目录保留"
        );
        assert!(app.items[0].tree.is_none(), "没有版本后树消失");
        assert!(!app.items[0].selected);
    }

    #[test]
    fn single_group_tree_lists_versions_under_the_item_and_keeps_the_one_in_use() {
        let tmp = tempfile::tempdir().unwrap();
        let apps = tmp.path().join("JianyingPro").join("Apps");
        write(&apps.join("11.5.0.14471/JianyingPro.exe"), 300);
        write(&apps.join("11.1.0.14287/JianyingPro.exe"), 200);
        fs::write(
            apps.join("JianyingProPacket.xml"),
            "<packet><full_appver value=\"11.5.0.14471\" /></packet>",
        )
        .unwrap();
        let old = SystemTime::now() - 90 * crate::versions::OLD_VERSION_AGE;
        fs::set_times(
            apps.join("11.1.0.14287"),
            fs::FileTimes::new().set_modified(old),
        )
        .unwrap();
        let tool = Tool {
            name_en: "JianyingPro",
            name_zh: "剪映专业版",
            category: Category::Apps,
            exe: "",
            dirs: |e: &Env| vec![e.home.join("JianyingPro").join("Apps")],
            probe: None,
            versions: Some(crate::versions::app_versions),
            clean: Clean::Delete,
            risk: Risk::Safe,
        };
        let mut app = App::new(vec![tool], test_env(tmp.path()), Lang::En);
        settle(&mut app, Phase::Scanning);
        // → 直接展开到版本行：单组树不显示组行
        app.handle_key(key(KeyCode::Right));
        assert_eq!(
            app.rows(),
            vec![
                RowRef::Item(0),
                RowRef::Version(0, 0, 0),
                RowRef::Version(0, 0, 1)
            ]
        );
        assert_eq!(
            app.selected_summary(),
            (1, 200),
            "只有很久未修改的旧版本默认选中"
        );

        // ↓ space 停在使用中的版本上：无效
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.selected_summary(), (1, 200), "使用中的版本不可选");

        // a：该条目已「全部选中」（使用中的版本不计）→ 全部取消 → 再全部选中
        app.handle_key(key(KeyCode::Char('a')));
        assert_eq!(app.selected_summary(), (0, 0));
        app.handle_key(key(KeyCode::Char('a')));
        assert_eq!(app.selected_summary(), (1, 200));

        app.start_clean();
        assert_eq!(app.phase, Phase::Cleaning);
        settle(&mut app, Phase::Cleaning);
        assert_eq!(
            app.status,
            Some(StatusMsg::Finished {
                cancelled: false,
                n: 1,
                freed: 200
            })
        );
        assert!(apps.join("11.5.0.14471").is_dir(), "使用中的版本保留");
        assert!(!apps.join("11.1.0.14287").exists(), "旧版本连目录删除");
        assert!(
            apps.join("JianyingProPacket.xml").is_file(),
            "启动器文件不动"
        );
        assert!(!app.items[0].selected, "只剩使用中的版本，没有可清理项");
    }

    #[test]
    fn dedupe_removes_duplicates_and_nested_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("a/b")).unwrap();
        let same = tmp.path().join("a");
        let nested = tmp.path().join("a/b");
        let other = tmp.path().join("c");
        fs::create_dir_all(&other).unwrap();
        let out = dedupe(vec![
            nested.clone(),
            same.clone(),
            other.clone(),
            same.clone(),
        ]);
        assert_eq!(out.len(), 2);
        assert!(out.contains(&same) || out.iter().any(|d| *d == tmp.path().join("a")));
        assert!(out.iter().any(|d| d == &other));
    }

    #[test]
    fn protected_dirs_are_never_scanned() {
        let tmp = tempfile::tempdir().unwrap();
        let env = test_env(tmp.path());
        assert!(is_protected(&env.home, &env));
        assert!(is_protected(&env.local, &env));
        assert!(is_protected(
            Path::new(if cfg!(windows) { "C:\\" } else { "/" }),
            &env
        ));
        assert!(!is_protected(&env.home.join("cache"), &env));
    }
}
