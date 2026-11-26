use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

use crossterm::event::{MouseEvent, MouseEventKind};
use ctrlaltdisplay_core::{MonitorControlType, CTRL_ID_INFORMATION, CTRL_ID_RESTORE_DEFAULTS};

use crate::app::{AppState, FocusPane};

const BUILD_DATE: &str = env!("BUILD_DATE");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    None,
    Focus(FocusPane),
    SelectMonitor(usize),
    SelectControl(usize),
    SelectRadio(usize),
    SetBar(u32),
    Apply,
    Refresh,
    Revert,
    Quit,
    ScrollMonitorUp,
    ScrollMonitorDown,
    ScrollSettingUp,
    ScrollSettingDown,
}

fn rect_contains(rect: Rect, x: u16, y: u16) -> bool {
    x >= rect.x
        && x < rect.x.saturating_add(rect.width)
        && y >= rect.y
        && y < rect.y.saturating_add(rect.height)
}

fn list_offset(selected: usize, item_count: usize, visible_rows: usize) -> usize {
    let selected = selected.min(item_count.saturating_sub(1));
    selected
        .saturating_sub(visible_rows.saturating_sub(1))
        .min(item_count.saturating_sub(visible_rows))
}

fn list_index_at_row(
    selected: usize,
    item_count: usize,
    list_area: Rect,
    row: u16,
) -> Option<usize> {
    let row_offset = row.checked_sub(list_area.y)? as usize;
    let offset = list_offset(selected, item_count, list_area.height as usize);
    let index = offset + row_offset;
    (index < item_count).then_some(index)
}

