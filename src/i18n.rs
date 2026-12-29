// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

//! 界面文本：英文（默认）与简体中文。所有用户可见字符串按 `Lang` 取值，运行时可用 `L` 切换。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
}

/// 不含参数的界面文本
pub struct Strings {
    pub title: &'static str,
    pub hint_scanning: &'static str,
    pub hint_idle: &'static str,
    pub hint_cleaning: &'static str,
    pub list_title: &'static str,
    pub detail_title: &'static str,
    pub col_tool: &'static str,
    pub col_category: &'static str,
    pub col_size: &'static str,
    pub col_files: &'static str,
    pub col_method: &'static str,
    pub col_result: &'static str,
    pub outcome_cleaned: &'static str,
    pub outcome_partial: &'static str,
    pub outcome_failed: &'static str,
    pub result_failed: &'static str,
    pub redownload_marker: &'static str,
    pub clean_delete: &'static str,
    pub clean_delete_no_cli: &'static str,
    pub detail_paths: &'static str,
    pub detail_last: &'static str,
    pub v_current: &'static str,
    pub v_referenced: &'static str,
    pub v_newest: &'static str,
    pub v_stale: &'static str,
    pub v_recent: &'static str,
    pub help: &'static str,
    pub idle_hint_selected: &'static str,
    pub idle_hint_none: &'static str,
    pub status_nothing_selected: &'static str,
    pub status_cancelling: &'static str,
}

static EN: Strings = Strings {
    title: " developer · AI · gaming · apps cache cleaner",
    hint_scanning: "Detecting installed tools and measuring caches…",
    hint_idle: "c cleans the selected items; items marked re-download are off by default",
    hint_cleaning: "Esc cancels: stops after the current item",
    list_title: " list ",
    detail_title: " details ",
    col_tool: "tool",
    col_category: "category",
    col_size: "size",
    col_files: "files",
    col_method: "clean method",
    col_result: "result",
    outcome_cleaned: "done",
    outcome_partial: "partial",
    outcome_failed: "failed",
    result_failed: "✗ failed",
    redownload_marker: " ↓re-download",
    clean_delete: "delete directory contents",
    clean_delete_no_cli: "delete directory contents (no official CLI)",
    detail_paths: "paths",
    detail_last: "last result",
    v_current: "current",
    v_referenced: "referenced",
    v_newest: "newest",
    v_stale: "stale",
    v_recent: "recent",
    help: "↑/↓ move · →/← expand · space select · a all/none · c clean · r rescan · Esc cancel · L language · q quit",
    idle_hint_selected: "c starts cleaning",
    idle_hint_none: "space selects items to clean",
    status_nothing_selected: "nothing selected to clean",
    status_cancelling: "cancelling: finishing the current item…",
};

static ZH: Strings = Strings {
    title: " 开发 / AI / 游戏 / 应用 缓存清理",
    hint_scanning: "正在探测已安装工具并统计缓存大小…",
    hint_idle: "按 c 清理所选；标「需重新下载」的项默认不选中",
    hint_cleaning: "按 Esc 取消：当前项结束后停止",
    list_title: " 清单 ",
    detail_title: " 详情 ",
    col_tool: "工具",
    col_category: "分类",
    col_size: "大小",
    col_files: "文件",
    col_method: "清理方式",
    col_result: "结果",
    outcome_cleaned: "完成",
    outcome_partial: "部分完成",
    outcome_failed: "失败",
    result_failed: "✗ 失败",
    redownload_marker: " ↓重新下载",
    clean_delete: "删除目录内容",
    clean_delete_no_cli: "删除目录内容（官方无 CLI）",
    detail_paths: "路径",
    detail_last: "上次结果",
    v_current: "使用中",
    v_referenced: "被引用",
    v_newest: "最新",
    v_stale: "很久未修改",
    v_recent: "近期",
    help: "↑/↓ 移动 · →/← 展开 · space 选择 · a 全选/全不选 · c 清理 · r 重扫 · Esc 取消 · L 语言 · q 退出",
    idle_hint_selected: "按 c 开始清理",
    idle_hint_none: "space 选择要清理的项",
    status_nothing_selected: "没有选中可清理的项",
    status_cancelling: "正在取消：等待当前项结束…",
};

impl Lang {
    pub fn parse(s: &str) -> Option<Lang> {
        match s.to_ascii_lowercase().replace('-', "_").as_str() {
            "en" => Some(Lang::En),
            "zh" | "zh_cn" | "zh_hans" => Some(Lang::Zh),
            _ => None,
        }
    }

