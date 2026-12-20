use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Cell, Clear, Paragraph, Row, Table, Wrap},
};
use ratatui_image::{Resize, StatefulImage};

use crate::config::AppStatus;

use super::app::{App, Screen, StatusKind, TextInput};

pub fn render(frame: &mut Frame, app: &mut App<'_>) {
    let vertical = Layout::vertical([
        Constraint::Length(3),
        Constraint::Fill(1),
        Constraint::Length(2),
    ]);
    let [header_area, main_area, footer_area] = frame.area().layout(&vertical);

    render_header(frame, header_area, app);

    match app.screen {
        Screen::Main => render_main(frame, main_area, app),
        Screen::Add => render_add(frame, main_area, app),
        Screen::Edit => render_edit(frame, main_area, app),
        Screen::Settings => render_settings(frame, main_area, app),
    }

    render_footer(frame, footer_area, app);

    if let Some(target) = &app.confirm_delete {
        render_confirm_delete(frame, frame.area(), target);
    }
}

fn render_header(frame: &mut Frame, area: Rect, app: &App<'_>) {
    let total = app.sorted_apps.len();
    let enabled = app
        .config
        .apps
        .values()
        .filter(|a| a.status == AppStatus::Enabled)
        .count();
    let browser = app.config.settings.browser.as_deref().unwrap_or("custom");

    let screen_label = match app.screen {
        Screen::Main => "Apps",
        Screen::Add => "Add App",
        Screen::Edit => "Edit App",
        Screen::Settings => "Settings",
    };

    let line = Line::from(vec![
        Span::styled(
            " wam ",
            Style::default().fg(Color::Black).bg(Color::Cyan).bold(),
        ),
        Span::raw("  "),
        Span::styled(screen_label, Style::default().bold()),
        Span::raw("   "),
        Span::styled(
            format!("{total} apps ({enabled} enabled)"),
            Style::default().fg(Color::Gray),
        ),
        Span::raw("   "),
        Span::styled(
            format!("browser: {browser}"),
            Style::default().fg(Color::DarkGray),
        ),
    ]);

    let block = Block::bordered();
    frame.render_widget(Paragraph::new(line).block(block), area);
}

fn render_main(frame: &mut Frame, area: Rect, app: &mut App<'_>) {
    if app.sorted_apps.is_empty() {
        let block = Block::bordered().title(" Web Apps ");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let empty_msg = Paragraph::new(
            "No web apps configured yet.\n\nPress 'a' to add your first web app, or 's' to open Settings.",
        )
        .style(Style::default().fg(Color::DarkGray))
        .centered();
        let centered = centered_rect(60, 4, inner);
        frame.render_widget(empty_msg, centered);
        return;
    }

    let (table_area, preview_area) = if area.width >= 64 {
        let chunks = Layout::horizontal([Constraint::Fill(1), Constraint::Length(34)]).spacing(1);
        let [left, right] = area.layout(&chunks);
        (left, Some(right))
    } else {
        (area, None)
    };

    let block = Block::bordered().title(" Web Apps ");
    let header = Row::new(vec!["Status", "Name", "URL"])
        .style(Style::default().fg(Color::Cyan).bold())
        .bottom_margin(1);

    let rows = app.sorted_apps.iter().map(|name| {
        let cfg = &app.config.apps[name];
        let (status_text, status_style) = match cfg.status {
            AppStatus::Enabled => ("[x] enabled", Style::default().fg(Color::Green)),
            AppStatus::Disabled => ("[ ] disabled", Style::default().fg(Color::DarkGray)),
        };

        Row::new(vec![
            Cell::from(status_text).style(status_style),
            Cell::from(name.as_str()).style(Style::default().bold()),
            Cell::from(cfg.url.as_str()),
        ])
    });

    let widths = [
        Constraint::Length(14),
        Constraint::Percentage(28),
        Constraint::Fill(1),
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(block)
        .row_highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    frame.render_stateful_widget(table, table_area, &mut app.table_state);

    if let Some(preview_rect) = preview_area {
        render_preview_panel(frame, preview_rect, app);
    }
}

fn render_preview_panel(frame: &mut Frame, area: Rect, app: &mut App<'_>) {
    let block = Block::bordered().title(" Preview ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let layout = Layout::vertical([Constraint::Fill(1), Constraint::Length(5)]).spacing(1);
    let [icon_area, info_area] = inner.layout(&layout);

    if let Some(preview) = &mut app.preview_cache {
        if let Some(protocol) = &mut preview.state {
            let image = StatefulImage::default().resize(Resize::Scale(None));
            frame.render_stateful_widget(image, icon_area, protocol);
        } else if let Some(err) = &preview.error {
            let msg = Paragraph::new(err.as_str())
                .style(Style::default().fg(Color::DarkGray))
                .centered()
                .wrap(Wrap { trim: true });
            frame.render_widget(msg, centered_rect(28, 3, icon_area));
        }
    }

    if let Some(name) = app.selected_app_name()
        && let Some(cfg) = app.config.apps.get(name)
    {
        let (status_label, status_color) = match cfg.status {
            AppStatus::Enabled => ("Enabled", Color::Green),
            AppStatus::Disabled => ("Disabled", Color::DarkGray),
        };
        let lines = vec![
            Line::from(vec![
                Span::styled("URL:    ", Style::default().fg(Color::DarkGray)),
                Span::raw(cfg.url.as_str()),
            ]),
            Line::from(vec![
                Span::styled("Name:   ", Style::default().fg(Color::DarkGray)),
                Span::styled(name, Style::default().bold()),
            ]),
            Line::from(vec![
                Span::styled("Status: ", Style::default().fg(Color::DarkGray)),
                Span::styled(status_label, Style::default().fg(status_color)),
            ]),
        ];
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), info_area);
    }
}

