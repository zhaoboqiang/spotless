// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Gauge, Paragraph, Row, Table, TableState, Wrap};

use crate::app::{App, Cleaning, Item, Phase, Status, Step};
use crate::i18n::Lang;
use crate::registry::{Clean, Risk};
use crate::util::{fmt_bytes, fmt_count, fmt_duration};

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

fn accent() -> Style {
    Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD)
}

/// 左右两端对齐的一行：`left` + 空白填充 + `right` / one line with `left` and `right` pinned to the edges
fn padded<'a>(left: Vec<Span<'a>>, right: Vec<Span<'a>>, width: u16) -> Line<'a> {
    let lw: usize = left.iter().map(Span::width).sum();
    let rw: usize = right.iter().map(Span::width).sum();
    // 放不下时只保留右侧（状态比帮助重要）/ keep the right side only when both do not fit
    let left = if lw + rw + 1 > width as usize {
        Vec::new()
    } else {
        left
    };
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
        Layout::horizontal([Constraint::Percentage(70), Constraint::Percentage(30)]).split(rows[1]);
    draw_table(f, cols[0], app);
    draw_detail(f, cols[1], app);
    draw_progress(f, rows[2], app);
    draw_footer(f, rows[3], app);
}

fn summary(app: &App) -> String {
    let lang = app.lang;
    match app.phase {
        Phase::Scanning => {
            let n = app.items.len();
            lang.summary_scanning(n - app.pending, n, &fmt_bytes(app.total_bytes()))
        }
        Phase::Idle => {
            let (sel_n, sel_b) = app.selected_summary();
            let installed = app.items.iter().filter(|i| i.installed()).count();
            lang.summary_idle(
                installed,
                &fmt_bytes(app.total_bytes()),
                sel_n,
                &fmt_bytes(sel_b),
            )
        }
        Phase::Cleaning => {
            let Some(c) = &app.cleaning else {
                return String::new();
            };
            lang.summary_cleaning(c.pos + 1, c.queue.len(), &fmt_bytes(c.freed_total))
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
            Span::raw(app.lang.text().title),
        ],
        vec![Span::styled(summary(app), accent())],
        inner,
    );
    let hint = match app.phase {
        Phase::Scanning => app.lang.text().hint_scanning,
        Phase::Idle => app.lang.text().hint_idle,
        Phase::Cleaning => app.lang.text().hint_cleaning,
    };
    f.render_widget(
        Paragraph::new(Span::styled(hint, dim())).block(Block::bordered().title(title)),
        area,
    );
}

/// 清单列里的简短方式文本 / short method text for the list column
fn method_short(it: &Item, lang: Lang) -> String {
    match it.effective_clean() {
        Clean::Command(args) => format!("{} {}", it.tool.exe, args.join(" ")),
        Clean::Delete => lang.text().clean_delete.to_string(),
    }
}

/// 详情面板里的完整方式文本 / full method text for the details panel
fn method_long(it: &Item, lang: Lang) -> String {
    match it.effective_clean() {
        Clean::Command(args) => format!("{} {}", it.tool.exe, args.join(" ")),
        Clean::Delete => {
            if matches!(it.tool.clean, Clean::Command(_)) {
                lang.clean_delete_fallback(it.tool.exe)
            } else {
                lang.text().clean_delete_no_cli.to_string()
            }
        }
    }
}

fn result_cell(it: &Item, lang: Lang) -> (String, Style) {
    let Some(o) = &it.outcome else {
        return (String::new(), Style::new());
    };
    match o.status {
        Status::Cleaned => (
            format!("-{}", fmt_bytes(o.freed)),
            Style::new().fg(Color::Green),
        ),
        Status::Partial => (
            lang.result_partial(&fmt_bytes(o.freed), o.errors),
            Style::new().fg(Color::Yellow),
        ),
        Status::Failed => (
            lang.text().result_failed.to_string(),
            Style::new().fg(Color::Red),
        ),
    }
}

fn row(it: &Item, lang: Lang) -> Row<'static> {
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
        Span::styled(method_short(it, lang), base),
        if it.tool.risk == Risk::Redownload {
            Span::styled(
                lang.text().redownload_marker,
                Style::new().fg(Color::Yellow),
            )
        } else {
            Span::raw("")
        },
    ]);
    let (result, result_style) = result_cell(it, lang);
    Row::new([
        Cell::from(Span::styled(if it.selected { "✓" } else { " " }, accent())),
        Cell::from(Span::styled(it.tool.name(lang), base)),
        Cell::from(Span::styled(it.tool.category.label(lang), dim())),
        Cell::from(Span::styled(size, base)),
        Cell::from(Span::styled(files, dim())),
        Cell::from(method),
        Cell::from(Span::styled(result, result_style)),
    ])
}

