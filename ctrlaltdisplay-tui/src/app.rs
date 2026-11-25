use std::collections::HashMap;

use ctrlaltdisplay_core::{
    Monitor, MonitorControl, MonitorControlType, CTRL_ID_RESOLUTION, CTRL_ID_RESTORE_DEFAULTS,
};

use crate::worker::WorkerEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    MonitorList,
    ControlList,
    ControlSetting,
}

pub struct AppState {
    pub debug: bool,
    pub monitors: Vec<Monitor>,
    pub selected_monitor: usize,
    pub controls: Vec<MonitorControl>,
    pub initial_controls: HashMap<String, Vec<MonitorControl>>,
    pub selected_control: usize,
    pub radio_cursor: usize,
    pub focus: FocusPane,
    pub busy: bool,
    pub status_msg: String,
    pub should_quit: bool,
}

impl AppState {
    pub fn new() -> Self {
        Self::new_with_debug(false)
    }

    pub fn new_with_debug(debug: bool) -> Self {
        Self {
            debug,
            monitors: Vec::new(),
            selected_monitor: 0,
            controls: Vec::new(),
            initial_controls: HashMap::new(),
            selected_control: 0,
            radio_cursor: 0,
            focus: FocusPane::MonitorList,
            busy: true,
            status_msg: "Loading monitors...".into(),
            should_quit: false,
        }
    }

    pub fn current_monitor(&self) -> Option<&Monitor> {
        self.monitors.get(self.selected_monitor)
    }

    pub fn current_control(&self) -> Option<&MonitorControl> {
        self.controls.get(self.selected_control)
    }

    pub fn current_control_mut(&mut self) -> Option<&mut MonitorControl> {
        self.controls.get_mut(self.selected_control)
    }

    pub fn sync_radio_cursor(&mut self) {
        if let Some(ctrl) = self.current_control() {
            if let Some(MonitorControlType::Radio(radio)) = &ctrl.control {
                self.radio_cursor = radio
                    .radio_control_options
                    .iter()
                    .position(|o| o.id == ctrl.val)
                    .unwrap_or(0);
                return;
            }
        }
        self.radio_cursor = 0;
    }

    pub fn cycle_focus_forward(&mut self) {
        self.focus = match self.focus {
            FocusPane::MonitorList => FocusPane::ControlList,
            FocusPane::ControlList => FocusPane::ControlSetting,
            FocusPane::ControlSetting => FocusPane::MonitorList,
        };
    }

    pub fn cycle_focus_backward(&mut self) {
        self.focus = match self.focus {
            FocusPane::MonitorList => FocusPane::ControlSetting,
            FocusPane::ControlList => FocusPane::MonitorList,
            FocusPane::ControlSetting => FocusPane::ControlList,
        };
    }

    pub fn move_focus_left(&mut self) {
        self.focus = match self.focus {
            FocusPane::MonitorList | FocusPane::ControlList => FocusPane::MonitorList,
            FocusPane::ControlSetting => FocusPane::ControlList,
        };
    }

    pub fn move_focus_right(&mut self) {
        self.focus = match self.focus {
            FocusPane::MonitorList => FocusPane::ControlList,
            FocusPane::ControlList | FocusPane::ControlSetting => FocusPane::ControlSetting,
        };
    }

    pub fn handle_escape(&mut self) {
        match self.focus {
            FocusPane::MonitorList => self.should_quit = true,
            FocusPane::ControlList | FocusPane::ControlSetting => self.move_focus_left(),
        }
    }

    /// Advances focus on Enter from column 1 or 2; returns `true` in column 3 to apply.
    pub fn handle_enter_focus(&mut self) -> bool {
        match self.focus {
            FocusPane::MonitorList => {
                if !self.monitors.is_empty() {
                    self.move_focus_right();
                }
                false
            }
            FocusPane::ControlList => {
                if !self.controls.is_empty() {
                    self.sync_radio_cursor();
                    self.move_focus_right();
                }
                false
            }
            FocusPane::ControlSetting => true,
        }
    }

