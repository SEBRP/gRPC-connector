use std::collections::VecDeque;

use tracing::Level;

use multi_server_common::log_buffer::{LogBuffer, LogEntry};
use crate::player_registry::PlayerRegistry;
use crate::proxy_registry::ProxyRegistry;
use crate::proxy_service;
use crate::registry::Registry;
use crate::routing_store::{self, RuleSource, RoutingStore, StoredRule};

pub(crate) const MAX_LOG_LINES: usize = 2000;

// -- Pages -----------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Dashboard,
    Config,
    Logs,
}

impl Page {
    pub(crate) fn next(self) -> Self {
        match self {
            Page::Dashboard => Page::Config,
            Page::Config => Page::Logs,
            Page::Logs => Page::Dashboard,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Page::Dashboard => "Dashboard",
            Page::Config => "Config",
            Page::Logs => "Logs",
        }
    }
}

pub(crate) const ALL_PAGES: [Page; 3] = [Page::Dashboard, Page::Config, Page::Logs];

// -- Config page focus -----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfigSection {
    DefaultServer,
    ManualRules,
}

impl ConfigSection {
    pub(crate) fn next(self) -> Self {
        match self {
            ConfigSection::DefaultServer => ConfigSection::ManualRules,
            ConfigSection::ManualRules => ConfigSection::DefaultServer,
        }
    }
}

// -- Input mode ------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputMode {
    Normal,
    /// Editing a text field in the rule editor.
    Editing(RuleField),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuleField {
    SteamId,
    TargetServer,
    Priority,
    Ttl,
}

impl RuleField {
    pub(crate) fn next(self) -> Self {
        match self {
            RuleField::SteamId => RuleField::TargetServer,
            RuleField::TargetServer => RuleField::Priority,
            RuleField::Priority => RuleField::Ttl,
            RuleField::Ttl => RuleField::SteamId,
        }
    }

    pub(crate) fn prev(self) -> Self {
        match self {
            RuleField::SteamId => RuleField::Ttl,
            RuleField::TargetServer => RuleField::SteamId,
            RuleField::Priority => RuleField::TargetServer,
            RuleField::Ttl => RuleField::Priority,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            RuleField::SteamId => "SteamID64",
            RuleField::TargetServer => "Target Server",
            RuleField::Priority => "Priority",
            RuleField::Ttl => "TTL (secs)",
        }
    }
}

// -- Rule editor state -----------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct RuleEditor {
    pub(crate) steam_id: String,
    pub(crate) target_server: String,
    pub(crate) priority: String,
    pub(crate) ttl: String,
    pub(crate) field: RuleField,
}

impl RuleEditor {
    pub(crate) fn new() -> Self {
        Self {
            steam_id: String::new(),
            target_server: String::new(),
            priority: "100".into(),
            ttl: "0".into(),
            field: RuleField::SteamId,
        }
    }

    pub(crate) fn active_value_mut(&mut self) -> &mut String {
        match self.field {
            RuleField::SteamId => &mut self.steam_id,
            RuleField::TargetServer => &mut self.target_server,
            RuleField::Priority => &mut self.priority,
            RuleField::Ttl => &mut self.ttl,
        }
    }

    /// Try to build a `StoredRule` from the current field values.
    pub(crate) fn to_rule(&self) -> Option<StoredRule> {
        let steam_id = self.steam_id.trim().to_string();
        let target = self.target_server.trim().to_string();
        if steam_id.is_empty() || target.is_empty() {
            return None;
        }
        let priority: i32 = self.priority.trim().parse().unwrap_or(100);
        let ttl: i64 = self.ttl.trim().parse().unwrap_or(0);
        Some(StoredRule {
            steam_id_64: steam_id,
            target_server_id: target,
            priority,
            expires_at: routing_store::ttl_to_expiry(ttl),
            ttl_seconds: ttl,
            source: RuleSource::Manual,
        })
    }
}

