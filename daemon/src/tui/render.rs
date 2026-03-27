use std::time::Instant;

use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Cell, Paragraph, Row, Table},
    Frame,
};

use multi_server_common::tui as shared_tui;
use crate::routing_store::{RuleSource, StoredRule};

use super::app::{
    ALL_PAGES, App, ConfigSection, InputMode, Page, RuleField,
};

// -- Drawing -------------------------------------------------------------------

pub(super) fn draw(frame: &mut Frame, app: &App) {
    let [main_area, footer_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)])
            .areas(frame.area());

    // Draw page tabs at top
    let [tab_area, content_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0)])
            .areas(main_area);

    draw_page_tabs(frame, tab_area, app.page);

    match app.page {
        Page::Dashboard => draw_dashboard(frame, content_area, app),
        Page::Config => draw_config(frame, content_area, app),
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
                Span::styled(" │ ", Style::default().fg(Color::DarkGray))
            };
            [Span::styled(format!(" {} ", p.label()), style), sep]
        })
        .collect();

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

// -- Dashboard page (existing layout) -----------------------------------------

fn draw_dashboard(frame: &mut Frame, area: Rect, app: &App) {
    let servers = app.registry.list_servers_full();
    let proxy_clients = app.proxy_registry.list_clients();

    let servers_h = (3 + servers.len().max(1)) as u16;

    let [left_area, right_area] =
        Layout::horizontal([Constraint::Percentage(80), Constraint::Percentage(20)])
            .areas(area);

    let [servers_area, log_area] =
        Layout::vertical([
            Constraint::Length(servers_h),
            Constraint::Min(0),
        ])
        .areas(left_area);

    // Right sidebar: players on top, proxies & routing below
    let proxy_count = app.proxy_registry.len();
    let routing_rules = app.routing_store.snapshot();
    let routing_h = (3 + routing_rules.len().max(1).min(8)) as u16;
    let proxy_h = (3 + proxy_count.max(1).min(4)) as u16;

    let [players_area, proxies_area, routing_area] =
        Layout::vertical([
            Constraint::Min(4),
            Constraint::Length(proxy_h),
            Constraint::Length(routing_h),
        ])
        .areas(right_area);

    draw_servers_table(frame, servers_area, &servers);
    draw_dashboard_logs(frame, log_area, app);
    draw_players(frame, players_area, &proxy_clients);
    draw_proxies(frame, proxies_area, &app.proxy_registry);
    draw_routing_rules(frame, routing_area, &routing_rules);
}

fn draw_dashboard_logs(frame: &mut Frame, area: Rect, app: &App) {
    shared_tui::draw_tracing_log_panel(
        frame,
        area,
        "Daemon Log",
        app.page == Page::Dashboard,
        &app.logs,
        app.log_level,
        app.auto_scroll,
        app.log_scroll,
    );
}