fn render_add(frame: &mut Frame, area: Rect, app: &App<'_>) {
    let form_area = centered_rect(72, 13, area);
    let block = Block::bordered()
        .title(" Add Web App ")
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(form_area);
    frame.render_widget(block, form_area);

    let layout = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(2),
        Constraint::Fill(1),
    ])
    .spacing(1);
    let [name_area, url_area, error_area, _] = inner.layout(&layout);

    render_text_input(
        frame,
        name_area,
        "Name",
        &app.add_form.name,
        app.add_form.focused_field == 0,
    );
    render_text_input(
        frame,
        url_area,
        "URL",
        &app.add_form.url,
        app.add_form.focused_field == 1,
    );

    if let Some(err) = &app.add_form.error {
        let err_widget = Paragraph::new(err.as_str())
            .style(Style::default().fg(Color::Red).bold())
            .wrap(Wrap { trim: true });
        frame.render_widget(err_widget, error_area);
    }
}

fn render_edit(frame: &mut Frame, area: Rect, app: &App<'_>) {
    let form_area = centered_rect(72, 17, area);
    let title = format!(" Edit Web App: {} ", app.edit_form.original_name);
    let block = Block::bordered()
        .title(title)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(form_area);
    frame.render_widget(block, form_area);

    let layout = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(2),
        Constraint::Fill(1),
    ])
    .spacing(1);
    let [name_area, url_area, status_area, error_area, _] = inner.layout(&layout);

    render_text_input(
        frame,
        name_area,
        "Name",
        &app.edit_form.name,
        app.edit_form.focused_field == 0,
    );
    render_text_input(
        frame,
        url_area,
        "URL",
        &app.edit_form.url,
        app.edit_form.focused_field == 1,
    );

    let status_focused = app.edit_form.focused_field == 2;
    let status_border = if status_focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let (status_label, status_color) = match app.edit_form.status {
        AppStatus::Enabled => ("[x] Enabled  (Space / ← / → to toggle)", Color::Green),
        AppStatus::Disabled => ("[ ] Disabled (Space / ← / → to toggle)", Color::Yellow),
    };
    let status_widget = Paragraph::new(status_label)
        .style(Style::default().fg(status_color))
        .block(
            Block::bordered()
                .title(" Status ")
                .border_style(status_border),
        );
    frame.render_widget(status_widget, status_area);

    if let Some(err) = &app.edit_form.error {
        let err_widget = Paragraph::new(err.as_str())
            .style(Style::default().fg(Color::Red).bold())
            .wrap(Wrap { trim: true });
        frame.render_widget(err_widget, error_area);
    }
}

