use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crossterm::event::{Event, EventStream, KeyCode, KeyEventKind, KeyModifiers};
use tokio_stream::StreamExt;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    text::Span,
    widgets::{Block, Cell, Row, Table},
    DefaultTerminal, Frame,
};
use tokio::time;
use tracing::Level;

use multi_server_common::log_buffer::{LogBuffer, LogEntry};
use multi_server_common::tui as shared_tui;
use crate::proxy_registry::ProxyRegistry;
use crate::registry::Registry;
use crate::routing_store::RoutingStore;

const MAX_LOG_LINES: usize = 2000;

// -- Panel focus ---------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    Servers,
    Logs,
}

impl Panel {
    fn next(self) -> Self {
        match self {
            Panel::Servers => Panel::Logs,
            Panel::Logs => Panel::Servers,
        }
    }
}

// -- App state -----------------------------------------------------------------

struct App {
    registry: Registry,
    proxy_registry: ProxyRegistry,
    routing_store: RoutingStore,
    log_buffer: LogBuffer,
    logs: VecDeque<LogEntry>,
    log_level: Level,
    log_scroll: usize,
    auto_scroll: bool,
    focused: Panel,
}

impl App {
    fn new(
        registry: Registry,
        proxy_registry: ProxyRegistry,
        routing_store: RoutingStore,
        log_buffer: LogBuffer,
    ) -> Self {
        Self {
            registry,
            proxy_registry,
            routing_store,
            log_buffer,
            logs: VecDeque::with_capacity(MAX_LOG_LINES),
            log_level: Level::INFO,
            log_scroll: 0,
            auto_scroll: true,
            focused: Panel::Servers,
        }
    }

    fn tick(&mut self) {
        self.log_buffer.drain_into(&mut self.logs, MAX_LOG_LINES);
    }

    fn scroll_up(&mut self) {
        self.log_scroll = self.log_scroll.saturating_sub(1);
        self.auto_scroll = false;
    }

    fn scroll_down(&mut self) {
        self.log_scroll = self.log_scroll.saturating_add(1);
    }

    fn focus_next(&mut self) {
        self.focused = self.focused.next();
        if self.focused != Panel::Logs {
            self.auto_scroll = true;
        }
    }
}

// -- Entry point ---------------------------------------------------------------

/// Initialise the terminal, run the TUI event loop, then restore the terminal.
pub async fn run(
    registry: Registry,
    proxy_registry: ProxyRegistry,
    routing_store: RoutingStore,
    log_buffer: LogBuffer,
) -> anyhow::Result<()> {
    let terminal = ratatui::init();
    let result = run_app(terminal, registry, proxy_registry, routing_store, log_buffer).await;
    ratatui::restore();
    result
}

// -- App loop ------------------------------------------------------------------

async fn run_app(
    mut terminal: DefaultTerminal,
    registry: Registry,
    proxy_registry: ProxyRegistry,
    routing_store: RoutingStore,
    log_buffer: LogBuffer,
) -> anyhow::Result<()> {
    let mut events = EventStream::new();
    let mut ticker = time::interval(Duration::from_millis(250));
    let mut app = App::new(registry, proxy_registry, routing_store, log_buffer);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                app.tick();
                terminal.draw(|f| draw(f, &app))?;
            }

            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) => {
                        if key.kind != KeyEventKind::Press {
                            continue;
                        }

                        // Quit
                        if key.code == KeyCode::Char('c')
                            && key.modifiers.contains(KeyModifiers::CONTROL)
                        {
                            return Ok(());
                        }

                        match key.code {
                            // Panel focus
                            KeyCode::Tab => app.focus_next(),

                            // Navigation (only affects logs when focused)
                            KeyCode::Up | KeyCode::Char('k')
                                if app.focused == Panel::Logs =>
                            {
                                app.scroll_up();
                            }
                            KeyCode::Down | KeyCode::Char('j')
                                if app.focused == Panel::Logs =>
                            {
                                app.scroll_down();
                            }
                            KeyCode::End if app.focused == Panel::Logs => {
                                app.auto_scroll = true;
                            }

                            // Log level controls (always active)
                            KeyCode::Char('1') => app.log_level = Level::ERROR,
                            KeyCode::Char('2') => app.log_level = Level::WARN,
                            KeyCode::Char('3') => app.log_level = Level::INFO,
                            KeyCode::Char('4') => app.log_level = Level::DEBUG,

                            _ => {}
                        }
                    }
                    None => break,
                    _ => {}
                }
                app.tick();
                terminal.draw(|f| draw(f, &app))?;
            }
        }
    }

    Ok(())
}
// -- Drawing -------------------------------------------------------------------