pub fn mouse_action(area: Rect, app: &AppState, mouse: MouseEvent) -> MouseAction {
    if area.width < 66 || area.height < 22 {
        return MouseAction::None;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(20),
            Constraint::Length(1),
        ])
        .split(area);
    if rect_contains(rows[2], mouse.column, mouse.row) {
        if !matches!(mouse.kind, MouseEventKind::Down(_)) {
            return MouseAction::None;
        }
        let mut x = rows[0].x;
        let refresh_end = x + "Refresh [R] ".len() as u16;
        if mouse.column >= x && mouse.column < refresh_end {
            return MouseAction::Refresh;
        }
        x = refresh_end;
        let revert_end = x + "Revert [V] ".len() as u16;
        if mouse.column >= x && mouse.column < revert_end {
            return MouseAction::Revert;
        }
        x = revert_end;
        let quit_end = x + "Exit [Q] ".len() as u16;
        if mouse.column >= x && mouse.column < quit_end {
            return MouseAction::Quit;
        }
        return MouseAction::None;
    }

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(22),
            Constraint::Min(22),
            Constraint::Min(22),
        ])
        .split(rows[1]);

    if matches!(mouse.kind, MouseEventKind::ScrollUp) {
        if rect_contains(cols[0], mouse.column, mouse.row) {
            return MouseAction::ScrollMonitorUp;
        }
        if rect_contains(cols[1], mouse.column, mouse.row) {
            let inner = Rect {
                x: cols[1].x + 1,
                y: cols[1].y + 1,
                width: cols[1].width.saturating_sub(2),
                height: cols[1].height.saturating_sub(2),
            };
            if rect_contains(inner, mouse.column, mouse.row) {
                if let Some(index) = list_index_at_row(
                    app.selected_control,
                    app.controls.len(),
                    inner,
                    mouse.row,
                ) {
                    return MouseAction::SelectControl(index);
                }
            }
            return MouseAction::Focus(FocusPane::ControlList);
        }
        if rect_contains(cols[2], mouse.column, mouse.row) {
            return MouseAction::ScrollSettingUp;
        }
        return MouseAction::None;
    }

    if matches!(mouse.kind, MouseEventKind::ScrollDown) {
        if rect_contains(cols[0], mouse.column, mouse.row) {
            return MouseAction::ScrollMonitorDown;
        }
        if rect_contains(cols[1], mouse.column, mouse.row) {
            let inner = Rect {
                x: cols[1].x + 1,
                y: cols[1].y + 1,
                width: cols[1].width.saturating_sub(2),
                height: cols[1].height.saturating_sub(2),
            };
            if rect_contains(inner, mouse.column, mouse.row) {
                if let Some(index) = list_index_at_row(
                    app.selected_control,
                    app.controls.len(),
                    inner,
                    mouse.row,
                ) {
                    return MouseAction::SelectControl(index);
                }
            }
            return MouseAction::Focus(FocusPane::ControlList);
        }
        if rect_contains(cols[2], mouse.column, mouse.row) {
            return MouseAction::ScrollSettingDown;
        }
        return MouseAction::None;
    }

    if !matches!(
        mouse.kind,
        MouseEventKind::Down(_) | MouseEventKind::Drag(_)
    ) {
        return MouseAction::None;
    }

    if rect_contains(cols[0], mouse.column, mouse.row) {
        let inner = Rect {
            x: cols[0].x + 1,
            y: cols[0].y + 1,
            width: cols[0].width.saturating_sub(2),
            height: cols[0].height.saturating_sub(2),
        };
        if matches!(mouse.kind, MouseEventKind::Down(_))
            && rect_contains(inner, mouse.column, mouse.row)
        {
            let index = ((mouse.row - inner.y) / 2) as usize;
            if index < app.monitors.len() {
                return MouseAction::SelectMonitor(index);
            }
        }
        return MouseAction::Focus(FocusPane::MonitorList);
    }

    if rect_contains(cols[1], mouse.column, mouse.row) {
        let inner = Rect {
            x: cols[1].x + 1,
            y: cols[1].y + 1,
            width: cols[1].width.saturating_sub(2),
            height: cols[1].height.saturating_sub(2),
        };
        if matches!(mouse.kind, MouseEventKind::Down(_))
            && rect_contains(inner, mouse.column, mouse.row)
        {
            if let Some(index) = list_index_at_row(
                app.selected_control,
                app.controls.len(),
                inner,
                mouse.row,
            ) {
                return MouseAction::SelectControl(index);
            }
        }
        return MouseAction::Focus(FocusPane::ControlList);
    }

    if rect_contains(cols[2], mouse.column, mouse.row) {
        let outer = cols[2];
        let inner = Rect {
            x: outer.x + 1,
            y: outer.y + 1,
            width: outer.width.saturating_sub(2),
            height: outer.height.saturating_sub(2),
        };
        let setting_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(8),
                Constraint::Length(5),
                Constraint::Length(3),
            ])
            .split(inner);

        if rect_contains(setting_rows[3], mouse.column, mouse.row) {
            return MouseAction::Apply;
        }

        if let Some(ctrl) = app.current_control() {
            match &ctrl.control {
                Some(MonitorControlType::Bar(bar)) => {
                    let bar_cols = Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([Constraint::Length(7), Constraint::Min(13)])
                        .split(setting_rows[1]);
                    if rect_contains(bar_cols[0], mouse.column, mouse.row) {
                        let inner_y = bar_cols[0].y + 1;
                        let inner_height = bar_cols[0].height.saturating_sub(2);
                        if inner_height > 0 {
                            let offset = mouse.row.saturating_sub(inner_y).min(inner_height - 1);
                            let ratio = 1.0 - (offset as f64 / inner_height as f64);
                            let value =
                                bar.min as f64 + ratio * (bar.max.saturating_sub(bar.min) as f64);
                            return MouseAction::SetBar(
                                value.round().clamp(bar.min as f64, bar.max as f64) as u32,
                            );
                        }
                    }
                }
                Some(MonitorControlType::Radio(radio)) => {
                    let radio_inner = Rect {
                        x: setting_rows[1].x + 1,
                        y: setting_rows[1].y + 1,
                        width: setting_rows[1].width.saturating_sub(2),
                        height: setting_rows[1].height.saturating_sub(2),
                    };
                    if matches!(mouse.kind, MouseEventKind::Down(_))
                        && rect_contains(radio_inner, mouse.column, mouse.row)
                    {
                        if let Some(index) = list_index_at_row(
                            app.radio_cursor,
                            radio.radio_control_options.len(),
                            radio_inner,
                            mouse.row,
                        ) {
                            return MouseAction::SelectRadio(index);
                        }
                    }
                }
                None => {}
            }
        }
        return MouseAction::Focus(FocusPane::ControlSetting);
    }

    MouseAction::None
}

