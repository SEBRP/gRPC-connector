use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row},
    Frame,
};

use multi_server_common::tui as shared_tui;

use crate::tui::app::{ALL_PAGES, App, ConfigSection, InputMode, Page};

mod dashboard;
mod config;
mod editor;

use dashboard::draw_dashboard;
use config::draw_config;
use editor::draw_rule_editor_popup;

// -- Shared helpers ------------------------------------------------------------

pub(super) const HEADER_STYLE: Style = Style::new().fg(Color::Yellow).bold();

/// If `rows` is empty, returns a single placeholder row with `empty_msg`.
pub(super) fn or_empty_row<'a>(rows: Vec<Row<'a>>, empty_msg: &'a str) -> Vec<Row<'a>> {
    if rows.is_empty() {
        vec![Row::new([Cell::from(empty_msg).style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    }
}

// -- Drawing -------------------------------------------------------------------

pub(super) fn draw(frame: &mut Frame, app: &App) {
    let [main_area, footer_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)])
            .areas(frame.area());

    let [tab_area, content_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0)])
            .areas(main_area);

    draw_page_tabs(frame, tab_area, app.page);

    match app.page {
        Page::Dashboard => draw_dashboard(frame, content_area, app),
        Page::Config => {
            draw_config(frame, content_area, app);
            if app.rule_editor.is_some() {
                draw_rule_editor_popup(frame, app);
            }
        }
        Page::Logs => draw_logs_page(frame, content_area, app),
    }

    draw_footer(frame, footer_area, app);
}

fn draw_page_tabs(frame: &mut Frame, area: Rect, current: Page) {
    let spans: Vec<Span> = ALL_PAGES
        .iter()
        .flat_map(|&p| {
            let style = if p == current {
                Style::default().fg(Color::Cyan).bold()
            } else {
                Style::default().fg(Color::DarkGray)
            };
            let sep = if p == *ALL_PAGES.last().unwrap() {
                Span::raw("")
            } else {
                Span::styled(" | ", Style::default().fg(Color::DarkGray))
            };
            [Span::styled(format!(" {} ", p.label()), style), sep]
        })
        .collect();

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_logs_page(frame: &mut Frame, area: Rect, app: &App) {
    shared_tui::draw_tracing_log_panel(
        frame,
        area,
        "Daemon Log",
        true,
        &app.logs,
        app.log_level,
        app.auto_scroll,
        app.log_scroll,
    );
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    if app.input_mode != InputMode::Normal {
        return;
    }

    let mut extra: Vec<Span> = Vec::new();
    extra.extend(shared_tui::keybind("Tab", "page"));

    match app.page {
        Page::Dashboard => {}
        Page::Config => {
            extra.extend(shared_tui::keybind("S-Tab", "section"));
            extra.extend(shared_tui::keybind("^|v", "navigate"));
            match app.config_section {
                ConfigSection::DefaultServer => {
                    extra.extend(shared_tui::keybind("Enter", "select"));
                }
                ConfigSection::ManualRules => {
                    extra.extend(shared_tui::keybind("a", "add"));
                    extra.extend(shared_tui::keybind("d", "delete"));
                    extra.extend(shared_tui::keybind("Enter", "edit"));
                }
            }
        }
        Page::Logs => {
            extra.extend(shared_tui::keybind("^|v", "scroll"));
            extra.extend(shared_tui::keybind("End", "auto-scroll"));
        }
    }

    extra.extend(shared_tui::common_keybinds());
    shared_tui::draw_log_level_bar(frame, area, app.log_level, extra);
}