// -- App state -----------------------------------------------------------------

pub(crate) struct App {
    pub(crate) registry: Registry,
    pub(crate) proxy_registry: ProxyRegistry,
    pub(crate) routing_store: RoutingStore,
    pub(crate) player_registry: PlayerRegistry,
    pub(crate) log_buffer: LogBuffer,
    pub(crate) logs: VecDeque<LogEntry>,
    pub(crate) log_level: Level,
    pub(crate) log_scroll: usize,
    pub(crate) auto_scroll: bool,

    pub(crate) page: Page,

    // Config page state
    pub(crate) config_section: ConfigSection,
    pub(crate) server_cursor: usize,
    pub(crate) rule_cursor: usize,
    pub(crate) input_mode: InputMode,
    pub(crate) rule_editor: Option<RuleEditor>,
}

impl App {
    pub(crate) fn new(
        registry: Registry,
        proxy_registry: ProxyRegistry,
        routing_store: RoutingStore,
        player_registry: PlayerRegistry,
        log_buffer: LogBuffer,
    ) -> Self {
        Self {
            registry,
            proxy_registry,
            routing_store,
            player_registry,
            log_buffer,
            logs: VecDeque::with_capacity(MAX_LOG_LINES),
            log_level: Level::INFO,
            log_scroll: 0,
            auto_scroll: true,
            page: Page::Dashboard,
            config_section: ConfigSection::DefaultServer,
            server_cursor: 0,
            rule_cursor: 0,
            input_mode: InputMode::Normal,
            rule_editor: None,
        }
    }

    pub(crate) fn tick(&mut self) {
        self.log_buffer.drain_into(&mut self.logs, MAX_LOG_LINES);
    }

    pub(crate) fn scroll_up(&mut self) {
        self.log_scroll = self.log_scroll.saturating_sub(1);
        self.auto_scroll = false;
    }

    pub(crate) fn scroll_down(&mut self) {
        self.log_scroll = self.log_scroll.saturating_add(1);
    }

    pub(crate) fn next_page(&mut self) {
        self.page = self.page.next();
        if self.page == Page::Logs {
            self.auto_scroll = true;
        }
    }

    /// Set default server to the server at `server_cursor` and broadcast.
    pub(crate) fn apply_default_server(&mut self) {
        let servers = self.registry.list_servers_full();
        if let Some(s) = servers.get(self.server_cursor) {
            if self.proxy_registry.set_default_server(s.server_id.clone()) {
                proxy_service::broadcast_full_config(
                    &self.proxy_registry,
                    &self.registry,
                    &self.routing_store,
                );
            }
        }
    }

    fn broadcast_rules(&self) {
        let snapshot = self.routing_store.snapshot();
        proxy_service::broadcast_routing_rules(&self.proxy_registry, &snapshot);
    }

    pub(crate) fn delete_manual_rule(&mut self) {
        let rules = self.routing_store.manual_snapshot();
        if let Some(r) = rules.get(self.rule_cursor) {
            let steam_id = r.steam_id_64.clone();
            if self.routing_store.remove_manual(&steam_id) {
                self.broadcast_rules();
                tracing::info!("Removed manual routing rule for {steam_id}");
            }
        }
        // Clamp cursor
        let new_len = self.routing_store.manual_snapshot().len();
        if new_len > 0 {
            self.rule_cursor = self.rule_cursor.min(new_len - 1);
        } else {
            self.rule_cursor = 0;
        }
    }

    pub(crate) fn submit_rule_editor(&mut self) {
        if let Some(editor) = self.rule_editor.take() {
            if let Some(rule) = editor.to_rule() {
                let steam_id = rule.steam_id_64.clone();
                self.routing_store.upsert_manual(rule);
                self.broadcast_rules();
                tracing::info!("Added/updated manual routing rule for {steam_id}");
            }
        }
        self.input_mode = InputMode::Normal;
    }
}