pub fn render(frame: &mut Frame, app: &AppState) {
    let area = frame.area();
    if area.width < 66 || area.height < 22 {
        let msg = Paragraph::new(format!(
            "Terminal too small ({}x{}). Minimum required: 66x22.",
            area.width, area.height
        ))
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("CtrlAltDisplay"),
        );
        frame.render_widget(msg, area);
        return;
    }

    // Three-row outer layout: header, content, footer
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(20),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, rows[0], app);
    render_footer(frame, rows[2], app);

    // Row 2: 3 columns, each minimum 22 characters wide
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(22),
            Constraint::Min(22),
            Constraint::Min(22),
        ])
        .split(rows[1]);

    render_monitor_list(frame, cols[0], app);
    render_control_list(frame, cols[1], app);
    render_control_setting(frame, cols[2], app);
}

fn render_header(frame: &mut Frame, area: Rect, app: &AppState) {
    let busy_tag = if app.busy { " [Working...]" } else { "" };
    let line = Line::from(vec![
        Span::styled(
            " CtrlAltDisplay ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" Build: {BUILD_DATE}{busy_tag}  "),
            Style::default().fg(Color::White).bg(Color::DarkGray),
        ),
        Span::styled(
            format!(" | {}", app.status_msg),
            Style::default().fg(Color::Gray).bg(Color::DarkGray),
        ),
    ]);
    let bar = Paragraph::new(line).style(Style::default().bg(Color::DarkGray));
    frame.render_widget(bar, area);
}

fn render_footer(frame: &mut Frame, area: Rect, app: &AppState) {
    let revert_style = if app.can_revert() {
        Style::default()
            .fg(Color::Yellow)
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray).bg(Color::DarkGray)
    };
    let line = Line::from(vec![
        Span::styled(
            "Refresh [R] ",
            Style::default().fg(Color::Yellow).bg(Color::DarkGray),
        ),
        Span::styled("Revert [V] ", revert_style),
        Span::styled(
            "Exit [Q] ",
            Style::default().fg(Color::Yellow).bg(Color::DarkGray),
        ),
    ]);
    let bar = Paragraph::new(line).style(Style::default().bg(Color::DarkGray));
    frame.render_widget(bar, area);
}

fn pane_border_style(active: bool) -> Style {
    if active {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

fn render_monitor_list(frame: &mut Frame, area: Rect, app: &AppState) {
    let active = app.focus == FocusPane::MonitorList;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(pane_border_style(active))
        .title("Monitors");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let items: Vec<ListItem> = app
        .monitors
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let marker = if i == app.selected_monitor {
                "▸ "
            } else {
                "  "
            };
            let lines = vec![
                Line::from(Span::styled(
                    format!("{marker}{}", m.name),
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    format!("  {}", m.pnp_id),
                    Style::default().fg(Color::Gray),
                )),
            ];
            ListItem::new(lines)
        })
        .collect();

    let mut state = ListState::default();
    if !app.monitors.is_empty() {
        state.select(Some(app.selected_monitor));
    }

    let list = List::new(items).highlight_style(Style::default().bg(Color::Blue).fg(Color::White));
    frame.render_stateful_widget(list, inner, &mut state);
}