    pub fn adjust_bar(&mut self, delta: i32) {
        if let Some(ctrl) = self.current_control_mut() {
            if let Some(MonitorControlType::Bar(bar)) = &ctrl.control {
                let next =
                    (ctrl.val as i64 + delta as i64).clamp(bar.min as i64, bar.max as i64) as u32;
                ctrl.set_local_val(next);
            }
        }
    }

    pub fn select_radio_at_cursor(&mut self) {
        let idx = self.radio_cursor;
        if let Some(ctrl) = self.current_control_mut() {
            if let Some(MonitorControlType::Radio(radio)) = &ctrl.control {
                if let Some(opt) = radio.radio_control_options.get(idx) {
                    let id = opt.id;
                    ctrl.set_local_val(id);
                }
            }
        }
    }

    pub fn move_radio_up(&mut self) {
        if self.radio_cursor > 0 {
            self.radio_cursor -= 1;
            self.select_radio_at_cursor();
        }
    }

    pub fn move_radio_down(&mut self) {
        if let Some(ctrl) = self.current_control() {
            if let Some(MonitorControlType::Radio(radio)) = &ctrl.control {
                if self.radio_cursor + 1 < radio.radio_control_options.len() {
                    self.radio_cursor += 1;
                    self.select_radio_at_cursor();
                }
            }
        }
    }

    pub fn reset_current_control(&mut self) {
        if let Some(ctrl) = self.current_control_mut() {
            ctrl.reset();
            self.status_msg = format!("Reset {} to {}", ctrl.name, ctrl.old_val);
        }
        self.sync_radio_cursor();
    }

    pub fn prepare_apply_all(&mut self) -> Option<(Monitor, Vec<(MonitorControl, u32)>)> {
        let monitor = self.current_monitor()?.clone();
        let pending: Vec<(MonitorControl, u32)> = self
            .controls
            .iter()
            .filter(|ctrl| ctrl.modified)
            .map(|ctrl| (ctrl.clone(), ctrl.val))
            .collect();

        (!pending.is_empty()).then_some((monitor, pending))
    }

    pub fn can_revert(&self) -> bool {
        let Some(monitor) = self.current_monitor() else {
            return false;
        };
        let Some(snapshot) = self.initial_controls.get(&monitor.id) else {
            return false;
        };
        self.controls.iter().any(|ctrl| {
            if ctrl.id == CTRL_ID_RESTORE_DEFAULTS {
                return ctrl.modified;
            }
            if ctrl.control.is_none() {
                return false;
            }
            snapshot
                .iter()
                .find(|init| init.id == ctrl.id)
                .is_some_and(|init| ctrl.old_val != init.old_val || ctrl.val != init.old_val)
        })
    }

    pub fn prepare_revert(&mut self) -> Option<(Monitor, Vec<(MonitorControl, u32)>)> {
        let monitor = self.current_monitor().cloned()?;
        let snapshot = self.initial_controls.get(&monitor.id)?;

        let mut hardware_reverts = Vec::new();
        let mut local_reverted = 0usize;

        for ctrl in &mut self.controls {
            if ctrl.id == CTRL_ID_RESTORE_DEFAULTS {
                if ctrl.modified {
                    ctrl.reset();
                    local_reverted += 1;
                }
                continue;
            }
            if ctrl.control.is_none() {
                continue;
            }
            let Some(init) = snapshot.iter().find(|c| c.id == ctrl.id) else {
                continue;
            };
            let target_val = init.old_val;
            if ctrl.old_val != target_val {
                hardware_reverts.push((init.clone(), target_val));
            } else if ctrl.val != target_val || ctrl.modified {
                ctrl.val = target_val;
                ctrl.modified = false;
                local_reverted += 1;
            }
        }

        // Revert resolution before refresh rate or other controls so mode options remain valid.
        hardware_reverts.sort_by_key(|(c, _)| c.id != CTRL_ID_RESOLUTION);
        self.sync_radio_cursor();

        if !hardware_reverts.is_empty() {
            self.busy = true;
            self.status_msg = format!("Reverting {} control(s)...", hardware_reverts.len());
            Some((monitor, hardware_reverts))
        } else if local_reverted > 0 {
            self.status_msg = format!("Reverted {local_reverted} local change(s)");
            None
        } else {
            self.status_msg = "Nothing to revert".into();
            None
        }
    }

