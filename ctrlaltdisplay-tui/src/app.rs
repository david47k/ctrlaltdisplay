use std::collections::HashMap;

use ctrlaltdisplay_core::{
    Display, DisplayControl, DisplayControlType, CTRL_ID_RESOLUTION, CTRL_ID_RESTORE_DEFAULTS,
};

use crate::worker::WorkerEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    DisplayList,
    ControlList,
    ControlSetting,
}

pub struct AppState {
    pub debug: bool,
    pub displays: Vec<Display>,
    pub selected_display: usize,
    pub controls: Vec<DisplayControl>,
    pub initial_controls: HashMap<String, Vec<DisplayControl>>,
    pub selected_control: usize,
    pub radio_cursor: usize,
    pub focus: FocusPane,
    pub busy: bool,
    pub status_msg: String,
    pub should_quit: bool,
}

impl AppState {
    #![allow(unused)]
    pub fn new() -> Self {
        Self::new_with_debug(false)
    }

    pub fn new_with_debug(debug: bool) -> Self {
        Self {
            debug,
            displays: Vec::new(),
            selected_display: 0,
            controls: Vec::new(),
            initial_controls: HashMap::new(),
            selected_control: 0,
            radio_cursor: 0,
            focus: FocusPane::DisplayList,
            busy: true,
            status_msg: "Loading displays...".into(),
            should_quit: false,
        }
    }

    pub fn current_display(&self) -> Option<&Display> {
        self.displays.get(self.selected_display)
    }

    pub fn current_control(&self) -> Option<&DisplayControl> {
        self.controls.get(self.selected_control)
    }

    pub fn current_control_mut(&mut self) -> Option<&mut DisplayControl> {
        self.controls.get_mut(self.selected_control)
    }