fn render_control_list(frame: &mut Frame, area: Rect, app: &AppState) {
    let active = app.focus == FocusPane::ControlList;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(pane_border_style(active))
        .title("Controls");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let items: Vec<ListItem> = app
        .controls
        .iter()
        .map(|c| {
            let mod_flag = if c.modified { " *" } else { "" };
            ListItem::new(format!("{}{mod_flag}", c.name))
        })
        .collect();

    let mut state = ListState::default();
    if !app.controls.is_empty() {
        state.select(Some(app.selected_control));
    }
    *state.offset_mut() =
        list_offset(app.selected_control, app.controls.len(), inner.height as usize);

    let list = List::new(items).highlight_style(
        Style::default()
            .bg(Color::Blue)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    );
    frame.render_stateful_widget(list, inner, &mut state);
}

fn render_control_setting(frame: &mut Frame, area: Rect, app: &AppState) {
    let active = app.focus == FocusPane::ControlSetting;
    let outer = Block::default()
        .borders(Borders::ALL)
        .border_style(pane_border_style(active))
        .title("Setting");
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    // Separated into 4 rows:
    // Row 1: Name of Control
    // Row 2: Control itself (Bar or Radio)
    // Row 3: Control description
    // Row 4: Apply button
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(5),
            Constraint::Length(3),
        ])
        .split(inner);

    let Some(ctrl) = app.current_control() else {
        frame.render_widget(Paragraph::new("No control selected."), rows[1]);
        return;
    };

    // Row 1: Control Name
    let mod_badge = if ctrl.modified { " [Modified]" } else { "" };
    let mut title_spans = vec![
        Span::styled(
            &ctrl.name,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(mod_badge, Style::default().fg(Color::Yellow)),
    ];
    if app.debug && ctrl.control.is_some() && ctrl.id < CTRL_ID_INFORMATION {
        title_spans.push(Span::styled(
            format!(" [VCP {:#04x}]", ctrl.id),
            Style::default().fg(Color::Gray),
        ));
    }
    let title = Paragraph::new(Line::from(title_spans));
    frame.render_widget(title, rows[0]);

    // Row 2: Control Widget
    match &ctrl.control {
        None => {
            let info_text = if let Some(m) = app.current_monitor() {
                format!(
                    "Model:  {}\nMfr:    {}\nPnP:    {}\nGDI:    {}\nSerial: {}\n",
                    m.name,
                    m.manufacturer,
                    m.pnp_id,
                    m.gdi_device_name,
                    m.serial_number.as_deref().unwrap_or("Unknown"),
                )
            } else {
                "Read-only monitor information.".to_string()
            };
            let info = Paragraph::new(info_text).wrap(Wrap { trim: true });
            frame.render_widget(info, rows[1]);
        }
        Some(MonitorControlType::Bar(bar)) => {
            let bar_cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(7), Constraint::Min(13)])
                .split(rows[1]);

            let bar_block = Block::default().borders(Borders::ALL);
            let bar_inner = bar_block.inner(bar_cols[0]);
            frame.render_widget(bar_block, bar_cols[0]);

            let span = (bar.max.saturating_sub(bar.min)).max(1) as f64;
            let ratio = ((ctrl.val.saturating_sub(bar.min)) as f64 / span).clamp(0.0, 1.0);
            let bar_lines =
                vertical_bar_lines(ratio, bar_inner.width as usize, bar_inner.height as usize);
            frame.render_widget(Paragraph::new(bar_lines), bar_inner);

            let info_rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(1),
                    Constraint::Min(4),
                    Constraint::Length(1),
                ])
                .split(bar_cols[1]);

            frame.render_widget(
                Paragraph::new(format!(" Max: {}", bar.max))
                    .style(Style::default().fg(Color::Gray)),
                info_rows[0],
            );
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(Span::styled(
                        format!(" Val: {}", ctrl.val),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    )),
                    Line::from(""),
                    Line::from(" Up/Down"),
                    Line::from(" PgUp/PgDn"),
                ])
                .wrap(Wrap { trim: false }),
                info_rows[1],
            );
            frame.render_widget(
                Paragraph::new(format!(" Min: {}", bar.min))
                    .style(Style::default().fg(Color::Gray)),
                info_rows[2],
            );
        }
        Some(MonitorControlType::Radio(radio)) => {
            let items: Vec<ListItem> = radio
                .radio_control_options
                .iter()
                .map(|opt| {
                    let label = if app.debug {
                        format!("{} ({})", opt.name, opt.id)
                    } else {
                        opt.name.clone()
                    };
                    let style = if opt.id == ctrl.old_val {
                        Style::default().add_modifier(Modifier::BOLD)
                    } else {
                        Style::default()
                    };
                    ListItem::new(Line::from(Span::styled(label, style)))
                })
                .collect();
            let mut state = ListState::default();
            if !radio.radio_control_options.is_empty() {
                state.select(Some(app.radio_cursor));
            }
            *state.offset_mut() = list_offset(
                app.radio_cursor,
                radio.radio_control_options.len(),
                rows[1].height.saturating_sub(2) as usize,
            );
            let list = List::new(items)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title("Options (Up/Down)"),
                )
                .highlight_style(Style::default().bg(Color::Blue).fg(Color::White));
            frame.render_stateful_widget(list, rows[1], &mut state);
        }
    }

    // Row 3: Control Description
    let desc_text = match &ctrl.control {
        None => ctrl.desc.clone(),
        Some(MonitorControlType::Radio(radio)) => {
            let custom = if radio.radio_control_options.iter().any(|o| o.id == ctrl.val) {
                String::new()
            } else {
                format!(" | Current: {}", ctrl.val)
            };
            let debug_str = if app.debug {
                format!("\nOld Value: {}{custom}", ctrl.old_val)
            } else {
                String::new()
            };
            format!("{}{}", ctrl.desc, debug_str)
        }
        Some(MonitorControlType::Bar(_)) => {
            let debug_str = if app.debug {
                format!("\nOld Value: {}", ctrl.old_val)
            } else {
                String::new()
            };
            format!("{}{}", ctrl.desc, debug_str)
        }
    };
    let desc = Paragraph::new(desc_text)
        .block(Block::default())
        .wrap(Wrap { trim: true });
    frame.render_widget(desc, rows[2]);

    // Row 4: Apply button
    let apply_style = if ctrl.modified || ctrl.id == CTRL_ID_RESTORE_DEFAULTS {
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let apply_label = if rows[3].width >= 15 {
        "Apply [Enter]"
    } else {
        "Apply [↵]"
    };

    let apply_btn = Paragraph::new(apply_label)
        .alignment(Alignment::Center)
        .style(apply_style)
        .block(Block::default().borders(Borders::ALL));

    frame.render_widget(apply_btn, rows[3]);
}