fn render_settings(frame: &mut Frame, area: Rect, app: &App<'_>) {
    let form_area = centered_rect(80, 21, area);
    let block = Block::bordered()
        .title(" Settings ")
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(form_area);
    frame.render_widget(block, form_area);

    let layout = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(2),
        Constraint::Fill(1),
    ])
    .spacing(1);
    let [
        preset_area,
        cmd_area,
        desktop_area,
        icon_area,
        error_area,
        _,
    ] = inner.layout(&layout);

    let preset_focused = app.settings_form.focused_field == 0;
    let preset_border = if preset_focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let preset_text = format!(
        "◀  {}  ▶   (← / → / Space to cycle)",
        app.settings_form.preset_label()
    );
    let preset_widget = Paragraph::new(preset_text)
        .style(Style::default().fg(Color::Yellow))
        .block(
            Block::bordered()
                .title(" Browser Preset ")
                .border_style(preset_border),
        );
    frame.render_widget(preset_widget, preset_area);

    render_text_input(
        frame,
        cmd_area,
        "Custom Command (must include {app})",
        &app.settings_form.custom_command,
        app.settings_form.focused_field == 1,
    );
    render_text_input(
        frame,
        desktop_area,
        "Desktop File Dir",
        &app.settings_form.desktop_file_dir,
        app.settings_form.focused_field == 2,
    );
    render_text_input(
        frame,
        icon_area,
        "Icon File Dir",
        &app.settings_form.icon_file_dir,
        app.settings_form.focused_field == 3,
    );

    if let Some(err) = &app.settings_form.error {
        let err_widget = Paragraph::new(err.as_str())
            .style(Style::default().fg(Color::Red).bold())
            .wrap(Wrap { trim: true });
        frame.render_widget(err_widget, error_area);
    }
}

fn render_text_input(frame: &mut Frame, area: Rect, title: &str, input: &TextInput, focused: bool) {
    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let block = Block::bordered()
        .title(format!(" {title} "))
        .border_style(border_style);
    let inner = block.inner(area);

    let scroll_x = if inner.width > 0 {
        input.cursor.saturating_sub(inner.width as usize - 1) as u16
    } else {
        0
    };

    let paragraph = Paragraph::new(input.value.as_str())
        .scroll((0, scroll_x))
        .block(block);
    frame.render_widget(paragraph, area);

    if focused && inner.width > 0 && inner.height > 0 {
        let cursor_x = inner.x + (input.cursor as u16).saturating_sub(scroll_x);
        let max_x = inner.x + inner.width.saturating_sub(1);
        frame.set_cursor_position(Position::new(cursor_x.min(max_x), inner.y));
    }
}

fn render_confirm_delete(frame: &mut Frame, area: Rect, target: &str) {
    let popup = centered_rect(52, 7, area);
    frame.render_widget(Clear, popup);

    let block = Block::bordered()
        .title(" Confirm Deletion ")
        .border_style(Style::default().fg(Color::Red));

    let text = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("Remove "),
            Span::styled(target, Style::default().bold().fg(Color::Yellow)),
            Span::raw(" and its .desktop file?"),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("[y/Enter]", Style::default().fg(Color::Red).bold()),
            Span::raw(" Delete   "),
            Span::styled("[n/Esc]", Style::default().fg(Color::Green).bold()),
            Span::raw(" Cancel"),
        ]),
    ];

    frame.render_widget(Paragraph::new(text).centered().block(block), popup);
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App<'_>) {
    let layout = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]);
    let [status_area, help_area] = area.layout(&layout);

    if let Some(status) = &app.status {
        let style = match status.kind {
            StatusKind::Info => Style::default().fg(Color::Yellow),
            StatusKind::Success => Style::default().fg(Color::Green),
            StatusKind::Error => Style::default().fg(Color::Red).bold(),
        };
        frame.render_widget(
            Paragraph::new(status.text.as_str()).style(style),
            status_area,
        );
    }

    let help_text = match app.screen {
        Screen::Main => {
            " ↑/↓ j/k: Navigate │ a: Add │ e/Enter: Edit │ Space/t: Toggle │ d: Delete │ r: Sync │ s: Settings │ q: Quit"
        }
        Screen::Add => " Tab/↑/↓: Switch field │ Enter: Add app │ Esc: Cancel",
        Screen::Edit => " Tab/↑/↓: Switch field │ Space: Toggle status │ Enter: Save │ Esc: Cancel",
        Screen::Settings => {
            " Tab/↑/↓: Switch field │ ←/→/Space: Cycle preset │ Enter: Save │ Esc: Cancel"
        }
    };

    frame.render_widget(
        Paragraph::new(help_text).style(Style::default().fg(Color::DarkGray)),
        help_area,
    );
}

fn centered_rect(max_width: u16, height: u16, area: Rect) -> Rect {
    let [vertical] = Layout::vertical([Constraint::Length(height.min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [horizontal] = Layout::horizontal([Constraint::Length(max_width.min(area.width))])
        .flex(Flex::Center)
        .areas(vertical);
    horizontal
}