    pub fn handle_worker_event(&mut self, evt: WorkerEvent) -> Option<Monitor> {
        match evt {
            WorkerEvent::MonitorsLoaded(monitors) => {
                let prev_monitor_id = self.current_monitor().map(|m| m.id.clone());
                self.monitors = monitors;
                self.selected_monitor = prev_monitor_id
                    .as_deref()
                    .and_then(|id| self.monitors.iter().position(|m| m.id == id))
                    .unwrap_or(0);
                if self
                    .monitors
                    .get(self.selected_monitor)
                    .map(|m| m.id.as_str())
                    != prev_monitor_id.as_deref()
                {
                    self.controls.clear();
                    self.selected_control = 0;
                }
                if let Some(m) = self.current_monitor().cloned() {
                    self.status_msg = format!("Loaded {} monitor(s)", self.monitors.len());
                    return Some(m);
                }
                self.controls.clear();
                self.selected_control = 0;
                self.busy = false;
                self.status_msg = "No monitors detected".into();
            }
            WorkerEvent::ControlsLoaded {
                monitor_id,
                controls,
            } => {
                if self.current_monitor().map(|m| m.id.as_str()) == Some(monitor_id.as_str()) {
                    let prev_control_id = self.current_control().map(|c| c.id);
                    self.initial_controls
                        .entry(monitor_id)
                        .or_insert_with(|| controls.clone());
                    self.controls = controls;
                    self.selected_control = prev_control_id
                        .and_then(|id| self.controls.iter().position(|c| c.id == id))
                        .unwrap_or(0);
                    self.sync_radio_cursor();
                    self.busy = false;
                    self.status_msg = format!("Loaded {} controls", self.controls.len());
                }
            }
            WorkerEvent::ControlRefreshed {
                monitor_id,
                control,
            } => {
                if self.current_monitor().map(|m| m.id.as_str()) == Some(monitor_id.as_str()) {
                    if let Some(slot) = self.controls.iter_mut().find(|c| c.id == control.id) {
                        *slot = control;
                    }
                    self.sync_radio_cursor();
                    self.busy = false;
                    self.status_msg = "Control refreshed".into();
                }
            }
            WorkerEvent::ControlApplied {
                monitor_id,
                control_id,
                applied_val,
            } => {
                if self.current_monitor().map(|m| m.id.as_str()) == Some(monitor_id.as_str()) {
                    if let Some(slot) = self.controls.iter_mut().find(|c| c.id == control_id) {
                        slot.val = applied_val;
                        slot.mark_applied();
                        self.status_msg = if control_id == CTRL_ID_RESTORE_DEFAULTS {
                            format!("Sent {}", slot.current_option_name().unwrap_or(&slot.name))
                        } else {
                            format!("Applied {} = {}", slot.name, applied_val)
                        };
                    }
                    if control_id == CTRL_ID_RESOLUTION {
                        if let Some(m) = self.current_monitor().cloned() {
                            return Some(m);
                        }
                    }
                    self.busy = false;
                }
            }
            WorkerEvent::ControlsApplied {
                monitor_id,
                applied,
                error,
                reload_controls,
            } => {
                if self.current_monitor().map(|m| m.id.as_str()) == Some(monitor_id.as_str()) {
                    for &(control_id, applied_val) in &applied {
                        if let Some(slot) = self.controls.iter_mut().find(|c| c.id == control_id) {
                            slot.val = applied_val;
                            slot.mark_applied();
                        }
                    }
                    self.sync_radio_cursor();
                    if let Some(err) = error {
                        self.busy = false;
                        self.status_msg = format!("Apply error: {err}");
                    } else if reload_controls {
                        self.status_msg = "Applied controls, reloading...".into();
                        if let Some(m) = self.current_monitor().cloned() {
                            return Some(m);
                        }
                        self.busy = false;
                    } else {
                        self.busy = false;
                        self.status_msg = format!("Applied {} control(s)", applied.len());
                    }
                }
            }
            WorkerEvent::ControlsReverted {
                monitor_id,
                reverted,
                error,
                reload_controls,
            } => {
                if self.current_monitor().map(|m| m.id.as_str()) == Some(monitor_id.as_str()) {
                    for &(control_id, applied_val) in &reverted {
                        if let Some(slot) = self.controls.iter_mut().find(|c| c.id == control_id) {
                            slot.val = applied_val;
                            slot.mark_applied();
                        }
                    }
                    self.sync_radio_cursor();
                    if let Some(err) = error {
                        self.busy = false;
                        self.status_msg = format!("Revert error: {err}");
                    } else if reload_controls {
                        self.status_msg = "Reverted controls, reloading...".into();
                        if let Some(m) = self.current_monitor().cloned() {
                            return Some(m);
                        }
                        self.busy = false;
                    } else {
                        self.busy = false;
                        self.status_msg = format!("Reverted {} control(s)", reverted.len());
                    }
                }
            }
            WorkerEvent::Error(msg) => {
                self.busy = false;
                self.status_msg = format!("Error: {msg}");
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ctrlaltdisplay_core::{MonitorControlBar, MonitorControlRadio, RadioControlOption};

    #[test]
    fn debug_display_is_disabled_by_default_and_enabled_explicitly() {
        assert!(!AppState::new().debug);
        assert!(AppState::new_with_debug(true).debug);
    }

    #[test]
    fn bar_modify_and_reset_updates_modified_flag() {
        let mut app = AppState::new();
        app.controls.push(MonitorControl {
            name: "Brightness".into(),
            desc: "Luminance".into(),
            id: 0x10,
            old_val: 50,
            val: 50,
            modified: false,
            control: Some(MonitorControlType::Bar(MonitorControlBar {
                min: 0,
                max: 100,
            })),
        });

        app.adjust_bar(10);
        assert_eq!(app.controls[0].val, 60);
        assert!(app.controls[0].modified);

        app.reset_current_control();
        assert_eq!(app.controls[0].val, 50);
        assert!(!app.controls[0].modified);
    }

    #[test]
    fn prepare_apply_all_includes_every_modified_control() {
        let mut app = AppState::new();
        app.monitors.push(sample_monitor());
        app.controls.push(MonitorControl {
            name: "Brightness".into(),
            desc: "Luminance".into(),
            id: 0x10,
            old_val: 50,
            val: 60,
            modified: true,
            control: Some(MonitorControlType::Bar(MonitorControlBar {
                min: 0,
                max: 100,
            })),
        });
        app.controls.push(MonitorControl {
            name: "Contrast".into(),
            desc: "Contrast".into(),
            id: 0x12,
            old_val: 40,
            val: 40,
            modified: false,
            control: Some(MonitorControlType::Bar(MonitorControlBar {
                min: 0,
                max: 100,
            })),
        });
        app.controls.push(MonitorControl {
            name: "Resolution".into(),
            desc: "Resolution".into(),
            id: CTRL_ID_RESOLUTION,
            old_val: 0,
            val: 1,
            modified: true,
            control: None,
        });

        let pending = app.prepare_apply_all();
        assert!(pending.is_some());
        let (_, items) = pending.unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].0.id, 0x10);
        assert_eq!(items[1].0.id, CTRL_ID_RESOLUTION);
    }

    #[test]
    fn radio_select_and_apply_clears_modified() {
        let mut app = AppState::new();
        app.monitors.push(Monitor {
            id: "M1".into(),
            pnp_id: "LEN67C5".into(),
            name: "Lenovo R27qe".into(),
            gdi_device_name: r"\\.\DISPLAY1".into(),
            comm_method: "DDC/CI (HL)".into(),
            vcp_write_delay_ms: ctrlaltdisplay_core::DEFAULT_VCP_WRITE_DELAY_MS,
            manufacturer: "Lenovo".into(),
            physical_index: 0,
            hmonitor_raw: 1,
        });
        app.controls.push(MonitorControl {
            name: "Input Select".into(),
            desc: "Input".into(),
            id: 0x60,
            old_val: 15,
            val: 15,
            modified: false,
            control: Some(MonitorControlType::Radio(MonitorControlRadio {
                radio_control_options: vec![
                    RadioControlOption {
                        name: "DP1".into(),
                        id: 15,
                    },
                    RadioControlOption {
                        name: "HDMI1".into(),
                        id: 17,
                    },
                ],
            })),
        });

        app.radio_cursor = 1;
        app.select_radio_at_cursor();
        assert_eq!(app.controls[0].val, 17);
        assert!(app.controls[0].modified);

        app.handle_worker_event(WorkerEvent::ControlApplied {
            monitor_id: "M1".into(),
            control_id: 0x60,
            applied_val: 17,
        });
        assert_eq!(app.controls[0].old_val, 17);
        assert!(!app.controls[0].modified);
    }

    #[test]
    fn resolution_apply_requests_control_reload_and_preserves_selection() {
        let mut app = AppState::new();
        app.monitors.push(Monitor {
            id: "M1".into(),
            pnp_id: "LEN67C5".into(),
            name: "Lenovo R27qe".into(),
            gdi_device_name: r"\\.\DISPLAY1".into(),
            comm_method: "DDC/CI (HL)".into(),
            vcp_write_delay_ms: ctrlaltdisplay_core::DEFAULT_VCP_WRITE_DELAY_MS,
            manufacturer: "Lenovo".into(),
            physical_index: 0,
            hmonitor_raw: 1,
        });
        app.controls.push(MonitorControl {
            name: "Information".into(),
            desc: "Info".into(),
            id: ctrlaltdisplay_core::CTRL_ID_INFORMATION,
            old_val: 0,
            val: 0,
            modified: false,
            control: None,
        });
        app.controls.push(MonitorControl {
            name: "Resolution".into(),
            desc: "Res".into(),
            id: CTRL_ID_RESOLUTION,
            old_val: (2560 << 16) | 1440,
            val: (1920 << 16) | 1080,
            modified: true,
            control: None,
        });
        app.selected_control = 1;

        let reload = app.handle_worker_event(WorkerEvent::ControlApplied {
            monitor_id: "M1".into(),
            control_id: CTRL_ID_RESOLUTION,
            applied_val: (1920 << 16) | 1080,
        });
        assert!(reload.is_some());
        assert!(app.busy);

        let reloaded_controls = app.controls.clone();
        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            monitor_id: "M1".into(),
            controls: reloaded_controls,
        });
        assert_eq!(app.selected_control, 1);
        assert!(!app.busy);
    }

    fn sample_monitor() -> Monitor {
        Monitor {
            id: "M1".into(),
            pnp_id: "LEN67C5".into(),
            name: "Lenovo R27qe".into(),
            gdi_device_name: r"\\.\DISPLAY1".into(),
            comm_method: "DDC/CI (HL)".into(),
            vcp_write_delay_ms: ctrlaltdisplay_core::DEFAULT_VCP_WRITE_DELAY_MS,
            manufacturer: "Lenovo".into(),
            physical_index: 0,
            hmonitor_raw: 1,
        }
    }

    #[test]
    fn pending_restore_command_can_be_reverted_but_applied_command_cannot() {
        let mut app = AppState::new();
        let monitor = sample_monitor();
        let restore = ctrlaltdisplay_core::types::restore_defaults_control();
        app.monitors.push(monitor.clone());
        app.initial_controls
            .insert(monitor.id, vec![restore.clone()]);
        app.controls.push(restore);
        app.controls[0].set_local_val(ctrlaltdisplay_core::VCP_RESTORE_FACTORY_GEOMETRY);

        assert!(app.can_revert());
        assert!(app.prepare_revert().is_none());
        assert_eq!(
            app.controls[0].val,
            ctrlaltdisplay_core::VCP_RESTORE_FACTORY_DEFAULTS
        );
        assert!(!app.controls[0].modified);

        app.controls[0].set_local_val(ctrlaltdisplay_core::VCP_RESTORE_FACTORY_GEOMETRY);
        app.controls[0].mark_applied();
        assert!(!app.can_revert());
    }

    #[test]
    fn revert_resets_local_and_applied_controls_to_initial_values() {
        let mut app = AppState::new();
        let monitor = sample_monitor();
        app.monitors.push(monitor.clone());

        let initial = vec![
            MonitorControl {
                name: "Information".into(),
                desc: "Info".into(),
                id: ctrlaltdisplay_core::CTRL_ID_INFORMATION,
                old_val: 0,
                val: 0,
                modified: false,
                control: None,
            },
            MonitorControl {
                name: "Brightness".into(),
                desc: "Luminance".into(),
                id: 0x10,
                old_val: 75,
                val: 75,
                modified: false,
                control: Some(MonitorControlType::Bar(MonitorControlBar {
                    min: 0,
                    max: 100,
                })),
            },
            MonitorControl {
                name: "Contrast".into(),
                desc: "Contrast".into(),
                id: 0x12,
                old_val: 50,
                val: 50,
                modified: false,
                control: Some(MonitorControlType::Bar(MonitorControlBar {
                    min: 0,
                    max: 100,
                })),
            },
        ];

        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            monitor_id: "M1".into(),
            controls: initial,
        });
        assert!(!app.can_revert());

        // Apply Brightness -> 30, and modify Contrast locally -> 80.
        app.selected_control = 1;
        app.adjust_bar(-45);
        app.handle_worker_event(WorkerEvent::ControlApplied {
            monitor_id: "M1".into(),
            control_id: 0x10,
            applied_val: 30,
        });
        app.selected_control = 2;
        app.adjust_bar(30);
        assert!(app.can_revert());

        let (_, hardware_reverts) = app.prepare_revert().expect("expected hardware revert");
        assert!(app.busy);
        // Contrast should be reverted locally without a hardware write.
        assert_eq!(app.controls[2].val, 50);
        assert!(!app.controls[2].modified);
        // Only Brightness should be queued for hardware revert.
        assert_eq!(hardware_reverts.len(), 1);
        assert_eq!(hardware_reverts[0].0.id, 0x10);
        assert_eq!(hardware_reverts[0].1, 75);

        app.handle_worker_event(WorkerEvent::ControlsReverted {
            monitor_id: "M1".into(),
            reverted: vec![(0x10, 75)],
            error: None,
            reload_controls: false,
        });
        assert!(!app.busy);
        assert_eq!(app.controls[1].old_val, 75);
        assert_eq!(app.controls[1].val, 75);
        assert!(!app.controls[1].modified);
        assert!(!app.can_revert());
    }

    #[test]
    fn revert_preserves_initial_snapshot_across_resolution_reload_and_orders_resolution_first() {
        let mut app = AppState::new();
        app.monitors.push(sample_monitor());

        let res_2560 = (2560 << 16) | 1440;
        let res_1920 = (1920 << 16) | 1080;

        let initial = vec![
            MonitorControl {
                name: "Refresh Rate".into(),
                desc: "Hz".into(),
                id: ctrlaltdisplay_core::CTRL_ID_REFRESH_RATE,
                old_val: 180,
                val: 180,
                modified: false,
                control: Some(MonitorControlType::Radio(MonitorControlRadio {
                    radio_control_options: vec![
                        RadioControlOption {
                            name: "60 Hz".into(),
                            id: 60,
                        },
                        RadioControlOption {
                            name: "180 Hz".into(),
                            id: 180,
                        },
                    ],
                })),
            },
            MonitorControl {
                name: "Resolution".into(),
                desc: "Res".into(),
                id: CTRL_ID_RESOLUTION,
                old_val: res_2560,
                val: res_2560,
                modified: false,
                control: Some(MonitorControlType::Radio(MonitorControlRadio {
                    radio_control_options: vec![
                        RadioControlOption {
                            name: "2560 x 1440".into(),
                            id: res_2560,
                        },
                        RadioControlOption {
                            name: "1920 x 1080".into(),
                            id: res_1920,
                        },
                    ],
                })),
            },
        ];

        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            monitor_id: "M1".into(),
            controls: initial,
        });

        // Simulate applying 1920x1080 which reloads controls with 60Hz only.
        let reload = app.handle_worker_event(WorkerEvent::ControlApplied {
            monitor_id: "M1".into(),
            control_id: CTRL_ID_RESOLUTION,
            applied_val: res_1920,
        });
        assert!(reload.is_some());

        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            monitor_id: "M1".into(),
            controls: vec![
                MonitorControl {
                    name: "Refresh Rate".into(),
                    desc: "Hz".into(),
                    id: ctrlaltdisplay_core::CTRL_ID_REFRESH_RATE,
                    old_val: 60,
                    val: 60,
                    modified: false,
                    control: Some(MonitorControlType::Radio(MonitorControlRadio {
                        radio_control_options: vec![RadioControlOption {
                            name: "60 Hz".into(),
                            id: 60,
                        }],
                    })),
                },
                MonitorControl {
                    name: "Resolution".into(),
                    desc: "Res".into(),
                    id: CTRL_ID_RESOLUTION,
                    old_val: res_1920,
                    val: res_1920,
                    modified: false,
                    control: Some(MonitorControlType::Radio(MonitorControlRadio {
                        radio_control_options: vec![
                            RadioControlOption {
                                name: "2560 x 1440".into(),
                                id: res_2560,
                            },
                            RadioControlOption {
                                name: "1920 x 1080".into(),
                                id: res_1920,
                            },
                        ],
                    })),
                },
            ],
        });

        assert!(app.can_revert());
        let (_, hardware_reverts) = app.prepare_revert().expect("expected hardware revert");
        assert_eq!(hardware_reverts.len(), 2);
        // Resolution must be reverted first, followed by Refresh Rate using its initial options.
        assert_eq!(hardware_reverts[0].0.id, CTRL_ID_RESOLUTION);
        assert_eq!(hardware_reverts[0].1, res_2560);
        assert_eq!(
            hardware_reverts[1].0.id,
            ctrlaltdisplay_core::CTRL_ID_REFRESH_RATE
        );
        assert_eq!(hardware_reverts[1].1, 180);

        let reload_after_revert = app.handle_worker_event(WorkerEvent::ControlsReverted {
            monitor_id: "M1".into(),
            reverted: vec![
                (CTRL_ID_RESOLUTION, res_2560),
                (ctrlaltdisplay_core::CTRL_ID_REFRESH_RATE, 180),
            ],
            error: None,
            reload_controls: true,
        });
        assert!(reload_after_revert.is_some());
        assert!(app.busy);
    }

    #[test]
    fn revert_when_nothing_changed_returns_none() {
        let mut app = AppState::new();
        app.monitors.push(sample_monitor());
        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            monitor_id: "M1".into(),
            controls: vec![MonitorControl {
                name: "Brightness".into(),
                desc: "Luminance".into(),
                id: 0x10,
                old_val: 75,
                val: 75,
                modified: false,
                control: Some(MonitorControlType::Bar(MonitorControlBar {
                    min: 0,
                    max: 100,
                })),
            }],
        });

        assert!(!app.can_revert());
        assert!(app.prepare_revert().is_none());
        assert_eq!(app.status_msg, "Nothing to revert");
    }

    #[test]
    fn arrow_focus_moves_between_columns_without_wrapping() {
        let mut app = AppState::new();
        assert_eq!(app.focus, FocusPane::MonitorList);

        app.move_focus_left();
        assert_eq!(app.focus, FocusPane::MonitorList);

        app.move_focus_right();
        assert_eq!(app.focus, FocusPane::ControlList);

        app.move_focus_right();
        assert_eq!(app.focus, FocusPane::ControlSetting);

        app.move_focus_right();
        assert_eq!(app.focus, FocusPane::ControlSetting);

        app.move_focus_left();
        assert_eq!(app.focus, FocusPane::ControlList);

        app.move_focus_left();
        assert_eq!(app.focus, FocusPane::MonitorList);
    }

    #[test]
    fn radio_move_up_down_selects_option_automatically() {
        let mut app = AppState::new();
        app.controls.push(MonitorControl {
            name: "Input Select".into(),
            desc: "Input".into(),
            id: 0x60,
            old_val: 15,
            val: 15,
            modified: false,
            control: Some(MonitorControlType::Radio(MonitorControlRadio {
                radio_control_options: vec![
                    RadioControlOption {
                        name: "DP1".into(),
                        id: 15,
                    },
                    RadioControlOption {
                        name: "HDMI1".into(),
                        id: 17,
                    },
                    RadioControlOption {
                        name: "HDMI2".into(),
                        id: 18,
                    },
                ],
            })),
        });

        app.move_radio_down();
        assert_eq!(app.radio_cursor, 1);
        assert_eq!(app.controls[0].val, 17);
        assert!(app.controls[0].modified);

        app.move_radio_down();
        assert_eq!(app.radio_cursor, 2);
        assert_eq!(app.controls[0].val, 18);
        assert!(app.controls[0].modified);

        // Moving past the end keeps the last option selected.
        app.move_radio_down();
        assert_eq!(app.radio_cursor, 2);
        assert_eq!(app.controls[0].val, 18);

        app.move_radio_up();
        app.move_radio_up();
        assert_eq!(app.radio_cursor, 0);
        assert_eq!(app.controls[0].val, 15);
        assert!(!app.controls[0].modified);
    }

    #[test]
    fn enter_advances_columns_and_escape_steps_back_or_quits() {
        let mut app = AppState::new();
        // Empty lists should not advance focus on Enter.
        assert!(!app.handle_enter_focus());
        assert_eq!(app.focus, FocusPane::MonitorList);

        app.monitors.push(sample_monitor());
        app.controls.push(MonitorControl {
            name: "Brightness".into(),
            desc: "Luminance".into(),
            id: 0x10,
            old_val: 75,
            val: 75,
            modified: false,
            control: Some(MonitorControlType::Bar(MonitorControlBar {
                min: 0,
                max: 100,
            })),
        });

        // Column 1 -> Column 2
        assert!(!app.handle_enter_focus());
        assert_eq!(app.focus, FocusPane::ControlList);

        // Column 2 -> Column 3
        assert!(!app.handle_enter_focus());
        assert_eq!(app.focus, FocusPane::ControlSetting);

        // Column 3 -> signals caller to apply
        assert!(app.handle_enter_focus());
        assert_eq!(app.focus, FocusPane::ControlSetting);

        // Escape: Column 3 -> Column 2 -> Column 1 -> Quit
        app.handle_escape();
        assert_eq!(app.focus, FocusPane::ControlList);
        assert!(!app.should_quit);

        app.handle_escape();
        assert_eq!(app.focus, FocusPane::MonitorList);
        assert!(!app.should_quit);

        app.handle_escape();
        assert!(app.should_quit);
    }
}
