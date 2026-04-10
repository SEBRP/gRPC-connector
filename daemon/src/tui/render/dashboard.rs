use std::time::Instant;

use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    widgets::{Block, Cell, Row, Table},
    Frame,
};

use super::HEADER_STYLE;

use multi_server_common::tui as shared_tui;
use crate::player_registry::{NetworkPlayer, PlayerRoute};

use crate::tui::app::App;
use super::or_empty_row;

pub(super) fn draw_dashboard(frame: &mut Frame, area: Rect, app: &App) {
    let servers = app.registry.list_servers_full();
    let players = app.player_registry.list_all();

    let servers_h = (3 + servers.len().max(1)) as u16;
    let proxy_count = app.proxy_registry.len();
    let proxy_h = (3 + proxy_count.max(1).min(4)) as u16;
    let [top_area, players_area] =
        Layout::vertical([
            Constraint::Length(servers_h.max(proxy_h)),
            Constraint::Min(4),
        ])
        .areas(area);

    let [servers_area, proxies_area] =
        Layout::horizontal([Constraint::Percentage(75), Constraint::Percentage(25)])
            .areas(top_area);

    draw_servers_table(frame, servers_area, &servers);
    draw_proxies(frame, proxies_area, &app.proxy_registry);
    draw_players(frame, players_area, &players);
}

fn draw_players(frame: &mut Frame, area: Rect, players: &[NetworkPlayer]) {
    let count = players.len();

    let header = Row::new([
        Cell::from("Server").style(HEADER_STYLE),
        Cell::from("SteamID64").style(HEADER_STYLE),
        Cell::from("Via").style(HEADER_STYLE),
        Cell::from("IP").style(HEADER_STYLE),
    ])
    .height(1);

    let rows: Vec<Row> = players
        .iter()
        .map(|p| {
            let (via, ip) = match &p.route {
                PlayerRoute::Proxy { proxy_id, client_ip, client_port } => (
                    proxy_id.as_str().to_string(),
                    format!("{}:{}", client_ip, client_port),
                ),
                PlayerRoute::Direct => ("direct".to_string(), "—".to_string()),
            };
            let via_color = match &p.route {
                PlayerRoute::Proxy { .. } => Color::Green,
                PlayerRoute::Direct => Color::DarkGray,
            };
            Row::new([
                Cell::from(p.server_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(p.steam_id_64.as_str()),
                Cell::from(via).style(Style::default().fg(via_color)),
                Cell::from(ip).style(Style::default().fg(Color::DarkGray)),
            ])
        })
        .collect();

    let widths = [
        Constraint::Length(12),
        Constraint::Length(17),
        Constraint::Length(10),
        Constraint::Min(7),
    ];

    let title = format!(" Players ({count}) ");
    let table = Table::new(or_empty_row(rows, "---"), widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}

fn draw_proxies(frame: &mut Frame, area: Rect, proxy_registry: &crate::proxy_registry::ProxyRegistry) {
    let count = proxy_registry.len();
    let proxies = proxy_registry.list_entries();

    let header = Row::new([
        Cell::from("Proxy ID").style(HEADER_STYLE),
        Cell::from("Clients").style(HEADER_STYLE),
        Cell::from("Uptime").style(HEADER_STYLE),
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

    let widths = [Constraint::Min(8), Constraint::Length(7), Constraint::Length(8)];

    let title = format!(" Proxies ({count}) ");
    let table = Table::new(or_empty_row(rows, "--- none ---"), widths)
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
        Cell::from("Server ID").style(HEADER_STYLE),
        Cell::from("Hostname").style(HEADER_STYLE),
        Cell::from("Address").style(HEADER_STYLE),
        Cell::from("Map").style(HEADER_STYLE),
        Cell::from("Gamemode").style(HEADER_STYLE),
        Cell::from("Players").style(HEADER_STYLE),
        Cell::from("Bots").style(HEADER_STYLE),
        Cell::from("Heartbeat").style(HEADER_STYLE),
    ])
    .height(1);

    let rows: Vec<Row> = servers
        .iter()
        .map(|s| {
            let elapsed = now.duration_since(s.last_heartbeat);
            let hb_str = shared_tui::format_elapsed(elapsed);
            let hb_color = shared_tui::staleness_color(elapsed, 25, 25);

            // Players column shows real players only (bot-free), against the
            // player-visible cap (max_players minus bot slots).
            let effective_max = (s.max_players - s.bot_count).max(0);
            let players = format!("{}/{}", s.player_count, effective_max);
            let player_color = if s.player_count > 0 {
                Color::Green
            } else {
                Color::DarkGray
            };
            let bot_color = if s.bot_count > 0 {
                Color::Yellow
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
                Cell::from(s.bot_count.to_string()).style(Style::default().fg(bot_color)),
                Cell::from(hb_str).style(Style::default().fg(hb_color)),
            ])
        })
        .collect();

    let widths = [
        Constraint::Length(12),
        Constraint::Min(10),
        Constraint::Length(21),
        Constraint::Min(8),
        Constraint::Length(10),
        Constraint::Length(8),
        Constraint::Length(5),
        Constraint::Length(9),
    ];

    let title = format!(" Connected Servers ({server_count}) ");
    let table = Table::new(or_empty_row(rows, "--- no servers connected ---"), widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}
