// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Gauge, Paragraph, Row, Table, TableState, Wrap};

use crate::app::{App, Cleaning, Item, Phase, Status, Step};
use crate::registry::{Clean, Risk};
use crate::util::{fmt_bytes, fmt_count, fmt_duration};

const HELP: &str =
    "↑/↓ 移动 · space 选择 · a 全选/全不选 · c 清理所选 · r 重新扫描 · Esc 取消清理 · q 退出";

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

fn accent() -> Style {
    Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD)
}

/// 左右两端对齐的一行：`left` + 空白填充 + `right`
fn padded<'a>(left: Vec<Span<'a>>, right: Vec<Span<'a>>, width: u16) -> Line<'a> {
    let lw: usize = left.iter().map(Span::width).sum();
    let rw: usize = right.iter().map(Span::width).sum();
    let pad = (width as usize).saturating_sub(lw + rw).max(1);
    let mut spans = left;
    spans.push(Span::raw(" ".repeat(pad)));
    spans.extend(right);
    Line::from(spans)
}

pub fn draw(f: &mut Frame, app: &App) {
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .split(f.area());
    draw_header(f, rows[0], app);
    let cols =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).split(rows[1]);
    draw_table(f, cols[0], app);
    draw_detail(f, cols[1], app);
    draw_progress(f, rows[2], app);
    draw_footer(f, rows[3], app);
}

fn summary(app: &App) -> String {
    match app.phase {
        Phase::Scanning => {
            let n = app.items.len();
            format!(
                "扫描中 {}/{} · 已发现 {}",
                n - app.pending,
                n,
                fmt_bytes(app.total_bytes())
            )
        }
        Phase::Idle => {
            let (sel_n, sel_b) = app.selected_summary();
            let installed = app.items.iter().filter(|i| i.installed()).count();
            format!(
                "{installed} 项 · 共 {} · 已选 {sel_n} 项 {}",
                fmt_bytes(app.total_bytes()),
                fmt_bytes(sel_b)
            )
        }
        Phase::Cleaning => {
            let Some(c) = &app.cleaning else {
                return String::new();
            };
            format!(
                "清理中 {}/{} · 已释放 {}",
                c.pos + 1,
                c.queue.len(),
                fmt_bytes(c.freed_total)
            )
        }
    }
}

fn draw_header(f: &mut Frame, area: Rect, app: &App) {
    let inner = area.width.saturating_sub(2);
    let title = padded(
        vec![
            Span::styled(
                " spotless ",
                Style::new()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" 开发 / AI / 游戏 缓存清理"),
        ],
        vec![Span::styled(summary(app), accent())],
        inner,
    );
    let hint = match app.phase {
        Phase::Scanning => "正在探测已安装工具并统计缓存大小…",
        Phase::Idle => "按 c 清理所选；标「需重新下载」的项默认不选中",
        Phase::Cleaning => "按 Esc 取消：当前项结束后停止",
    };
    let block = Block::bordered().title(title);
    f.render_widget(Paragraph::new(Span::styled(hint, dim())).block(block), area);
}

fn result_cell(it: &Item) -> (String, Style) {
    let Some(o) = &it.outcome else {
        return (String::new(), Style::new());
    };
    match o.status {
        Status::Cleaned => (
            format!("-{}", fmt_bytes(o.freed)),
            Style::new().fg(Color::Green),
        ),
        Status::Partial => (
            format!("-{} ⚠{}", fmt_bytes(o.freed), o.errors),
            Style::new().fg(Color::Yellow),
        ),
        Status::Failed => ("✗ 失败".into(), Style::new().fg(Color::Red)),
    }
}

fn row(it: &Item) -> Row<'static> {
    let installed = it.installed();
    let base = if installed { Style::new() } else { dim() };
    let size = if !installed {
        "—".to_string()
    } else if !it.scanned {
        "…".to_string()
    } else {
        fmt_bytes(it.bytes)
    };
    let files = if installed && it.scanned {
        fmt_count(it.files)
    } else {
        String::new()
    };
    let method = Line::from(vec![
        Span::styled(it.effective_clean().label(it.tool.exe), base),
        if it.tool.risk == Risk::Redownload {
            Span::styled(" ↓重新下载", Style::new().fg(Color::Yellow))
        } else {
            Span::raw("")
        },
    ]);
    let (result, result_style) = result_cell(it);
    Row::new([
        Cell::from(Span::styled(if it.selected { "✓" } else { " " }, accent())),
        Cell::from(Span::styled(it.tool.name, base)),
        Cell::from(Span::styled(it.tool.category.label(), dim())),
        Cell::from(Span::styled(size, base)),
        Cell::from(Span::styled(files, dim())),
        Cell::from(method),
        Cell::from(Span::styled(result, result_style)),
    ])
}

fn draw_table(f: &mut Frame, area: Rect, app: &App) {
    let header = Row::new(["", "工具", "分类", "大小", "文件", "清理方式", "结果"])
        .style(Style::new().add_modifier(Modifier::BOLD));
    let rows: Vec<Row> = app.items.iter().map(row).collect();
    let widths = [
        Constraint::Length(2),
        Constraint::Min(18),
        Constraint::Length(6),
        Constraint::Length(10),
        Constraint::Length(7),
        Constraint::Min(22),
        Constraint::Length(12),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::bordered().title(" 清单 "))
        .row_highlight_style(Style::new().bg(Color::DarkGray))
        .highlight_symbol("▶ ");
    let mut state = TableState::default().with_selected(app.items.first().map(|_| app.cursor));
    f.render_stateful_widget(table, area, &mut state);
}

