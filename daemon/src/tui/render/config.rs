use std::time::Instant;

use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Cell, Row, Table},
    Frame,
};

use super::HEADER_STYLE;

use multi_server_common::tui as shared_tui;
use crate::routing_store::{RuleSource, StoredRule};

use crate::tui::app::{App, ConfigSection};
use super::or_empty_row;

pub(super) fn draw_config(frame: &mut Frame, area: Rect, app: &App) {
    let servers = app.registry.list_servers_full();
    let all_rules = sorted_rules(app.routing_store.snapshot());

    let server_section_h = (4 + servers.len().max(1)) as u16;

    let [server_area, rules_area] =
        Layout::vertical([
            Constraint::Length(server_section_h.min(area.height / 2)),
            Constraint::Min(6),
        ])
        .areas(area);

    draw_config_default_server(frame, server_area, app, &servers);
    draw_config_manual_rules(frame, rules_area, app, &all_rules);
}

pub(super) fn draw_config_default_server(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    servers: &[crate::registry::ConnectedServer],
) {
    let focused = app.config_section == ConfigSection::DefaultServer;
    let border_color = shared_tui::focused_border_color(focused);
    let current_default = app.proxy_registry.default_server();

    let rows: Vec<Row> = servers
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let is_current = s.server_id == current_default;
            let marker = if is_current { "●" } else { " " };
            let marker_color = if is_current { Color::Green } else { Color::DarkGray };
            let highlight = if focused && i == app.server_cursor {
                Style::default().bg(Color::DarkGray).bold()
            } else {
                Style::default()
            };

            Row::new([
                Cell::from(marker).style(Style::default().fg(marker_color)),
                Cell::from(s.server_id.clone()),
                Cell::from(format!("{}/{}", s.player_count, s.max_players)),
            ])
            .style(highlight)
        })
        .collect();

    let widths = [Constraint::Length(2), Constraint::Min(10), Constraint::Length(8)];

    let help = if focused { " [Enter] = select " } else { "" };
    let table = Table::new(or_empty_row(rows, "--- no servers online ---"), widths)
        .block(
            Block::bordered()
                .title(format!(" Default Server {help}"))
                .border_style(Style::default().fg(border_color)),
        );

    frame.render_widget(table, area);
}

pub(super) fn draw_config_manual_rules(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    rules: &[StoredRule],
) {
    let focused = app.config_section == ConfigSection::ManualRules;
    let border_color = shared_tui::focused_border_color(focused);
    let now = Instant::now();

    let header = Row::new([
        Cell::from("SteamID64").style(HEADER_STYLE),
        Cell::from("Target Server").style(HEADER_STYLE),
        Cell::from("Priority").style(HEADER_STYLE),
        Cell::from("TTL").style(HEADER_STYLE),
        Cell::from("Src").style(HEADER_STYLE),
    ])
    .height(1);

    let mut manual_idx = 0usize;
    let rows: Vec<Row> = rules
        .iter()
        .map(|r| {
            let ttl_str = match r.expires_at {
                Some(exp) => {
                    let remaining = exp.saturating_duration_since(now).as_secs();
                    format!("{}s", remaining)
                }
                None => "perm".into(),
            };
            let (src_str, src_color) = match r.source {
                RuleSource::Manual => ("op", Color::Yellow),
                RuleSource::GameServer => ("gm", Color::Cyan),
            };
            let is_manual = r.source == RuleSource::Manual;
            let highlighted = focused && is_manual && manual_idx == app.rule_cursor;
            if is_manual {
                manual_idx += 1;
            }
            let highlight = if highlighted {
                Style::default().bg(Color::DarkGray).bold()
            } else {
                Style::default()
            };
            Row::new([
                Cell::from(r.steam_id_64.as_str()),
                Cell::from(r.target_server_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(r.priority.to_string()),
                Cell::from(ttl_str),
                Cell::from(src_str).style(Style::default().fg(src_color)),
            ])
            .style(highlight)
        })
        .collect();

    let widths = [
        Constraint::Length(18),
        Constraint::Min(10),
        Constraint::Length(8),
        Constraint::Length(6),
        Constraint::Length(3),
    ];

    let manual_count = rules.iter().filter(|r| r.source == RuleSource::Manual).count();
    let help = if focused {
        " [a]dd [d]el [Enter]edit "
    } else {
        ""
    };
    let title = format!(" Routing Rules ({} total, {} manual) {help}", rules.len(), manual_count);
    let table = Table::new(or_empty_row(rows, "--- none ---"), widths)
        .header(header)
        .block(
            Block::bordered()
                .title(title)
                .border_style(Style::default().fg(border_color)),
        );

    frame.render_widget(table, area);
}

/// Sort rules: TTL rules first (ascending remaining time), then permanent rules (ascending priority).
fn sorted_rules(mut rules: Vec<StoredRule>) -> Vec<StoredRule> {
    let now = Instant::now();
    rules.sort_by(|a, b| {
        match (a.expires_at, b.expires_at) {
            // Both have TTL: sort by remaining time ascending
            (Some(a_exp), Some(b_exp)) => {
                let a_rem = a_exp.saturating_duration_since(now);
                let b_rem = b_exp.saturating_duration_since(now);
                a_rem.cmp(&b_rem)
            }
            // TTL rule before permanent
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            // Both permanent: sort by priority ascending
            (None, None) => a.priority.cmp(&b.priority),
        }
    });
    rules
}
