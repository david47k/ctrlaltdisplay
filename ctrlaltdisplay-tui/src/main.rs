mod app;
mod ui;
mod worker;

use std::io;
use std::time::Duration;

use crossterm::{
    cursor::Show,
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseButton, MouseEventKind,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, layout::Rect, Terminal};

use ctrlaltdisplay_core::{MonitorControlType, CTRL_ID_RESTORE_DEFAULTS};

use crate::app::{AppState, FocusPane};
use crate::worker::{spawn_worker, WorkerCommand};

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(stdout, DisableMouseCapture, LeaveAlternateScreen, Show);
    }
}

fn main() -> io::Result<()> {
    let debug = std::env::args().any(|arg| arg == "--debug");
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(stdout, DisableMouseCapture, LeaveAlternateScreen, Show);
        default_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let _guard = TerminalGuard;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    run_app(&mut terminal, debug)
}

fn run_app(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, debug: bool) -> io::Result<()> {
    let worker = spawn_worker();
    let _ = worker.tx.send(WorkerCommand::LoadMonitors);

    let mut app = AppState::new_with_debug(debug);

    while !app.should_quit {
        while let Ok(evt) = worker.rx.try_recv() {
            if let Some(monitor_to_load) = app.handle_worker_event(evt) {
                let _ = worker.tx.send(WorkerCommand::LoadControls(monitor_to_load));
            }
        }

        terminal.draw(|f| ui::render(f, &app))?;

        if event::poll(Duration::from_millis(33))? {
            match event::read()? {
                Event::Key(key) => {
                    if key.kind == KeyEventKind::Release {
                        continue;
                    }
                    let is_press = key.kind == KeyEventKind::Press;
                    let step = if key.modifiers.contains(KeyModifiers::SHIFT) {
                        10
                    } else {
                        1
                    };
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Char('Q') if is_press => {
                            app.should_quit = true;
                        }
                        KeyCode::Esc if is_press => {
                            app.handle_escape();
                        }
                        KeyCode::Char('r') | KeyCode::Char('R') if is_press && !app.busy => {
                            app.busy = true;
                            app.status_msg = "Refreshing monitors...".into();
                            let _ = worker.tx.send(WorkerCommand::LoadMonitors);
                        }
                        KeyCode::Char('v') | KeyCode::Char('V') if is_press && !app.busy => {
                            if let Some((mon, items)) = app.prepare_revert() {
                                let _ = worker.tx.send(WorkerCommand::RevertControls(mon, items));
                            }
                        }
                        KeyCode::Char('a') | KeyCode::Char('A') if is_press && !app.busy => {
                            if let Some((mon, items)) = app.prepare_apply_all() {
                                app.busy = true;
                                app.status_msg = format!("Applying {} control(s)...", items.len());
                                let _ = worker.tx.send(WorkerCommand::ApplyControls(mon, items));
                            }
                        }
                        KeyCode::F(5) if is_press && !app.busy => {
                            if let (Some(mon), Some(ctrl)) = (
                                app.current_monitor().cloned(),
                                app.current_control().cloned(),
                            ) {
                                app.busy = true;
                                app.status_msg = format!("Refreshing {}...", ctrl.name);
                                let _ = worker.tx.send(WorkerCommand::RefreshControl(mon, ctrl));
                            }
                        }
                        KeyCode::Tab if is_press => app.cycle_focus_forward(),
                        KeyCode::BackTab if is_press => app.cycle_focus_backward(),
                        KeyCode::Char('z') | KeyCode::Char('Z') if is_press => {
                            app.reset_current_control();
                        }
                        KeyCode::Enter if is_press => {
                            if app.handle_enter_focus() && !app.busy {
                                if let (Some(mon), Some(ctrl)) = (
                                    app.current_monitor().cloned(),
                                    app.current_control().cloned(),
                                ) {
                                    if ctrl.modified || ctrl.id == CTRL_ID_RESTORE_DEFAULTS {
                                        app.busy = true;
                                        app.status_msg = format!("Applying {}...", ctrl.name);
                                        let _ = worker.tx.send(WorkerCommand::ApplyControl(
                                            mon,
                                            ctrl.clone(),
                                            ctrl.val,
                                        ));
                                    }
                                }
                            }
                        }
                        KeyCode::Up => match app.focus {
                            FocusPane::MonitorList => {
                                if app.selected_monitor > 0 {
                                    app.selected_monitor -= 1;
                                    app.controls.clear();
                                    app.selected_control = 0;
                                    if let Some(m) = app.current_monitor().cloned() {
                                        app.busy = true;
                                        app.status_msg = format!("Loading {}...", m.name);
                                        let _ = worker.tx.send(WorkerCommand::LoadControls(m));
                                    }
                                }
                            }
                            FocusPane::ControlList => {
                                if app.selected_control > 0 {
                                    app.selected_control -= 1;
                                    app.sync_radio_cursor();
                                }
                            }
                            FocusPane::ControlSetting => {
                                if let Some(ctrl) = app.current_control() {
                                    match &ctrl.control {
                                        Some(MonitorControlType::Radio(_)) => app.move_radio_up(),
                                        Some(MonitorControlType::Bar(_)) => app.adjust_bar(step),
                                        None => {}
                                    }
                                }
                            }
                        },
                        KeyCode::Down => match app.focus {
                            FocusPane::MonitorList => {
                                if app.selected_monitor + 1 < app.monitors.len() {
                                    app.selected_monitor += 1;
                                    app.controls.clear();
                                    app.selected_control = 0;
                                    if let Some(m) = app.current_monitor().cloned() {
                                        app.busy = true;
                                        app.status_msg = format!("Loading {}...", m.name);
                                        let _ = worker.tx.send(WorkerCommand::LoadControls(m));
                                    }
                                }
                            }
                            FocusPane::ControlList => {
                                if app.selected_control + 1 < app.controls.len() {
                                    app.selected_control += 1;
                                    app.sync_radio_cursor();
                                }
                            }
                            FocusPane::ControlSetting => {
                                if let Some(ctrl) = app.current_control() {
                                    match &ctrl.control {
                                        Some(MonitorControlType::Radio(_)) => app.move_radio_down(),
                                        Some(MonitorControlType::Bar(_)) => app.adjust_bar(-step),
                                        None => {}
                                    }
                                }
                            }
                        },
                        KeyCode::Left if is_press => app.move_focus_left(),
                        KeyCode::Right if is_press => app.move_focus_right(),
                        KeyCode::PageDown if app.focus == FocusPane::ControlSetting => {
                            app.adjust_bar(-10);
                        }
                        KeyCode::PageUp if app.focus == FocusPane::ControlSetting => {
                            app.adjust_bar(10);
                        }
                        _ => {}
                    }
                }
                Event::Mouse(mouse) => {
                    if matches!(
                        mouse.kind,
                        MouseEventKind::Down(MouseButton::Left)
                            | MouseEventKind::Drag(MouseButton::Left)
                    ) {
                        let size = terminal.size()?;
                        let area = Rect::new(0, 0, size.width, size.height);
                        let action = ui::mouse_action(area, &app, mouse);
                        match action {
                            ui::MouseAction::None => {}
                            ui::MouseAction::Focus(focus) => app.focus = focus,
                            ui::MouseAction::SelectMonitor(index) => {
                                if index < app.monitors.len() && index != app.selected_monitor {
                                    app.selected_monitor = index;
                                    app.controls.clear();
                                    app.selected_control = 0;
                                    app.focus = FocusPane::MonitorList;
                                    if let Some(m) = app.current_monitor().cloned() {
                                        app.busy = true;
                                        app.status_msg = format!("Loading {}...", m.name);
                                        let _ = worker.tx.send(WorkerCommand::LoadControls(m));
                                    }
                                } else {
                                    app.focus = FocusPane::MonitorList;
                                }
                            }
                            ui::MouseAction::SelectControl(index) => {
                                if index < app.controls.len() {
                                    app.selected_control = index;
                                    app.sync_radio_cursor();
                                    app.focus = FocusPane::ControlList;
                                }
                            }
                            ui::MouseAction::SelectRadio(index) => {
                                app.focus = FocusPane::ControlSetting;
                                app.radio_cursor = index;
                                app.select_radio_at_cursor();
                            }
                            ui::MouseAction::SetBar(value) => {
                                if let Some(ctrl) = app.current_control_mut() {
                                    ctrl.set_local_val(value);
                                }
                                app.focus = FocusPane::ControlSetting;
                            }
                            ui::MouseAction::Reset => app.reset_current_control(),
                            ui::MouseAction::Apply => {
                                if !app.busy {
                                    if let (Some(mon), Some(ctrl)) = (
                                        app.current_monitor().cloned(),
                                        app.current_control().cloned(),
                                    ) {
                                        if ctrl.modified || ctrl.id == CTRL_ID_RESTORE_DEFAULTS {
                                            app.busy = true;
                                            app.status_msg = format!("Applying {}...", ctrl.name);
                                            let _ = worker.tx.send(WorkerCommand::ApplyControl(
                                                mon,
                                                ctrl.clone(),
                                                ctrl.val,
                                            ));
                                        }
                                    }
                                }
                            }
                            ui::MouseAction::Refresh => {
                                if !app.busy {
                                    app.busy = true;
                                    app.status_msg = "Refreshing monitors...".into();
                                    let _ = worker.tx.send(WorkerCommand::LoadMonitors);
                                }
                            }
                            ui::MouseAction::Revert => {
                                if !app.busy {
                                    if let Some((mon, items)) = app.prepare_revert() {
                                        let _ = worker
                                            .tx
                                            .send(WorkerCommand::RevertControls(mon, items));
                                    }
                                }
                            }
                            ui::MouseAction::ApplyAll => {
                                if !app.busy {
                                    if let Some((mon, items)) = app.prepare_apply_all() {
                                        app.busy = true;
                                        app.status_msg =
                                            format!("Applying {} control(s)...", items.len());
                                        let _ = worker
                                            .tx
                                            .send(WorkerCommand::ApplyControls(mon, items));
                                    }
                                }
                            }
                            ui::MouseAction::Quit => app.should_quit = true,
                            _ => {}
                        }
                    } else {
                        let size = terminal.size()?;
                        let area = Rect::new(0, 0, size.width, size.height);
                        match ui::mouse_action(area, &app, mouse) {
                            ui::MouseAction::SelectControl(index) => {
                                if index < app.controls.len() {
                                    app.selected_control = index;
                                    app.sync_radio_cursor();
                                    app.focus = FocusPane::ControlList;
                                }
                            }
                            ui::MouseAction::ScrollMonitorUp => {
                                if app.selected_monitor > 0 {
                                    app.selected_monitor -= 1;
                                    app.controls.clear();
                                    app.selected_control = 0;
                                    app.focus = FocusPane::MonitorList;
                                    if let Some(m) = app.current_monitor().cloned() {
                                        app.busy = true;
                                        let _ = worker.tx.send(WorkerCommand::LoadControls(m));
                                    }
                                }
                            }
                            ui::MouseAction::ScrollMonitorDown => {
                                if app.selected_monitor + 1 < app.monitors.len() {
                                    app.selected_monitor += 1;
                                    app.controls.clear();
                                    app.selected_control = 0;
                                    app.focus = FocusPane::MonitorList;
                                    if let Some(m) = app.current_monitor().cloned() {
                                        app.busy = true;
                                        let _ = worker.tx.send(WorkerCommand::LoadControls(m));
                                    }
                                }
                            }
                            ui::MouseAction::ScrollSettingUp => {
                                app.focus = FocusPane::ControlSetting;
                                if let Some(ctrl) = app.current_control() {
                                    match &ctrl.control {
                                        Some(MonitorControlType::Radio(_)) => app.move_radio_up(),
                                        Some(MonitorControlType::Bar(_)) => app.adjust_bar(1),
                                        None => {}
                                    }
                                }
                            }
                            ui::MouseAction::ScrollSettingDown => {
                                app.focus = FocusPane::ControlSetting;
                                if let Some(ctrl) = app.current_control() {
                                    match &ctrl.control {
                                        Some(MonitorControlType::Radio(_)) => app.move_radio_down(),
                                        Some(MonitorControlType::Bar(_)) => app.adjust_bar(-1),
                                        None => {}
                                    }
                                }
                            }
                            ui::MouseAction::Focus(focus) => app.focus = focus,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    Ok(())
}