    pub fn toggle(self) -> Lang {
        match self {
            Lang::En => Lang::Zh,
            Lang::Zh => Lang::En,
        }
    }

    pub fn text(self) -> &'static Strings {
        match self {
            Lang::En => &EN,
            Lang::Zh => &ZH,
        }
    }

    pub fn category(self, category: crate::registry::Category) -> &'static str {
        use crate::registry::Category;
        match (self, category) {
            (Lang::En, Category::Dev) => "dev",
            (Lang::En, Category::Ai) => "AI",
            (Lang::En, Category::Game) => "game",
            (Lang::En, Category::System) => "system",
            (Lang::En, Category::Apps) => "app",
            (Lang::Zh, Category::Dev) => "开发",
            (Lang::Zh, Category::Ai) => "AI",
            (Lang::Zh, Category::Game) => "游戏",
            (Lang::Zh, Category::System) => "系统",
            (Lang::Zh, Category::Apps) => "应用",
        }
    }

    pub fn risk(self, risk: crate::registry::Risk) -> &'static str {
        match (self, risk) {
            (Lang::En, crate::registry::Risk::Safe) => "safe · rebuilt automatically",
            (Lang::En, crate::registry::Risk::Redownload) => "re-download needed",
            (Lang::Zh, crate::registry::Risk::Safe) => "安全 · 可自动重建",
            (Lang::Zh, crate::registry::Risk::Redownload) => "需重新下载",
        }
    }

    /// `Clean::Delete` 且工具本应有官方命令（可执行文件不在 PATH）
    pub fn clean_delete_fallback(self, exe: &str) -> String {
        match self {
            Lang::En => format!("delete directory contents ({exe} not on PATH)"),
            Lang::Zh => format!("删除目录内容（未找到 {exe}，退化）"),
        }
    }

    pub fn summary_scanning(self, done: usize, n: usize, bytes: &str) -> String {
        match self {
            Lang::En => format!("scanning {done}/{n} · {bytes} found"),
            Lang::Zh => format!("扫描中 {done}/{n} · 已发现 {bytes}"),
        }
    }

    pub fn summary_idle(
        self,
        installed: usize,
        total: &str,
        sel_n: usize,
        sel_bytes: &str,
    ) -> String {
        match self {
            Lang::En => {
                format!("{installed} installed · {total} total · {sel_n} selected {sel_bytes}")
            }
            Lang::Zh => format!("{installed} 项 · 共 {total} · 已选 {sel_n} 项 {sel_bytes}"),
        }
    }

    pub fn summary_cleaning(self, pos: usize, n: usize, freed: &str) -> String {
        match self {
            Lang::En => format!("cleaning {pos}/{n} · {freed} freed"),
            Lang::Zh => format!("清理中 {pos}/{n} · 已释放 {freed}"),
        }
    }

    pub fn progress_idle(self, n: usize, sel: &str, total: &str) -> String {
        match self {
            Lang::En => format!("{n} selected · {sel} reclaimable / {total} total"),
            Lang::Zh => format!("已选 {n} 项 · 可释放 {sel} / 共 {total}"),
        }
    }

    pub fn progress_cleaning(
        self,
        pos: usize,
        n: usize,
        name: &str,
        method: &str,
        elapsed: &str,
    ) -> String {
        match self {
            Lang::En => format!("cleaning {pos}/{n} · {name} · {method} · {elapsed}"),
            Lang::Zh => format!("清理中 {pos}/{n} · {name} · {method} · {elapsed}"),
        }
    }

    pub fn status_selected(self, n: usize, bytes: &str) -> String {
        match self {
            Lang::En => format!("{n} selected · {bytes} reclaimable"),
            Lang::Zh => format!("已选 {n} 项 · 可释放 {bytes}"),
        }
    }

    pub fn status_finished(self, cancelled: bool, n: usize, freed: &str) -> String {
        match (self, cancelled) {
            (Lang::En, false) => format!("done: {n} item(s) processed, {freed} freed"),
            (Lang::En, true) => format!("cancelled: {n} item(s) processed, {freed} freed"),
            (Lang::Zh, false) => format!("清理完成：处理 {n} 项，释放 {freed}"),
            (Lang::Zh, true) => format!("已取消：处理 {n} 项，释放 {freed}"),
        }
    }

    pub fn detail_category_risk(self, category: &str, risk: &str) -> String {
        match self {
            Lang::En => format!("category {category} · risk {risk}"),
            Lang::Zh => format!("分类 {category} · 风险 {risk}"),
        }
    }

    pub fn detail_size_files(self, size: &str, files: &str, unreadable: u32) -> String {
        let unreadable = if unreadable > 0 {
            match self {
                Lang::En => format!(" · {unreadable} unreadable"),
                Lang::Zh => format!(" · {unreadable} 项无法读取"),
            }
        } else {
            String::new()
        };
        match self {
            Lang::En => format!("size {size} · files {files}{unreadable}"),
            Lang::Zh => format!("大小 {size} · 文件 {files}{unreadable}"),
        }
    }

    pub fn detail_method(self, method: &str) -> String {
        match self {
            Lang::En => format!("method {method}"),
            Lang::Zh => format!("方式 {method}"),
        }
    }

    pub fn detail_exe(self, exe: &str) -> String {
        match self {
            Lang::En => format!("executable {exe}"),
            Lang::Zh => format!("可执行 {exe}"),
        }
    }

    pub fn outcome_line(self, status: &str, freed: &str, elapsed: &str) -> String {
        match self {
            Lang::En => format!("{status} · {freed} freed · {elapsed}"),
            Lang::Zh => format!("{status} · 释放 {freed} · {elapsed}"),
        }
    }

    pub fn result_partial(self, freed: &str, errors: u32) -> String {
        format!("-{freed} ⚠{errors}")
    }

    pub fn delete_versions(self, selected: usize, total: usize) -> String {
        match self {
            Lang::En => format!("delete {selected}/{total} versions"),
            Lang::Zh => format!("删除 {selected}/{total} 个版本"),
        }
    }

    /// 多版本条目的方式：按版本删除；`official` 非空时提示官方命令会清空全部 / tree items delete per version
    pub fn detail_tree_method(self, selected: usize, total: usize, official: &str) -> String {
        let head = self.delete_versions(selected, total);
        match (self, official.is_empty()) {
            (_, true) => head,
            (Lang::En, false) => {
                format!("{head} · official command removes everything: {official}")
            }
            (Lang::Zh, false) => format!("{head} · 官方命令会清空全部：{official}"),
        }
    }

    pub fn detail_group(self, selected: usize, total: usize, bytes: &str) -> String {
        match self {
            Lang::En => format!("versions {selected}/{total} selected · {bytes}"),
            Lang::Zh => format!("版本 {selected}/{total} 已选 · {bytes}"),
        }
    }

    pub fn detail_version(self, bytes: &str, date: &str, flag: &str) -> String {
        match self {
            Lang::En => format!("size {bytes} · modified {date} · {flag}"),
            Lang::Zh => format!("大小 {bytes} · 修改于 {date} · {flag}"),
        }
    }

    pub fn note_spawn(self, exe: &str, error: &str) -> String {
        match self {
            Lang::En => format!("cannot start {exe}: {error}"),
            Lang::Zh => format!("无法启动 {exe}：{error}"),
        }
    }

    /// `status` 为 `ExitStatus` 的 Display 输出
    pub fn note_exit(self, status: &str, stderr: &str) -> String {
        match self {
            Lang::En if stderr.is_empty() => format!("command exited with {status}"),
            Lang::En => format!("command exited with {status}: {stderr}"),
            Lang::Zh if stderr.is_empty() => format!("命令退出码 {status}"),
            Lang::Zh => format!("命令退出码 {status}：{stderr}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_common_spellings() {
        assert_eq!(Lang::parse("en"), Some(Lang::En));
        assert_eq!(Lang::parse("zh"), Some(Lang::Zh));
        assert_eq!(Lang::parse("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::parse("ZH_hans"), Some(Lang::Zh));
        assert_eq!(Lang::parse("fr"), None);
        assert_eq!(Lang::parse(""), None);
    }

    #[test]
    fn toggle_round_trips() {
        assert_eq!(Lang::En.toggle(), Lang::Zh);
        assert_eq!(Lang::Zh.toggle(), Lang::En);
    }

    #[test]
    fn dynamic_strings_differ_per_language() {
        assert_eq!(
            Lang::En.status_finished(false, 2, "1 B"),
            "done: 2 item(s) processed, 1 B freed"
        );
        assert_eq!(
            Lang::Zh.status_finished(true, 1, "1 B"),
            "已取消：处理 1 项，释放 1 B"
        );
        assert_eq!(
            Lang::En.note_exit("exit code: 1", ""),
            "command exited with exit code: 1"
        );
        assert_eq!(
            Lang::Zh.note_exit("exit code: 1", "boom"),
            "命令退出码 exit code: 1：boom"
        );
        assert_eq!(
            Lang::En.risk(crate::registry::Risk::Redownload),
            "re-download needed"
        );
        assert_eq!(Lang::Zh.category(crate::registry::Category::Game), "游戏");
    }
}