fn draw_players(frame: &mut Frame, area: Rect, clients: &[crate::proxy_registry::ClientInfo]) {
    let count = clients.len();

    let header = Row::new([
        Cell::from("Server").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("SteamID64").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("IP").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let mut sorted: Vec<&crate::proxy_registry::ClientInfo> = clients.iter().collect();
    sorted.sort_by(|a, b| a.backend_server_id.cmp(&b.backend_server_id));

    let rows: Vec<Row> = sorted
        .iter()
        .map(|c| {
            Row::new([
                Cell::from(c.backend_server_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(c.steam_id_64.as_str()),
                Cell::from(format!("{}:{}", c.client_ip, c.client_port)).style(Style::default().fg(Color::DarkGray)),
            ])
        })
        .collect();

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    let widths = [Constraint::Length(10), Constraint::Length(17), Constraint::Min(7)];

    let title = format!(" Players ({count}) ");
    let table = Table::new(display_rows, widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}

fn draw_proxies(frame: &mut Frame, area: Rect, proxy_registry: &crate::proxy_registry::ProxyRegistry) {
    let count = proxy_registry.len();
    let proxies = proxy_registry.list_entries();

    let header = Row::new([
        Cell::from("Proxy ID").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Clients").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Uptime").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let rows: Vec<Row> = proxies
        .iter()
        .map(|(proxy_id, client_count, uptime)| {
            Row::new([
                Cell::from(proxy_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(client_count.to_string()),
                Cell::from(shared_tui::format_elapsed(*uptime)),
            ])
        })
        .collect();

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("--- none ---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    let widths = [Constraint::Min(8), Constraint::Length(7), Constraint::Length(8)];

    let title = format!(" Proxies ({count}) ");
    let table = Table::new(display_rows, widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}

fn draw_routing_rules(frame: &mut Frame, area: Rect, rules: &[StoredRule]) {
    let count = rules.len();

    let header = Row::new([
        Cell::from("SteamID64").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Target").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Pri").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Src").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let rows: Vec<Row> = rules
        .iter()
        .map(|r| {
            let src = match r.source {
                RuleSource::GameServer => "GS",
                RuleSource::Manual => "OP",
            };
            Row::new([
                Cell::from(r.steam_id_64.as_str()),
                Cell::from(r.target_server_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(r.priority.to_string()),
                Cell::from(src).style(Style::default().fg(Color::DarkGray)),
            ])
        })
        .collect();

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("--- none ---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    let widths = [Constraint::Length(17), Constraint::Min(6), Constraint::Length(3), Constraint::Length(3)];

    let title = format!(" Routing ({count}) ");
    let table = Table::new(display_rows, widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}

fn draw_servers_table(
    frame: &mut Frame,
    area: Rect,
    servers: &[crate::registry::ConnectedServer],
) {
    let now = Instant::now();
    let server_count = servers.len();

    let header = Row::new([
        Cell::from("Server ID").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Hostname").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Address").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Map").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Gamemode").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Players").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Heartbeat").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let rows: Vec<Row> = servers
        .iter()
        .map(|s| {
            let elapsed = now.duration_since(s.last_heartbeat);
            let hb_str = shared_tui::format_elapsed(elapsed);
            let hb_color = shared_tui::staleness_color(elapsed, 25, 25);

            let players = format!("{}/{}", s.player_count, s.max_players);
            let player_color = if s.player_count > 0 {
                Color::Green
            } else {
                Color::DarkGray
            };

            Row::new([
                Cell::from(s.server_id.clone()),
                Cell::from(s.hostname.clone()),
                Cell::from(s.server_address.clone()),
                Cell::from(s.map.clone()),
                Cell::from(s.gamemode.clone()),
                Cell::from(players).style(Style::default().fg(player_color)),
                Cell::from(hb_str).style(Style::default().fg(hb_color)),
            ])
        })
        .collect();

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("--- no servers connected ---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    let widths = [
        Constraint::Length(12),
        Constraint::Min(10),
        Constraint::Length(21),
        Constraint::Min(8),
        Constraint::Length(10),
        Constraint::Length(8),
        Constraint::Length(9),
    ];

    let title = format!(" Connected Servers ({server_count}) ");
    let table = Table::new(display_rows, widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}

// -- Config page ---------------------------------------------------------------

fn draw_config(frame: &mut Frame, area: Rect, app: &App) {
    let servers = app.registry.list_servers_full();
    let manual_rules = app.routing_store.manual_snapshot();

    let server_section_h = (4 + servers.len().max(1)) as u16;

    let [server_area, rules_area] =
        Layout::vertical([
            Constraint::Length(server_section_h.min(area.height / 2)),
            Constraint::Min(6),
        ])
        .areas(area);

    draw_config_default_server(frame, server_area, app, &servers);
    draw_config_manual_rules(frame, rules_area, app, &manual_rules);

    // Overlay rule editor if active
    if app.rule_editor.is_some() {
        draw_rule_editor_popup(frame, app);
    }
}

fn draw_config_default_server(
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

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("--- no servers online ---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    let widths = [Constraint::Length(2), Constraint::Min(10), Constraint::Length(8)];

    let help = if focused { " [Enter] = select " } else { "" };
    let table = Table::new(display_rows, widths)
        .block(
            Block::bordered()
                .title(format!(" Default Server {help}"))
                .border_style(Style::default().fg(border_color)),
        );

    frame.render_widget(table, area);
}

fn draw_config_manual_rules(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    rules: &[StoredRule],
) {
    let focused = app.config_section == ConfigSection::ManualRules;
    let border_color = shared_tui::focused_border_color(focused);

    let header = Row::new([
        Cell::from("SteamID64").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Target Server").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Priority").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("TTL").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let rows: Vec<Row> = rules
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let ttl_str = if r.ttl_seconds > 0 {
                format!("{}s", r.ttl_seconds)
            } else {
                "perm".into()
            };
            let highlight = if focused && i == app.rule_cursor {
                Style::default().bg(Color::DarkGray).bold()
            } else {
                Style::default()
            };
            Row::new([
                Cell::from(r.steam_id_64.as_str()),
                Cell::from(r.target_server_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(r.priority.to_string()),
                Cell::from(ttl_str),
            ])
            .style(highlight)
        })
        .collect();

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("--- none ---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    let widths = [
        Constraint::Length(18),
        Constraint::Min(10),
        Constraint::Length(8),
        Constraint::Length(6),
    ];

    let help = if focused {
        " [a]dd [d]el [Enter]edit "
    } else {
        ""
    };
    let title = format!(" Manual Routing Rules ({}) {help}", rules.len());
    let table = Table::new(display_rows, widths)
        .header(header)
        .block(
            Block::bordered()
                .title(title)
                .border_style(Style::default().fg(border_color)),
        );

    frame.render_widget(table, area);
}

fn draw_rule_editor_popup(frame: &mut Frame, app: &App) {
    let editor = match &app.rule_editor {
        Some(e) => e,
        None => return,
    };

    let area = frame.area();
    let popup_width = 56u16.min(area.width.saturating_sub(4));
    let popup_height = 12u16.min(area.height.saturating_sub(4));
    let x = area.width.saturating_sub(popup_width) / 2;
    let y = area.height.saturating_sub(popup_height) / 2;
    let popup_area = Rect::new(x, y, popup_width, popup_height);

    frame.render_widget(ratatui::widgets::Clear, popup_area);

    let active_field = match app.input_mode {
        InputMode::Editing(f) => Some(f),
        _ => None,
    };

    let fields = [
        (RuleField::SteamId, &editor.steam_id),
        (RuleField::TargetServer, &editor.target_server),
        (RuleField::Priority, &editor.priority),
        (RuleField::Ttl, &editor.ttl),
    ];

    let mut lines: Vec<Line> = Vec::new();
    for (field, value) in &fields {
        let is_active = active_field == Some(*field);
        let label_style = if is_active {
            Style::default().fg(Color::Yellow).bold()
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let value_display = if is_active {
            format!("{}_", value)
        } else {
            value.to_string()
        };
        let value_style = if is_active {
            Style::default().fg(Color::White)
        } else {
            Style::default().fg(Color::Gray)
        };
        lines.push(Line::from(vec![
            Span::styled(format!(" {:14}", field.label()), label_style),
            Span::styled(value_display, value_style),
        ]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled("Tab", Style::default().fg(Color::Yellow)),
        Span::raw(" next field  "),
        Span::styled("Enter", Style::default().fg(Color::Yellow)),
        Span::raw(" save  "),
        Span::styled("Esc", Style::default().fg(Color::Yellow)),
        Span::raw(" cancel"),
    ]));
    lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled("Priority: ", Style::default().fg(Color::DarkGray)),
        Span::styled("higher number = higher priority", Style::default().fg(Color::DarkGray)),
    ]));

    let block = Block::bordered()
        .title(" Edit Routing Rule ")
        .border_style(Style::default().fg(Color::Magenta));

    let paragraph = Paragraph::new(lines).block(block);
    frame.render_widget(paragraph, popup_area);
}

// -- Logs page (full-width) ----------------------------------------------------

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

// -- Footer --------------------------------------------------------------------

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    if app.input_mode != InputMode::Normal {
        // Editor is active — footer is handled by the popup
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