    pub fn sync_radio_cursor(&mut self) {
        if let Some(ctrl) = self.current_control() {
            if let Some(DisplayControlType::Radio(radio)) = &ctrl.control {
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

    pub fn set_focus(&mut self, focus: FocusPane) {
        if self.focus == FocusPane::ControlSetting && focus != FocusPane::ControlSetting {
            if let Some(ctrl) = self.current_control_mut() {
                if ctrl.modified {
                    ctrl.reset();
                }
            }
            self.sync_radio_cursor();
        }
        self.focus = focus;
    }

    pub fn cycle_focus_forward(&mut self) {
        let focus = match self.focus {
            FocusPane::DisplayList => FocusPane::ControlList,
            FocusPane::ControlList => FocusPane::ControlSetting,
            FocusPane::ControlSetting => FocusPane::DisplayList,
        };
        self.set_focus(focus);
    }

    pub fn cycle_focus_backward(&mut self) {
        let focus = match self.focus {
            FocusPane::DisplayList => FocusPane::ControlSetting,
            FocusPane::ControlList => FocusPane::DisplayList,
            FocusPane::ControlSetting => FocusPane::ControlList,
        };
        self.set_focus(focus);
    }

    pub fn move_focus_left(&mut self) {
        let focus = match self.focus {
            FocusPane::DisplayList | FocusPane::ControlList => FocusPane::DisplayList,
            FocusPane::ControlSetting => FocusPane::ControlList,
        };
        self.set_focus(focus);
    }

    pub fn move_focus_right(&mut self) {
        let focus = match self.focus {
            FocusPane::DisplayList => FocusPane::ControlList,
            FocusPane::ControlList | FocusPane::ControlSetting => FocusPane::ControlSetting,
        };
        self.set_focus(focus);
    }

    pub fn handle_escape(&mut self) {
        match self.focus {
            FocusPane::DisplayList => self.should_quit = true,
            FocusPane::ControlList | FocusPane::ControlSetting => self.move_focus_left(),
        }
    }

    /// Advances focus on Enter from column 1 or 2; returns `true` in column 3 to apply.
    pub fn handle_enter_focus(&mut self) -> bool {
        match self.focus {
            FocusPane::DisplayList => {
                if !self.displays.is_empty() {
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
            if let Some(DisplayControlType::Bar(bar)) = &ctrl.control {
                let next =
                    (ctrl.val as i64 + delta as i64).clamp(bar.min as i64, bar.max as i64) as u32;
                ctrl.set_local_val(next);
            }
        }
    }

    pub fn select_radio_at_cursor(&mut self) {
        let idx = self.radio_cursor;
        if let Some(ctrl) = self.current_control_mut() {
            if let Some(DisplayControlType::Radio(radio)) = &ctrl.control {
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
            if let Some(DisplayControlType::Radio(radio)) = &ctrl.control {
                if self.radio_cursor + 1 < radio.radio_control_options.len() {
                    self.radio_cursor += 1;
                    self.select_radio_at_cursor();
                }
            }
        }
    }

    pub fn can_revert(&self) -> bool {
        let Some(display) = self.current_display() else {
            return false;
        };
        let Some(snapshot) = self.initial_controls.get(&display.id) else {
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

    pub fn prepare_revert(&mut self) -> Option<(Display, Vec<(DisplayControl, u32)>)> {
        let display = self.current_display().cloned()?;
        let snapshot = self.initial_controls.get(&display.id)?;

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
            Some((display, hardware_reverts))
        } else if local_reverted > 0 {
            self.status_msg = format!("Reverted {local_reverted} local change(s)");
            None
        } else {
            self.status_msg = "Nothing to revert".into();
            None
        }
    }

    pub fn handle_worker_event(&mut self, evt: WorkerEvent) -> Option<Display> {
        match evt {
            WorkerEvent::DisplaysLoaded(displays) => {
                let prev_display_id = self.current_display().map(|m| m.id.clone());
                self.displays = displays;
                self.selected_display = prev_display_id
                    .as_deref()
                    .and_then(|id| self.displays.iter().position(|m| m.id == id))
                    .unwrap_or(0);
                if self
                    .displays
                    .get(self.selected_display)
                    .map(|m| m.id.as_str())
                    != prev_display_id.as_deref()
                {
                    self.controls.clear();
                    self.selected_control = 0;
                }
                if let Some(m) = self.current_display().cloned() {
                    self.status_msg = format!("Loaded {} display(s)", self.displays.len());
                    return Some(m);
                }
                self.controls.clear();
                self.selected_control = 0;
                self.busy = false;
                self.status_msg = "No displays detected".into();
            }
            WorkerEvent::ControlsLoaded {
                display_id,
                controls,
            } => {
                if self.current_display().map(|m| m.id.as_str()) == Some(display_id.as_str()) {
                    let prev_control_id = self.current_control().map(|c| c.id);
                    self.initial_controls
                        .entry(display_id)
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
                display_id,
                control,
            } => {
                if self.current_display().map(|m| m.id.as_str()) == Some(display_id.as_str()) {
                    if let Some(slot) = self.controls.iter_mut().find(|c| c.id == control.id) {
                        *slot = control;
                    }
                    self.sync_radio_cursor();
                    self.busy = false;
                    self.status_msg = "Control refreshed".into();
                }
            }
            WorkerEvent::ControlApplied {
                display_id,
                control_id,
                applied_val,
            } => {
                if self.current_display().map(|m| m.id.as_str()) == Some(display_id.as_str()) {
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
                        if let Some(m) = self.current_display().cloned() {
                            return Some(m);
                        }
                    }
                    self.busy = false;
                }
            }
            WorkerEvent::ControlsReverted {
                display_id,
                reverted,
                error,
                reload_controls,
            } => {
                if self.current_display().map(|m| m.id.as_str()) == Some(display_id.as_str()) {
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
                        if let Some(m) = self.current_display().cloned() {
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
    use ctrlaltdisplay_core::{DisplayControlBar, DisplayControlRadio, RadioControlOption};

    #[test]
    fn debug_display_is_disabled_by_default_and_enabled_explicitly() {
        assert!(!AppState::new().debug);
        assert!(AppState::new_with_debug(true).debug);
    }

    #[test]
    fn bar_modify_updates_modified_flag() {
        let mut app = AppState::new();
        app.controls.push(DisplayControl {
            name: "Brightness".into(),
            desc: "Luminance".into(),
            id: 0x10,
            old_val: 50,
            val: 50,
            modified: false,
            control: Some(DisplayControlType::Bar(DisplayControlBar {
                min: 0,
                max: 100,
            })),
        });

        app.adjust_bar(10);
        assert_eq!(app.controls[0].val, 60);
        assert!(app.controls[0].modified);
    }

    #[test]
    fn radio_select_and_apply_clears_modified() {
        let mut app = AppState::new();
        app.displays.push(Display {
            id: "M1".into(),
            pnp_id: "LEN67C5".into(),
            name: "Lenovo R27qe".into(),
            gdi_device_name: r"\\.\DISPLAY1".into(),
            comm_method: "DDC/CI (HL)".into(),
            vcp_write_delay_ms: ctrlaltdisplay_core::DEFAULT_VCP_WRITE_DELAY_MS,
            manufacturer: "Lenovo".into(),
            serial_number: None,
            physical_index: 0,
            display_handle_raw: 1,
        });
        app.controls.push(DisplayControl {
            name: "Input Select".into(),
            desc: "Input".into(),
            id: 0x60,
            old_val: 15,
            val: 15,
            modified: false,
            control: Some(DisplayControlType::Radio(DisplayControlRadio {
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
            display_id: "M1".into(),
            control_id: 0x60,
            applied_val: 17,
        });
        assert_eq!(app.controls[0].old_val, 17);
        assert!(!app.controls[0].modified);
    }

    #[test]
    fn resolution_apply_requests_control_reload_and_preserves_selection() {
        let mut app = AppState::new();
        app.displays.push(Display {
            id: "M1".into(),
            pnp_id: "LEN67C5".into(),
            name: "Lenovo R27qe".into(),
            gdi_device_name: r"\\.\DISPLAY1".into(),
            comm_method: "DDC/CI (HL)".into(),
            vcp_write_delay_ms: ctrlaltdisplay_core::DEFAULT_VCP_WRITE_DELAY_MS,
            manufacturer: "Lenovo".into(),
            serial_number: None,
            physical_index: 0,
            display_handle_raw: 1,
        });
        app.controls.push(DisplayControl {
            name: "Information".into(),
            desc: "Info".into(),
            id: ctrlaltdisplay_core::CTRL_ID_INFORMATION,
            old_val: 0,
            val: 0,
            modified: false,
            control: None,
        });
        app.controls.push(DisplayControl {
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
            display_id: "M1".into(),
            control_id: CTRL_ID_RESOLUTION,
            applied_val: (1920 << 16) | 1080,
        });
        assert!(reload.is_some());
        assert!(app.busy);

        let reloaded_controls = app.controls.clone();
        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            display_id: "M1".into(),
            controls: reloaded_controls,
        });
        assert_eq!(app.selected_control, 1);
        assert!(!app.busy);
    }

    fn sample_display() -> Display {
        Display {
            id: "M1".into(),
            pnp_id: "LEN67C5".into(),
            name: "Lenovo R27qe".into(),
            gdi_device_name: r"\\.\DISPLAY1".into(),
            comm_method: "DDC/CI (HL)".into(),
            vcp_write_delay_ms: ctrlaltdisplay_core::DEFAULT_VCP_WRITE_DELAY_MS,
            manufacturer: "Lenovo".into(),
            serial_number: None,
            physical_index: 0,
            display_handle_raw: 1,
        }
    }

    #[test]
    fn pending_restore_command_can_be_reverted_but_applied_command_cannot() {
        let mut app = AppState::new();
        let display = sample_display();
        let restore = ctrlaltdisplay_core::types::restore_defaults_control();
        app.displays.push(display.clone());
        app.initial_controls
            .insert(display.id, vec![restore.clone()]);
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
        let display = sample_display();
        app.displays.push(display.clone());

        let initial = vec![
            DisplayControl {
                name: "Information".into(),
                desc: "Info".into(),
                id: ctrlaltdisplay_core::CTRL_ID_INFORMATION,
                old_val: 0,
                val: 0,
                modified: false,
                control: None,
            },
            DisplayControl {
                name: "Brightness".into(),
                desc: "Luminance".into(),
                id: 0x10,
                old_val: 75,
                val: 75,
                modified: false,
                control: Some(DisplayControlType::Bar(DisplayControlBar {
                    min: 0,
                    max: 100,
                })),
            },
            DisplayControl {
                name: "Contrast".into(),
                desc: "Contrast".into(),
                id: 0x12,
                old_val: 50,
                val: 50,
                modified: false,
                control: Some(DisplayControlType::Bar(DisplayControlBar {
                    min: 0,
                    max: 100,
                })),
            },
        ];

        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            display_id: "M1".into(),
            controls: initial,
        });
        assert!(!app.can_revert());

        // Apply Brightness -> 30, and modify Contrast locally -> 80.
        app.selected_control = 1;
        app.adjust_bar(-45);
        app.handle_worker_event(WorkerEvent::ControlApplied {
            display_id: "M1".into(),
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
            display_id: "M1".into(),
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
        app.displays.push(sample_display());

        let res_2560 = (2560 << 16) | 1440;
        let res_1920 = (1920 << 16) | 1080;

        let initial = vec![
            DisplayControl {
                name: "Refresh Rate".into(),
                desc: "Hz".into(),
                id: ctrlaltdisplay_core::CTRL_ID_REFRESH_RATE,
                old_val: 180,
                val: 180,
                modified: false,
                control: Some(DisplayControlType::Radio(DisplayControlRadio {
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
            DisplayControl {
                name: "Resolution".into(),
                desc: "Res".into(),
                id: CTRL_ID_RESOLUTION,
                old_val: res_2560,
                val: res_2560,
                modified: false,
                control: Some(DisplayControlType::Radio(DisplayControlRadio {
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
            display_id: "M1".into(),
            controls: initial,
        });

        // Simulate applying 1920x1080 which reloads controls with 60Hz only.
        let reload = app.handle_worker_event(WorkerEvent::ControlApplied {
            display_id: "M1".into(),
            control_id: CTRL_ID_RESOLUTION,
            applied_val: res_1920,
        });
        assert!(reload.is_some());

        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            display_id: "M1".into(),
            controls: vec![
                DisplayControl {
                    name: "Refresh Rate".into(),
                    desc: "Hz".into(),
                    id: ctrlaltdisplay_core::CTRL_ID_REFRESH_RATE,
                    old_val: 60,
                    val: 60,
                    modified: false,
                    control: Some(DisplayControlType::Radio(DisplayControlRadio {
                        radio_control_options: vec![RadioControlOption {
                            name: "60 Hz".into(),
                            id: 60,
                        }],
                    })),
                },
                DisplayControl {
                    name: "Resolution".into(),
                    desc: "Res".into(),
                    id: CTRL_ID_RESOLUTION,
                    old_val: res_1920,
                    val: res_1920,
                    modified: false,
                    control: Some(DisplayControlType::Radio(DisplayControlRadio {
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
            display_id: "M1".into(),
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
        app.displays.push(sample_display());
        app.handle_worker_event(WorkerEvent::ControlsLoaded {
            display_id: "M1".into(),
            controls: vec![DisplayControl {
                name: "Brightness".into(),
                desc: "Luminance".into(),
                id: 0x10,
                old_val: 75,
                val: 75,
                modified: false,
                control: Some(DisplayControlType::Bar(DisplayControlBar {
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
        assert_eq!(app.focus, FocusPane::DisplayList);

        app.move_focus_left();
        assert_eq!(app.focus, FocusPane::DisplayList);

        app.move_focus_right();
        assert_eq!(app.focus, FocusPane::ControlList);

        app.move_focus_right();
        assert_eq!(app.focus, FocusPane::ControlSetting);

        app.move_focus_right();
        assert_eq!(app.focus, FocusPane::ControlSetting);

        app.move_focus_left();
        assert_eq!(app.focus, FocusPane::ControlList);

        app.move_focus_left();
        assert_eq!(app.focus, FocusPane::DisplayList);
    }

    #[test]
    fn leaving_settings_discards_unapplied_radio_change() {
        let mut app = AppState::new();
        app.controls.push(DisplayControl {
            name: "Input Select".into(),
            desc: "Input".into(),
            id: 0x60,
            old_val: 15,
            val: 15,
            modified: false,
            control: Some(DisplayControlType::Radio(DisplayControlRadio {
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

        app.set_focus(FocusPane::ControlSetting);
        app.move_radio_down();
        assert_eq!(app.controls[0].val, 17);
        assert!(app.controls[0].modified);

        app.move_focus_left();
        assert_eq!(app.focus, FocusPane::ControlList);
        assert_eq!(app.controls[0].val, 15);
        assert!(!app.controls[0].modified);
        assert_eq!(app.radio_cursor, 0);
    }

    #[test]
    fn radio_move_up_down_selects_option_automatically() {
        let mut app = AppState::new();
        app.controls.push(DisplayControl {
            name: "Input Select".into(),
            desc: "Input".into(),
            id: 0x60,
            old_val: 15,
            val: 15,
            modified: false,
            control: Some(DisplayControlType::Radio(DisplayControlRadio {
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
        assert_eq!(app.focus, FocusPane::DisplayList);

        app.displays.push(sample_display());
        app.controls.push(DisplayControl {
            name: "Brightness".into(),
            desc: "Luminance".into(),
            id: 0x10,
            old_val: 75,
            val: 75,
            modified: false,
            control: Some(DisplayControlType::Bar(DisplayControlBar {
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
        assert_eq!(app.focus, FocusPane::DisplayList);
        assert!(!app.should_quit);

        app.handle_escape();
        assert!(app.should_quit);
    }
}
