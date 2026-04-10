use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph},
    Frame,
};

use crate::tui::app::{App, InputMode, RuleField};

pub(super) fn draw_rule_editor_popup(frame: &mut Frame, app: &App) {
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
