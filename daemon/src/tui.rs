use std::time::{Duration, Instant};

use crossterm::event::{Event, EventStream, KeyCode, KeyModifiers};
use tokio_stream::StreamExt;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Cell, Paragraph, Row, Table, Wrap},
    DefaultTerminal, Frame,
};
use tokio::time;
use tracing::Level;

use crate::log_capture::LogBuffer;
use crate::registry::Registry;

// ── Entry point ───────────────────────────────────────────────────────────────

/// Initialise the terminal, run the TUI event loop, then restore the terminal.
pub async fn run(registry: Registry, log_buffer: LogBuffer) -> anyhow::Result<()> {
    let terminal = ratatui::init();
    let result = run_app(terminal, registry, log_buffer).await;
    ratatui::restore();
    result
}

// ── App loop ──────────────────────────────────────────────────────────────────

async fn run_app(
    mut terminal: DefaultTerminal,
    registry: Registry,
    log_buffer: LogBuffer,
) -> anyhow::Result<()> {
    let mut events = EventStream::new();
    let mut ticker = time::interval(Duration::from_millis(250));
    let mut log_level = Level::INFO;

    loop {
        tokio::select! {
            // Periodic redraw
            _ = ticker.tick() => {
                terminal.draw(|f| draw(f, &registry, &log_buffer, log_level))?;
            }

            // Keyboard / mouse events
            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) => {
                        let quit = key.code == KeyCode::Char('c')
                            && key.modifiers.contains(KeyModifiers::CONTROL);
                        if quit {
                            return Ok(());
                        }
                        // Log level controls
                        match key.code {
                            KeyCode::Tab => {
                                log_level = cycle_log_level(log_level);
                            }
                            KeyCode::Char('1') => log_level = Level::ERROR,
                            KeyCode::Char('2') => log_level = Level::WARN,
                            KeyCode::Char('3') => log_level = Level::INFO,
                            KeyCode::Char('4') => log_level = Level::DEBUG,
                            _ => {}
                        }
                    }
                    // Stream closed — shouldn't normally happen
                    None => break,
                    _ => {}
                }
                terminal.draw(|f| draw(f, &registry, &log_buffer, log_level))?;
            }
        }
    }

    Ok(())
}

// ── Drawing ───────────────────────────────────────────────────────────────────

