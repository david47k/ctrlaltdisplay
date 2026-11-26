use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use ctrlaltdisplay_core::{
    get_monitor_controls, get_monitor_list, refresh_monitor_control, set_monitor_control, Monitor,
    MonitorControl, CTRL_ID_RESOLUTION, CTRL_ID_RESTORE_DEFAULTS,
};

pub enum WorkerCommand {
    LoadMonitors,
    LoadControls(Monitor),
    RefreshControl(Monitor, MonitorControl),
    ApplyControl(Monitor, MonitorControl, u32),
    ApplyControls(Monitor, Vec<(MonitorControl, u32)>),
    RevertControls(Monitor, Vec<(MonitorControl, u32)>),
}

pub enum WorkerEvent {
    MonitorsLoaded(Vec<Monitor>),
    ControlsLoaded {
        monitor_id: String,
        controls: Vec<MonitorControl>,
    },
    ControlRefreshed {
        monitor_id: String,
        control: MonitorControl,
    },
    ControlApplied {
        monitor_id: String,
        control_id: u32,
        applied_val: u32,
    },
    ControlsReverted {
        monitor_id: String,
        reverted: Vec<(u32, u32)>,
        error: Option<String>,
        reload_controls: bool,
    },
    ControlsApplied {
        monitor_id: String,
        applied: Vec<(u32, u32)>,
        error: Option<String>,
        reload_controls: bool,
    },
    Error(String),
}

pub struct WorkerHandle {
    pub tx: Sender<WorkerCommand>,
    pub rx: Receiver<WorkerEvent>,
}

pub fn spawn_worker() -> WorkerHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
    let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();

    thread::spawn(move || {
        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                WorkerCommand::LoadMonitors => match get_monitor_list() {
                    Ok(monitors) => {
                        let _ = evt_tx.send(WorkerEvent::MonitorsLoaded(monitors));
                    }
                    Err(e) => {
                        let _ = evt_tx.send(WorkerEvent::Error(e.to_string()));
                    }
                },
                WorkerCommand::LoadControls(monitor) => {
                    let monitor_id = monitor.id.clone();
                    match get_monitor_controls(&monitor) {
                        Ok(controls) => {
                            let _ = evt_tx.send(WorkerEvent::ControlsLoaded {
                                monitor_id,
                                controls,
                            });
                        }
                        Err(e) => {
                            let _ = evt_tx.send(WorkerEvent::Error(e.to_string()));
                        }
                    }
                }
                WorkerCommand::RefreshControl(monitor, control) => {
                    let monitor_id = monitor.id.clone();
                    match refresh_monitor_control(&monitor, &control) {
                        Ok(updated) => {
                            let _ = evt_tx.send(WorkerEvent::ControlRefreshed {
                                monitor_id,
                                control: updated,
                            });
                        }
                        Err(e) => {
                            let _ = evt_tx.send(WorkerEvent::Error(e.to_string()));
                        }
                    }
                }
                WorkerCommand::ApplyControl(monitor, control, val) => {
                    let monitor_id = monitor.id.clone();
                    let control_id = control.id;
                    match set_monitor_control(&monitor, &control, val) {
                        Ok(refreshed) => {
                            if control_id == CTRL_ID_RESTORE_DEFAULTS {
                                match get_monitor_controls(&monitor) {
                                    Ok(controls) => {
                                        let _ = evt_tx.send(WorkerEvent::ControlsLoaded {
                                            monitor_id,
                                            controls,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = evt_tx.send(WorkerEvent::Error(format!(
                                            "Restore Defaults was applied but controls could not be refreshed: {e}"
                                        )));
                                    }
                                }
                            } else {
                                let _ = evt_tx.send(WorkerEvent::ControlApplied {
                                    monitor_id,
                                    control_id,
                                    applied_val: refreshed.val,
                                });
                            }
                        }
                        Err(e) => {
                            let _ = evt_tx.send(WorkerEvent::Error(e.to_string()));
                        }
                    }
                }
                WorkerCommand::ApplyControls(monitor, mut items) => {
                    let monitor_id = monitor.id.clone();
                    let mut applied = Vec::new();
                    let mut first_error = None;
                    let mut reload_controls = false;
                    let mut restore_defaults_applied = false;
                    items.sort_by_key(|(control, _)| control.id != CTRL_ID_RESOLUTION);
                    for (control, val) in items {
                        let control_id = control.id;
                        match set_monitor_control(&monitor, &control, val) {
                            Ok(refreshed) => {
                                if control_id == CTRL_ID_RESOLUTION {
                                    reload_controls = true;
                                }
                                if control_id == CTRL_ID_RESTORE_DEFAULTS {
                                    restore_defaults_applied = true;
                                }
                                applied.push((control_id, refreshed.val));
                            }
                            Err(e) => {
                                if first_error.is_none() {
                                    first_error = Some(format!("{}: {e}", control.name));
                                }
                            }
                        }
                    }
                    if restore_defaults_applied {
                        match get_monitor_controls(&monitor) {
                            Ok(controls) => {
                                let _ = evt_tx.send(WorkerEvent::ControlsLoaded {
                                    monitor_id,
                                    controls,
                                });
                                if let Some(error) = first_error {
                                    let _ = evt_tx
                                        .send(WorkerEvent::Error(format!("Apply error: {error}")));
                                }
                                continue;
                            }
                            Err(e) => {
                                append_error(
                                    &mut first_error,
                                    format!("Restore Defaults was applied but controls could not be refreshed: {e}"),
                                );
                            }
                        }
                    }
                    let _ = evt_tx.send(WorkerEvent::ControlsApplied {
                        monitor_id,
                        applied,
                        error: first_error,
                        reload_controls,
                    });
                }
                WorkerCommand::RevertControls(monitor, items) => {
                    let monitor_id = monitor.id.clone();
                    let mut reverted = Vec::new();
                    let mut first_error = None;
                    let mut reload_controls = false;
                    for (control, val) in items {
                        let control_id = control.id;
                        match set_monitor_control(&monitor, &control, val) {
                            Ok(_) => {
                                if control_id == CTRL_ID_RESOLUTION {
                                    reload_controls = true;
                                }
                                reverted.push((control_id, val));
                            }
                            Err(e) => {
                                if first_error.is_none() {
                                    first_error = Some(format!("{}: {e}", control.name));
                                }
                            }
                        }
                    }
                    let _ = evt_tx.send(WorkerEvent::ControlsReverted {
                        monitor_id,
                        reverted,
                        error: first_error,
                        reload_controls,
                    });
                }
            }
        }
    });

    WorkerHandle {
        tx: cmd_tx,
        rx: evt_rx,
    }
}

fn append_error(error: &mut Option<String>, message: String) {
    if let Some(existing) = error {
        existing.push_str("; ");
        existing.push_str(&message);
    } else {
        *error = Some(message);
    }
}