fn draw_table(f: &mut Frame, area: Rect, app: &App) {
    let t = app.lang.text();
    let header = Row::new([
        "",
        t.col_tool,
        t.col_category,
        t.col_size,
        t.col_files,
        t.col_method,
        t.col_result,
    ])
    .style(Style::new().add_modifier(Modifier::BOLD));
    let rows: Vec<Row> = app.items.iter().map(|it| row(it, app.lang)).collect();
    // 70% of 120 cols = 76 cells for 7 columns (+1 spacing each); wider terminals grow the two Min columns
    let widths = [
        Constraint::Length(2),
        Constraint::Min(18),
        Constraint::Length(8),
        Constraint::Length(10),
        Constraint::Length(6),
        Constraint::Min(21),
        Constraint::Length(11),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::bordered().title(t.list_title))
        .row_highlight_style(Style::new().bg(Color::DarkGray))
        .highlight_symbol("▶ ");
    let mut state = TableState::default().with_selected(app.items.first().map(|_| app.cursor));
    f.render_stateful_widget(table, area, &mut state);
}

fn status_label(s: Status, lang: Lang) -> &'static str {
    let t = lang.text();
    match s {
        Status::Cleaned => t.outcome_cleaned,
        Status::Partial => t.outcome_partial,
        Status::Failed => t.outcome_failed,
    }
}

fn draw_detail(f: &mut Frame, area: Rect, app: &App) {
    let lang = app.lang;
    let block = Block::bordered().title(lang.text().detail_title);
    let Some(it) = app.items.get(app.cursor) else {
        f.render_widget(Paragraph::new("—").block(block), area);
        return;
    };
    let installed = it.installed();
    let size = if !installed {
        "—".to_string()
    } else if !it.scanned {
        "…".to_string()
    } else {
        fmt_bytes(it.bytes)
    };
    let mut lines = vec![
        Line::from(Span::styled(it.tool.name(lang), accent())),
        Line::from(
            lang.detail_category_risk(it.tool.category.label(lang), it.tool.risk.label(lang)),
        ),
        Line::from(lang.detail_size_files(&size, &fmt_count(it.files), it.errors)),
        Line::from(lang.detail_method(&method_long(it, lang))),
        Line::from(
            lang.detail_exe(
                &it.exe
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "—".into()),
            ),
        ),
    ];
    if !it.dirs.is_empty() {
        lines.push(Line::from(Span::styled(lang.text().detail_paths, dim())));
        lines.extend(
            it.dirs
                .iter()
                .map(|d| Line::from(format!("  {}", d.display()))),
        );
    }
    if let Some(o) = &it.outcome {
        lines.push(Line::from(Span::styled(lang.text().detail_last, dim())));
        lines.push(Line::from(lang.outcome_line(
            status_label(o.status, lang),
            &fmt_bytes(o.freed),
            &fmt_duration(o.elapsed),
        )));
        if let Some(note) = &o.note {
            lines.push(Line::from(Span::styled(
                note.render(lang),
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
/// current item progress: commands pulse, deletes show deleted / total, rescans count as done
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
    let lang = app.lang;
    match app.phase {
        Phase::Scanning => {
            let n = app.items.len();
            let done = n - app.pending;
            let ratio = if n == 0 { 1.0 } else { done as f64 / n as f64 };
            (
                ratio,
                lang.summary_scanning(done, n, &fmt_bytes(app.total_bytes())),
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
            let t = lang.text();
            (
                ratio,
                lang.progress_idle(n, &fmt_bytes(b), &fmt_bytes(total)),
                if n > 0 {
                    t.idle_hint_selected
                } else {
                    t.idle_hint_none
                }
                .to_string(),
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
                lang.progress_cleaning(
                    c.pos + 1,
                    n,
                    it.tool.name(lang),
                    &method_short(it, lang),
                    &fmt_duration(c.item_started.elapsed()),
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
        vec![Span::styled(app.lang.text().help, dim())],
        vec![Span::styled(
            app.status_text(),
            Style::new().fg(Color::Yellow),
        )],
        area.width,
    );
    f.render_widget(Paragraph::new(line), area);
}