fn draw(frame: &mut Frame, registry: &Registry, log_buffer: &LogBuffer, log_level: Level) {
    // Fetch once so layout height and rendered rows are always in sync.
    let servers = registry.list_servers_full();

    // Build flat player list: (sid64, server_id)
    let players: Vec<(String, String)> = servers
        .iter()
        .flat_map(|s| {
            s.player_steam_ids
                .iter()
                .map(|sid| (sid.clone(), s.server_id.clone()))
                .collect::<Vec<_>>()
        })
        .collect();

    // Height for the servers table: border(2) + header(1) + rows (min 1)
    let servers_h = (3 + servers.len().max(1)) as u16;

    // Outer split: left column (servers + log) | right column (players, full height)
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Percentage(80), Constraint::Percentage(20)])
            .areas(frame.area());

    // Left column: servers table (fixed height) + log (fills rest) + footer
    let [servers_area, log_area, footer_area] =
        Layout::vertical([
            Constraint::Length(servers_h),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(left_area);

    draw_servers(frame, servers_area, &servers);
    draw_logs(frame, log_area, log_buffer, log_level);
    draw_footer(frame, footer_area, log_level);

    // Right column: players table fills the entire height
    draw_players(frame, right_area, &players);
}

// ── Log panel ─────────────────────────────────────────────────────────────────

fn draw_logs(frame: &mut Frame, area: Rect, log_buffer: &LogBuffer, max_level: Level) {
    let buf = log_buffer.lock().unwrap();

    let lines: Vec<Line> = buf
        .iter()
        .filter(|entry| entry.level <= max_level)
        .map(|entry| {
            let (level_label, level_color) = match entry.level {
                Level::ERROR => ("ERROR", Color::Red),
                Level::WARN  => ("WARN ", Color::Yellow),
                Level::INFO  => ("INFO ", Color::Green),
                Level::DEBUG => ("DEBUG", Color::Cyan),
                Level::TRACE => ("TRACE", Color::White),
            };

            let mut spans = vec![
                Span::styled(
                    format!("{} ", entry.timestamp),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("{level_label} "),
                    Style::default()
                        .fg(level_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(entry.message.clone()),
            ];

            if !entry.fields.is_empty() {
                spans.push(Span::styled(
                    format!("  {}", entry.fields),
                    Style::default().fg(Color::DarkGray),
                ));
            }

            Line::from(spans)
        })
        .collect();
    drop(buf);

    let inner_width  = area.width.saturating_sub(2);
    let inner_height = area.height.saturating_sub(2);

    let level_label = match max_level {
        Level::ERROR => "ERROR",
        Level::WARN => "WARN",
        Level::INFO => "INFO",
        Level::DEBUG => "DEBUG",
        Level::TRACE => "TRACE",
    };

    let widget = Paragraph::new(lines)
        .block(Block::bordered().title(format!(" Daemon Log [{}] ", level_label)).bold())
        .wrap(Wrap { trim: false });

    // Scroll so the newest (last) lines are always visible at the bottom.
    let total_rows = widget.line_count(inner_width) as u16;
    let scroll = total_rows.saturating_sub(inner_height);

    frame.render_widget(widget.scroll((scroll, 0)), area);
}

// ── Player mapping table ───────────────────────────────────────────────────

fn draw_players(frame: &mut Frame, area: Rect, players: &[(String, String)]) {
    let count = players.len();

    let header = Row::new([
        Cell::from("Server").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("SteamID64").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let mut sorted_players: Vec<&(String, String)> = players.iter().collect();
    sorted_players.sort_by(|a, b| a.1.cmp(&b.1));

    let rows: Vec<Row> = sorted_players
        .iter()
        .map(|(sid, server_id)| {
            Row::new([
                Cell::from(server_id.as_str()).style(Style::default().fg(Color::Cyan)),
                Cell::from(sid.as_str()),
            ])
        })
        .collect();

    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("---")
            .style(Style::default().fg(Color::DarkGray))])]
    } else {
        rows
    };

    // SteamID64 is always 17 digits
    let widths = [
        Constraint::Length(10),
        Constraint::Length(17),
    ];

    let title = format!(" Players ({count}) ");
    let table = Table::new(display_rows, widths)
        .header(header)
        .block(Block::bordered().title(title).bold());

    frame.render_widget(table, area);
}

// ── Server table ──────────────────────────────────────────────────────────────

fn draw_servers(frame: &mut Frame, area: Rect, servers: &[crate::registry::ConnectedServer]) {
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
            let hb_str = format_elapsed(elapsed);
            let hb_color = if elapsed.as_secs() > 25 {
                Color::Red
            } else {
                Color::Green
            };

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

    // If there are no servers, show a placeholder row
    let display_rows: Vec<Row> = if rows.is_empty() {
        vec![Row::new([Cell::from("— no servers connected —")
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

// ── Footer ────────────────────────────────────────────────────────────────────

fn draw_footer(frame: &mut Frame, area: Rect, current_level: Level) {
    let levels = [
        (Level::ERROR, "1:Error"),
        (Level::WARN, "2:Warn"),
        (Level::INFO, "3:Info"),
        (Level::DEBUG, "4:Debug"),
    ];

    let mut spans: Vec<Span> = Vec::new();
    spans.push(Span::styled(" Log: ", Style::default().fg(Color::DarkGray)));

    for (i, (level, label)) in levels.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(" "));
        }
        if *level <= current_level {
            let bg_color = match *level {
                Level::ERROR => Color::Red,
                Level::WARN => Color::Yellow,
                Level::INFO => Color::Green,
                Level::DEBUG => Color::Cyan,
                _ => Color::White,
            };
            spans.push(Span::styled(
                format!(" {} ", label),
                Style::default().fg(Color::Black).bg(bg_color),
            ));
        } else {
            spans.push(Span::styled(
                format!(" {} ", label),
                Style::default().fg(Color::DarkGray),
            ));
        }
    }

    spans.push(Span::styled(" │ ", Style::default().fg(Color::DarkGray)));
    spans.push(Span::styled(" Tab ", Style::default().fg(Color::Black).bg(Color::White)));
    spans.push(Span::raw(" cycle  "));
    spans.push(Span::styled(" Ctrl+C ", Style::default().fg(Color::Black).bg(Color::White)));
    spans.push(Span::raw(" quit  "));
    spans.push(Span::styled(" Ctrl+P Ctrl+Q ", Style::default().fg(Color::Black).bg(Color::White)));
    spans.push(Span::raw(" detach docker"));

    let line = Line::from(spans);
    frame.render_widget(Paragraph::new(line), area);
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn cycle_log_level(current: Level) -> Level {
    match current {
        Level::ERROR => Level::WARN,
        Level::WARN => Level::INFO,
        Level::INFO => Level::DEBUG,
        Level::DEBUG => Level::ERROR,
        Level::TRACE => Level::ERROR,
    }
}

fn format_elapsed(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs}s ago")
    } else {
        format!("{}m{}s ago", secs / 60, secs % 60)
    }
}