fn status_label(s: Status) -> &'static str {
    match s {
        Status::Cleaned => "完成",
        Status::Partial => "部分完成",
        Status::Failed => "失败",
    }
}

fn draw_detail(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::bordered().title(" 详情 ");
    let Some(it) = app.items.get(app.cursor) else {
        f.render_widget(Paragraph::new("（无条目）").block(block), area);
        return;
    };
    let method = match it.effective_clean() {
        Clean::Command(args) => format!("{} {}", it.tool.exe, args.join(" ")),
        Clean::Delete => {
            if matches!(it.tool.clean, Clean::Command(_)) {
                format!("删除目录内容（未找到 {}，退化）", it.tool.exe)
            } else {
                "删除目录内容（官方无 CLI）".to_string()
            }
        }
    };
    let installed = it.installed();
    let mut lines = vec![
        Line::from(Span::styled(it.tool.name, accent())),
        Line::from(format!(
            "分类 {} · 风险 {}",
            it.tool.category.label(),
            it.tool.risk.label()
        )),
        Line::from(format!(
            "大小 {} · 文件 {}{}",
            if installed && it.scanned {
                fmt_bytes(it.bytes)
            } else if !installed {
                "—".into()
            } else {
                "…".into()
            },
            fmt_count(it.files),
            if it.errors > 0 {
                format!(" · {} 项无法读取", it.errors)
            } else {
                String::new()
            }
        )),
        Line::from(format!("方式 {method}")),
        Line::from(format!(
            "可执行 {}",
            it.exe
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "—".into())
        )),
    ];
    if !it.dirs.is_empty() {
        lines.push(Line::from(Span::styled("路径", dim())));
        lines.extend(
            it.dirs
                .iter()
                .map(|d| Line::from(format!("  {}", d.display()))),
        );
    }
    if let Some(o) = &it.outcome {
        lines.push(Line::from(Span::styled("上次结果", dim())));
        lines.push(Line::from(format!(
            "  {} · 释放 {} · {}",
            status_label(o.status),
            fmt_bytes(o.freed),
            fmt_duration(o.elapsed)
        )));
        if let Some(note) = &o.note {
            lines.push(Line::from(Span::styled(
                format!("  {note}"),
                Style::new().fg(Color::Red),
            )));
        }
    }
    f.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

/// 当前项进度：命令无进度 → 脉冲；删除 → 已删 / 总量；重扫 → 完成
fn current_fraction(c: &Cleaning, ticks: u64) -> f64 {
    match &c.step {
        Step::Command { .. } => 0.5 + 0.5 * (ticks as f64 / 3.0).sin(),
        Step::Delete => {
            if c.before > 0 {
                (c.deleted as f64 / c.before as f64).min(1.0)
            } else {
                1.0
            }
        }
        Step::PostScan => 1.0,
    }
}

fn progress_info(app: &App) -> (f64, String, String) {
    match app.phase {
        Phase::Scanning => {
            let n = app.items.len();
            let done = n - app.pending;
            let ratio = if n == 0 { 1.0 } else { done as f64 / n as f64 };
            (
                ratio,
                format!(
                    "扫描中 {done}/{n} · 已发现 {}",
                    fmt_bytes(app.total_bytes())
                ),
                format!("{:.0}%", ratio * 100.0),
            )
        }
        Phase::Idle => {
            let total = app.total_bytes();
            let (n, b) = app.selected_summary();
            let ratio = if total == 0 {
                0.0
            } else {
                b as f64 / total as f64
            };
            (
                ratio,
                format!(
                    "已选 {n} 项 · 可释放 {} / 共 {}",
                    fmt_bytes(b),
                    fmt_bytes(total)
                ),
                if n > 0 {
                    "按 c 开始清理".into()
                } else {
                    "space 选择要清理的项".into()
                },
            )
        }
        Phase::Cleaning => {
            let Some(c) = &app.cleaning else {
                return (0.0, String::new(), String::new());
            };
            let n = c.queue.len();
            let overall = (c.pos as f64 + current_fraction(c, app.ticks)) / n as f64;
            let it = &app.items[c.queue[c.pos]];
            (
                overall,
                format!(
                    "清理中 {}/{} · {} · {} · {}",
                    c.pos + 1,
                    n,
                    it.tool.name,
                    it.effective_clean().label(it.tool.exe),
                    fmt_duration(c.item_started.elapsed())
                ),
                format!("{:.0}%", overall * 100.0),
            )
        }
    }
}

fn draw_progress(f: &mut Frame, area: Rect, app: &App) {
    let (ratio, title, label) = progress_info(app);
    let gauge = Gauge::default()
        .block(Block::bordered().title(format!(" {title} ")))
        .ratio(ratio.clamp(0.0, 1.0))
        .label(label)
        .gauge_style(Style::new().fg(Color::Cyan).bg(Color::DarkGray));
    f.render_widget(gauge, area);
}

fn draw_footer(f: &mut Frame, area: Rect, app: &App) {
    let line = padded(
        vec![Span::styled(HELP, dim())],
        vec![Span::styled(
            app.status.clone(),
            Style::new().fg(Color::Yellow),
        )],
        area.width,
    );
    f.render_widget(Paragraph::new(line), area);
}
