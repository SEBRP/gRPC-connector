use std::time::Duration;

use crossterm::event::{Event, EventStream, KeyCode, KeyEventKind, KeyModifiers};
use tokio_stream::StreamExt;
use ratatui::DefaultTerminal;
use tokio::time;
use tracing::Level;

use multi_server_common::log_buffer::LogBuffer;
use crate::proxy_registry::ProxyRegistry;
use crate::registry::Registry;
use crate::routing_store::RoutingStore;

use super::app::{App, ConfigSection, InputMode, Page, RuleEditor, RuleField};
use super::render::draw;

// -- App loop ------------------------------------------------------------------

pub(super) async fn run_app(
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

                        // Quit (always active unless editing)
                        if key.code == KeyCode::Char('c')
                            && key.modifiers.contains(KeyModifiers::CONTROL)
                            && app.input_mode == InputMode::Normal
                        {
                            return Ok(());
                        }

                        handle_key(&mut app, key.code, key.modifiers);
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

// -- Key handling --------------------------------------------------------------

fn handle_key(app: &mut App, code: KeyCode, _modifiers: KeyModifiers) {
    // If we're in editing mode, route to the editor handler.
    if let InputMode::Editing(field) = app.input_mode {
        handle_editing_key(app, code, field);
        return;
    }

    match app.page {
        Page::Dashboard => handle_dashboard_key(app, code),
        Page::Config => handle_config_key(app, code),
        Page::Logs => handle_logs_key(app, code),
    }
}

fn handle_dashboard_key(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Tab => app.next_page(),
        KeyCode::Char('1') => app.log_level = Level::ERROR,
        KeyCode::Char('2') => app.log_level = Level::WARN,
        KeyCode::Char('3') => app.log_level = Level::INFO,
        KeyCode::Char('4') => app.log_level = Level::DEBUG,
        _ => {}
    }
}

fn handle_logs_key(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Tab => app.next_page(),
        KeyCode::Up | KeyCode::Char('k') => app.scroll_up(),
        KeyCode::Down | KeyCode::Char('j') => app.scroll_down(),
        KeyCode::End => app.auto_scroll = true,
        KeyCode::Char('1') => app.log_level = Level::ERROR,
        KeyCode::Char('2') => app.log_level = Level::WARN,
        KeyCode::Char('3') => app.log_level = Level::INFO,
        KeyCode::Char('4') => app.log_level = Level::DEBUG,
        _ => {}
    }
}

fn handle_config_key(app: &mut App, code: KeyCode) {
    match code {
        // Page switching — only Tab, not number keys (those conflict with editing)
        KeyCode::Tab => app.next_page(),

        // Section switching
        KeyCode::BackTab => {
            app.config_section = app.config_section.next();
        }

        // Navigation within section
        KeyCode::Up | KeyCode::Char('k') => match app.config_section {
            ConfigSection::DefaultServer => {
                app.server_cursor = app.server_cursor.saturating_sub(1);
            }
            ConfigSection::ManualRules => {
                app.rule_cursor = app.rule_cursor.saturating_sub(1);
            }
        },
        KeyCode::Down | KeyCode::Char('j') => match app.config_section {
            ConfigSection::DefaultServer => {
                let count = app.registry.list_servers_full().len();
                if count > 0 {
                    app.server_cursor = (app.server_cursor + 1).min(count - 1);
                }
            }
            ConfigSection::ManualRules => {
                let count = app.routing_store.manual_snapshot().len();
                if count > 0 {
                    app.rule_cursor = (app.rule_cursor + 1).min(count - 1);
                }
            }
        },

        // Actions
        KeyCode::Enter => match app.config_section {
            ConfigSection::DefaultServer => app.apply_default_server(),
            ConfigSection::ManualRules => {
                // Edit existing rule — load into editor
                let rules = app.routing_store.manual_snapshot();
                if let Some(r) = rules.get(app.rule_cursor) {
                    app.rule_editor = Some(RuleEditor {
                        steam_id: r.steam_id_64.clone(),
                        target_server: r.target_server_id.clone(),
                        priority: r.priority.to_string(),
                        ttl: r.ttl_seconds.to_string(),
                        field: RuleField::SteamId,
                    });
                    app.input_mode = InputMode::Editing(RuleField::SteamId);
                }
            }
        },

        KeyCode::Char('a') if app.config_section == ConfigSection::ManualRules => {
            app.rule_editor = Some(RuleEditor::new());
            app.input_mode = InputMode::Editing(RuleField::SteamId);
        }

        KeyCode::Char('d') | KeyCode::Delete
            if app.config_section == ConfigSection::ManualRules =>
        {
            app.delete_manual_rule();
        }

        _ => {}
    }
}

fn handle_editing_key(app: &mut App, code: KeyCode, field: RuleField) {
    match code {
        KeyCode::Esc => {
            app.rule_editor = None;
            app.input_mode = InputMode::Normal;
        }
        KeyCode::Enter => {
            app.submit_rule_editor();
        }
        KeyCode::Tab => {
            // Cycle to next field
            if let Some(ref mut editor) = app.rule_editor {
                let next = field.next();
                editor.field = next;
                app.input_mode = InputMode::Editing(next);
            }
        }
        KeyCode::BackTab => {
            if let Some(ref mut editor) = app.rule_editor {
                let prev = field.prev();
                editor.field = prev;
                app.input_mode = InputMode::Editing(prev);
            }
        }
        KeyCode::Backspace => {
            if let Some(ref mut editor) = app.rule_editor {
                editor.active_value_mut().pop();
            }
        }
        KeyCode::Char(c) => {
            if let Some(ref mut editor) = app.rule_editor {
                editor.active_value_mut().push(c);
            }
        }
        _ => {}
    }
}