const BAR_LEVELS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

fn vertical_bar_lines(ratio: f64, width: usize, height: usize) -> Vec<Line<'static>> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let total_eighths = (ratio.clamp(0.0, 1.0) * (height * 8) as f64).round() as usize;
    let style = Style::default().fg(Color::Cyan).bg(Color::DarkGray);
    (0..height)
        .map(|row_from_top| {
            let row_from_bottom = height - 1 - row_from_top;
            let eighths = total_eighths.saturating_sub(row_from_bottom * 8).min(8);
            let text = String::from(BAR_LEVELS[eighths]).repeat(width);
            Line::from(Span::styled(text, style))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyModifiers, MouseButton};

    fn bottom_mouse(column: u16) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row: 21,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn footer_buttons_map_to_mouse_actions() {
        let app = AppState::new();
        let area = Rect::new(0, 0, 66, 22);

        assert_eq!(
            mouse_action(area, &app, bottom_mouse(2)),
            MouseAction::Refresh
        );
        assert_eq!(
            mouse_action(area, &app, bottom_mouse(16)),
            MouseAction::Revert
        );
        assert_eq!(
            mouse_action(area, &app, bottom_mouse(28)),
            MouseAction::Quit
        );
    }

    #[test]
    fn mouse_click_selects_radio_option_at_scrolled_list_row() {
        let mut app = AppState::new();
        let options = (0..12)
            .map(|id| ctrlaltdisplay_core::RadioControlOption {
                name: format!("Resolution {id}"),
                id,
            })
            .collect();
        app.controls.push(ctrlaltdisplay_core::MonitorControl {
            name: "Resolution".into(),
            desc: String::new(),
            id: ctrlaltdisplay_core::CTRL_ID_RESOLUTION,
            old_val: 11,
            val: 11,
            modified: false,
            control: Some(MonitorControlType::Radio(
                ctrlaltdisplay_core::MonitorControlRadio {
                    radio_control_options: options,
                },
            )),
        });
        app.radio_cursor = 11;
        let area = Rect::new(0, 0, 66, 22);
        let mouse = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 46,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };

        assert_eq!(mouse_action(area, &app, mouse), MouseAction::SelectRadio(6));
    }

    #[test]
    fn mouse_move_does_not_select_control() {
        let mut app = AppState::new();
        app.controls.push(ctrlaltdisplay_core::MonitorControl {
            name: "Brightness".into(),
            desc: "Luminance".into(),
            id: 0x10,
            old_val: 50,
            val: 50,
            modified: false,
            control: None,
        });
        let area = Rect::new(0, 0, 66, 22);
        let mouse = MouseEvent {
            kind: MouseEventKind::Moved,
            column: 24,
            row: 2,
            modifiers: KeyModifiers::NONE,
        };

        assert_eq!(mouse_action(area, &app, mouse), MouseAction::None);
    }

    #[test]
    fn mouse_wheel_selects_control_under_pointer() {
        let mut app = AppState::new();
        app.controls.push(ctrlaltdisplay_core::MonitorControl {
            name: "Brightness".into(),
            desc: "Luminance".into(),
            id: 0x10,
            old_val: 50,
            val: 50,
            modified: false,
            control: None,
        });
        app.controls.push(ctrlaltdisplay_core::MonitorControl {
            name: "Contrast".into(),
            desc: "Contrast level".into(),
            id: 0x12,
            old_val: 50,
            val: 50,
            modified: false,
            control: None,
        });
        let area = Rect::new(0, 0, 66, 22);
        let mouse = MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 24,
            row: 3,
            modifiers: KeyModifiers::NONE,
        };

        assert_eq!(
            mouse_action(area, &app, mouse),
            MouseAction::SelectControl(1)
        );
    }

    #[test]
    fn mouse_click_selects_control_at_scrolled_list_row() {
        let mut app = AppState::new();
        for id in 0..25 {
            app.controls.push(ctrlaltdisplay_core::MonitorControl {
                name: format!("Control {id}"),
                desc: String::new(),
                id,
                old_val: 0,
                val: 0,
                modified: false,
                control: None,
            });
        }
        app.selected_control = 24;
        let area = Rect::new(0, 0, 66, 22);
        let mouse = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 24,
            row: 2,
            modifiers: KeyModifiers::NONE,
        };

        assert_eq!(
            mouse_action(area, &app, mouse),
            MouseAction::SelectControl(7)
        );
    }

    #[test]
    fn vertical_bar_fills_from_bottom_to_top() {
        let empty = vertical_bar_lines(0.0, 3, 4);
        assert_eq!(empty.len(), 4);
        assert!(empty.iter().all(|l| l.to_string() == "   "));

        let half = vertical_bar_lines(0.5, 3, 4);
        assert_eq!(half[0].to_string(), "   ");
        assert_eq!(half[1].to_string(), "   ");
        assert_eq!(half[2].to_string(), "███");
        assert_eq!(half[3].to_string(), "███");

        let partial = vertical_bar_lines(0.25, 2, 2);
        assert_eq!(partial[0].to_string(), "  ");
        assert_eq!(partial[1].to_string(), "▄▄");

        let full = vertical_bar_lines(1.0, 2, 3);
        assert!(full.iter().all(|l| l.to_string() == "██"));
    }
}