fn draw(frame: &mut Frame, app: &App) {
    let servers = app.registry.list_servers_full();
    let proxy_clients = app.proxy_registry.list_clients();

    let servers_h = (3 + servers.len().max(1)) as u16;

    let [left_area, right_area] =
        Layout::horizontal([Constraint::Percentage(80), Constraint::Percentage(20)])
            .areas(frame.area());

    let [servers_area, log_area, footer_area] =
        Layout::vertical([
            Constraint::Length(servers_h),
            Constraint::Min(0),
            Constraint::Length(1),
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

    draw_servers(frame, servers_area, &servers, app.focused == Panel::Servers);
    draw_logs(frame, log_area, app);
    draw_footer(frame, footer_area, app);
    draw_players(frame, players_area, &proxy_clients);
    draw_proxies(frame, proxies_area, &app.proxy_registry);
    draw_routing_rules(frame, routing_area, &routing_rules);
}

// -- Log panel -----------------------------------------------------------------

fn draw_logs(frame: &mut Frame, area: Rect, app: &App) {
    shared_tui::draw_tracing_log_panel(
        frame,
        area,
        "Daemon Log",
        app.focused == Panel::Logs,
        &app.logs,
        app.log_level,
        app.auto_scroll,
        app.log_scroll,
    );
}

// -- Player mapping table ------------------------------------------------------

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

// -- Proxies table -------------------------------------------------------------

fn draw_proxies(frame: &mut Frame, area: Rect, proxy_registry: &ProxyRegistry) {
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

// -- Routing rules table -------------------------------------------------------

fn draw_routing_rules(frame: &mut Frame, area: Rect, rules: &[crate::routing_store::StoredRule]) {
    let count = rules.len();

    let header = Row::new([
        Cell::from("SteamID64").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Target").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Pri").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let rows: Vec<Row> = rules
        .iter()
        .map(|r| {
            let ttl_str = if r.ttl_seconds > 0 {
                format!("{}s", r.ttl_seconds)
            } else {
                "-".into()
            };
            let _ = ttl_str; // TTL not shown to save space; priority is more useful
            Row::new([
                Cell::from(r.steam_id_64.as_str()),
                Cell::from(r.target_server_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(r.priority.to_string()),
            ])
        })
        .collect();

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("--- none ---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    let widths = [Constraint::Length(17), Constraint::Min(6), Constraint::Length(3)];

    let title = format!(" Routing ({count}) ");
    let table = Table::new(display_rows, widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}

// -- Server table --------------------------------------------------------------

fn draw_servers(
    frame: &mut Frame,
    area: Rect,
    servers: &[crate::registry::ConnectedServer],
    focused: bool,
) {
    let now = Instant::now();
    let server_count = servers.len();
    let border_color = shared_tui::focused_border_color(focused);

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
        .block(
            Block::bordered()
                .title(title)
                .bold()
                .border_style(Style::default().fg(border_color)),
        );

    frame.render_widget(table, area);
}

// -- Footer --------------------------------------------------------------------

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let mut extra: Vec<Span> = Vec::new();
    extra.extend(shared_tui::keybind("Tab", "panel"));
    extra.extend(shared_tui::keybind("^|v", "scroll"));
    extra.extend(shared_tui::common_keybinds());
    shared_tui::draw_log_level_bar(frame, area, app.log_level, extra);
}
