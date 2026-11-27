use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use ctrlaltdisplay_core::{
    get_display_control, get_display_controls, get_display_list, set_display_control, Display,
    DisplayControl, CTRL_ID_RESOLUTION, CTRL_ID_RESTORE_DEFAULTS,
};

pub enum WorkerCommand {
    LoadDisplays,
    LoadControls(Display),
    RefreshControl(Display, DisplayControl),
    ApplyControl(Display, DisplayControl, u32),
    RevertControls(Display, Vec<(DisplayControl, u32)>),
}

pub enum WorkerEvent {
    DisplaysLoaded(Vec<Display>),
    ControlsLoaded {
        display_id: String,
        controls: Vec<DisplayControl>,
    },
    ControlRefreshed {
        display_id: String,
        control: DisplayControl,
    },
    ControlApplied {
        display_id: String,
        control_id: u32,
        applied_val: u32,
    },
    ControlsReverted {
        display_id: String,
        reverted: Vec<(u32, u32)>,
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
                WorkerCommand::LoadDisplays => match get_display_list() {
                    Ok(displays) => {
                        let _ = evt_tx.send(WorkerEvent::DisplaysLoaded(displays));
                    }
                    Err(e) => {
                        let _ = evt_tx.send(WorkerEvent::Error(e.to_string()));
                    }
                },
                WorkerCommand::LoadControls(display) => {
                    let display_id = display.id.clone();
                    match get_display_controls(&display) {
                        Ok(controls) => {
                            let _ = evt_tx.send(WorkerEvent::ControlsLoaded {
                                display_id,
                                controls,
                            });
                        }
                        Err(e) => {
                            let _ = evt_tx.send(WorkerEvent::Error(e.to_string()));
                        }
                    }
                }
                WorkerCommand::RefreshControl(display, control) => {
                    let display_id = display.id.clone();
                    match get_display_control(&display, &control) {
                        Ok(updated) => {
                            let _ = evt_tx.send(WorkerEvent::ControlRefreshed {
                                display_id,
                                control: updated,
                            });
                        }
                        Err(e) => {
                            let _ = evt_tx.send(WorkerEvent::Error(e.to_string()));
                        }
                    }
                }
                WorkerCommand::ApplyControl(display, control, val) => {
                    let display_id = display.id.clone();
                    let control_id = control.id;
                    match set_display_control(&display, &control, val) {
                        Ok(refreshed) => {
                            if control_id == CTRL_ID_RESTORE_DEFAULTS {
                                match get_display_controls(&display) {
                                    Ok(controls) => {
                                        let _ = evt_tx.send(WorkerEvent::ControlsLoaded {
                                            display_id,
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
                                    display_id,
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
                WorkerCommand::RevertControls(display, items) => {
                    let display_id = display.id.clone();
                    let mut reverted = Vec::new();
                    let mut first_error = None;
                    let mut reload_controls = false;
                    for (control, val) in items {
                        let control_id = control.id;
                        match set_display_control(&display, &control, val) {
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
                        display_id,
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
