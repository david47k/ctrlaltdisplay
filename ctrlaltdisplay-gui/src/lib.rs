#[cfg(windows)]
mod win32_app {
    use std::{
        collections::HashMap,
        mem,
        ptr::{null, null_mut},
        sync::mpsc::{self, Receiver, Sender},
        thread,
    };

    use ctrlaltdisplay_core::{
        get_display_controls, get_display_list, set_display_control, Display, DisplayControl,
        DisplayControlType, CTRL_ID_RESOLUTION, CTRL_ID_RESTORE_DEFAULTS,
    };
    use winapi::{
        shared::{
            minwindef::{DWORD, HINSTANCE, LPARAM, LRESULT, UINT, WPARAM},
            windef::{HBRUSH, HDC, HFONT, HMENU, HWND, RECT},
        },
        um::{
            commctrl::{
                InitCommonControlsEx, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, SBARS_SIZEGRIP,
                SB_SETTEXTW, STATUSCLASSNAME, TBM_GETPOS, TBM_SETPOS, TBM_SETRANGEMAX,
                TBM_SETRANGEMIN, TBS_AUTOTICKS, TBS_VERT, TRACKBAR_CLASS,
            },
            libloaderapi::GetModuleHandleW,
            wingdi::{
                CreateFontIndirectW, DeleteObject, SelectObject, SetBkColor, SetBkMode,
                SetTextColor, FW_BOLD, TRANSPARENT,
            },
            winuser::*,
        },
    };

    const APP_CLASS: &str = "CtrlAltDisplayNativeWindow";
    const APP_TITLE: &str = "CtrlAltDisplay";
    const TIMER_ID: usize = 1;
    const ID_DISPLAYS: i32 = 101;
    const ID_CONTROLS: i32 = 102;
    const ID_OPTIONS: i32 = 103;
    const ID_TRACKBAR: i32 = 104;
    const ID_VALUE: i32 = 105;
    const ID_DESCRIPTION: i32 = 106;
    const ID_INFORMATION: i32 = 107;
    const ID_APPLY: i32 = 108;
    const ID_REFRESH: i32 = 110;
    const ID_REVERT: i32 = 111;
    const ID_QUIT: i32 = 112;
    const ID_STATUS: i32 = 114;
    const ID_DISPLAYS_LABEL: i32 = 115;
    const ID_CONTROLS_LABEL: i32 = 116;
    const ID_SETTING_LABEL: i32 = 117;
    const ID_CONTROL_NAME: i32 = 118;

    enum WorkerCommand {
        LoadDisplays,
        LoadControls(Display),
        ApplyControl(Display, DisplayControl, u32),
        RevertControls(Display, Vec<(DisplayControl, u32)>),
    }

    enum WorkerEvent {
        DisplaysLoaded(Vec<Display>),
        ControlsLoaded {
            display_id: String,
            controls: Vec<DisplayControl>,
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

    #[derive(Default)]
    struct Controls {
        status: HWND,
        displays_label: HWND,
        controls_label: HWND,
        setting_label: HWND,
        control_name: HWND,
        displays: HWND,
        controls: HWND,
        options: HWND,
        trackbar: HWND,
        value: HWND,
        description: HWND,
        information: HWND,
        apply: HWND,
        refresh: HWND,
        revert: HWND,
        quit: HWND,
    }

    struct AppState {
        hwnd: HWND,
        controls_hwnd: Controls,
        displays: Vec<Display>,
        selected_display: usize,
        controls: Vec<DisplayControl>,
        selected_control: usize,
        initial_controls: HashMap<String, Vec<DisplayControl>>,
        busy: bool,
        status: String,
        worker_tx: Sender<WorkerCommand>,
        worker_rx: Receiver<WorkerEvent>,
        font: HFONT,
        bold_font: HFONT,
        focused_column: HWND,
    }

    impl AppState {
        fn new(font: HFONT, bold_font: HFONT) -> Self {
            let (worker_tx, worker_rx) = spawn_worker();
            Self {
                hwnd: null_mut(),
                controls_hwnd: Controls::default(),
                displays: Vec::new(),
                selected_display: 0,
                controls: Vec::new(),
                selected_control: 0,
                initial_controls: HashMap::new(),
                busy: true,
                status: "Loading displays...".into(),
                worker_tx,
                worker_rx,
                font,
                bold_font,
                focused_column: null_mut(),
            }
        }

        fn current_display(&self) -> Option<&Display> {
            self.displays.get(self.selected_display)
        }

        fn current_control(&self) -> Option<&DisplayControl> {
            self.controls.get(self.selected_control)
        }

        fn send(&mut self, command: WorkerCommand, status: String) {
            match self.worker_tx.send(command) {
                Ok(()) => {
                    self.busy = true;
                    self.status = status;
                }
                Err(error) => {
                    self.busy = false;
                    self.status = format!("Could not start operation: {error}");
                }
            }
            self.update_ui();
        }

        fn load_selected_display(&mut self) {
            self.controls.clear();
            self.selected_control = 0;
            if let Some(display) = self.current_display().cloned() {
                self.send(
                    WorkerCommand::LoadControls(display.clone()),
                    format!("Loading {}...", display.name),
                );
            } else {
                self.busy = false;
                self.status = "No displays detected".into();
                self.refresh_control_list();
                self.update_ui();
            }
        }

        fn select_display(&mut self, index: usize) {
            if index >= self.displays.len() || index == self.selected_display {
                return;
            }
            self.selected_display = index;
            self.load_selected_display();
        }

        fn select_control(&mut self, index: usize) {
            if index >= self.controls.len() || index == self.selected_control {
                return;
            }
            if let Some(previous) = self.controls.get_mut(self.selected_control) {
                if previous.modified {
                    previous.reset();
                }
            }
            self.selected_control = index;
            self.refresh_control_list();
            self.update_ui();
        }

        fn update_local_value(&mut self, val: u32) {
            if let Some(control) = self.controls.get_mut(self.selected_control) {
                control.set_local_val(val);
                self.refresh_control_list();
                self.update_ui();
            }
        }

        fn apply_selected(&mut self) {
            if self.busy {
                return;
            }
            let Some(display) = self.current_display().cloned() else {
                return;
            };
            let Some(control) = self.current_control().cloned() else {
                return;
            };
            if !control.modified && control.id != CTRL_ID_RESTORE_DEFAULTS {
                return;
            }
            self.send(
                WorkerCommand::ApplyControl(display, control.clone(), control.val),
                format!("Applying {}...", control.name),
            );
        }

        fn refresh_displays(&mut self) {
            if !self.busy {
                self.send(
                    WorkerCommand::LoadDisplays,
                    "Refreshing displays and controls...".into(),
                );
            }
        }

        fn can_revert(&self) -> bool {
            let Some(display) = self.current_display() else {
                return false;
            };
            let Some(snapshot) = self.initial_controls.get(&display.id) else {
                return false;
            };
            self.controls.iter().any(|control| {
                if control.id == CTRL_ID_RESTORE_DEFAULTS {
                    return control.modified;
                }
                if control.control.is_none() {
                    return false;
                }
                snapshot
                    .iter()
                    .find(|initial| initial.id == control.id)
                    .map(|initial| {
                        control.old_val != initial.old_val || control.val != initial.old_val
                    })
                    .unwrap_or(false)
            })
        }

        fn revert(&mut self) {
            if self.busy {
                return;
            }
            let Some(display) = self.current_display().cloned() else {
                return;
            };
            let Some(snapshot) = self.initial_controls.get(&display.id) else {
                self.status = "No initial control values are available".into();
                self.update_ui();
                return;
            };
            let snapshot = snapshot.clone();
            let mut hardware_reverts = Vec::new();
            let mut local_reverted = 0usize;
            for control in &mut self.controls {
                if control.id == CTRL_ID_RESTORE_DEFAULTS {
                    if control.modified {
                        control.reset();
                        local_reverted += 1;
                    }
                    continue;
                }
                if control.control.is_none() {
                    continue;
                }
                if let Some(initial) = snapshot.iter().find(|item| item.id == control.id) {
                    if control.old_val != initial.old_val {
                        hardware_reverts.push((initial.clone(), initial.old_val));
                    } else if control.val != initial.old_val || control.modified {
                        control.val = initial.old_val;
                        control.modified = false;
                        local_reverted += 1;
                    }
                }
            }
            hardware_reverts.sort_by_key(|(control, _)| control.id != CTRL_ID_RESOLUTION);
            self.refresh_control_list();
            self.update_ui();
            if !hardware_reverts.is_empty() {
                let count = hardware_reverts.len();
                self.send(
                    WorkerCommand::RevertControls(display, hardware_reverts),
                    format!("Reverting {count} control(s)..."),
                );
            } else if local_reverted > 0 {
                self.status = format!("Reverted {local_reverted} local change(s)");
                self.update_ui();
            } else {
                self.status = "Nothing to revert".into();
                self.update_ui();
            }
        }

        fn poll_worker(&mut self) {
            let mut changed = false;
            while let Ok(event) = self.worker_rx.try_recv() {
                changed = true;
                match event {
                    WorkerEvent::DisplaysLoaded(displays) => {
                        let previous_id = self.current_display().map(|display| display.id.clone());
                        self.displays = displays;
                        self.selected_display = previous_id
                            .as_deref()
                            .and_then(|id| {
                                self.displays.iter().position(|display| display.id == id)
                            })
                            .unwrap_or(0);
                        let selected_id = self.current_display().map(|display| display.id.as_str());
                        if selected_id != previous_id.as_deref() {
                            self.controls.clear();
                            self.selected_control = 0;
                        }
                        self.refresh_display_list();
                        if let Some(display) = self.current_display().cloned() {
                            self.busy = true;
                            self.status = format!(
                                "Loaded {} display(s); loading controls...",
                                self.displays.len()
                            );
                            if let Err(error) =
                                self.worker_tx.send(WorkerCommand::LoadControls(display))
                            {
                                self.busy = false;
                                self.status = format!("Could not load display controls: {error}");
                            }
                        } else {
                            self.controls.clear();
                            self.selected_control = 0;
                            self.busy = false;
                            self.status = "No displays detected".into();
                        }
                    }
                    WorkerEvent::ControlsLoaded {
                        display_id,
                        controls,
                    } => {
                        if self.current_display().map(|display| display.id.as_str())
                            == Some(display_id.as_str())
                        {
                            let previous_id = self.current_control().map(|control| control.id);
                            self.initial_controls
                                .entry(display_id)
                                .or_insert_with(|| controls.clone());
                            self.controls = controls;
                            self.selected_control = previous_id
                                .and_then(|id| {
                                    self.controls.iter().position(|control| control.id == id)
                                })
                                .unwrap_or(0);
                            self.busy = false;
                            self.status = format!("Loaded {} controls", self.controls.len());
                            self.refresh_control_list();
                        }
                    }
                    WorkerEvent::ControlApplied {
                        display_id,
                        control_id,
                        applied_val,
                    } => {
                        if self.current_display().map(|display| display.id.as_str())
                            == Some(display_id.as_str())
                        {
                            if let Some(slot) =
                                self.controls.iter_mut().find(|item| item.id == control_id)
                            {
                                slot.val = applied_val;
                                slot.mark_applied();
                                self.status = format!("Applied {} = {}", slot.name, applied_val);
                            }
                            if control_id == CTRL_ID_RESOLUTION {
                                if let Some(display) = self.current_display().cloned() {
                                    self.busy = true;
                                    self.status =
                                        "Resolution changed; reloading controls...".into();
                                    if let Err(error) =
                                        self.worker_tx.send(WorkerCommand::LoadControls(display))
                                    {
                                        self.busy = false;
                                        self.status = format!("Could not reload controls: {error}");
                                    }
                                }
                            } else {
                                self.busy = false;
                            }
                            self.refresh_control_list();
                        }
                    }
                    WorkerEvent::ControlsReverted {
                        display_id,
                        reverted,
                        error,
                        reload_controls,
                    } => {
                        if self.current_display().map(|display| display.id.as_str())
                            == Some(display_id.as_str())
                        {
                            for (control_id, applied_val) in &reverted {
                                if let Some(slot) =
                                    self.controls.iter_mut().find(|item| item.id == *control_id)
                                {
                                    slot.val = *applied_val;
                                    slot.mark_applied();
                                }
                            }
                            if let Some(error) = error {
                                self.busy = false;
                                self.status = format!("Revert error: {error}");
                            } else if reload_controls {
                                if let Some(display) = self.current_display().cloned() {
                                    self.busy = true;
                                    self.status = "Reverted controls; reloading...".into();
                                    if let Err(error) =
                                        self.worker_tx.send(WorkerCommand::LoadControls(display))
                                    {
                                        self.busy = false;
                                        self.status = format!("Could not reload controls: {error}");
                                    }
                                }
                            } else {
                                self.busy = false;
                                self.status = format!("Reverted {} control(s)", reverted.len());
                            }
                            self.refresh_control_list();
                        }
                    }
                    WorkerEvent::Error(error) => {
                        self.busy = false;
                        self.status = format!("Error: {error}");
                    }
                }
            }
            if changed {
                self.update_ui();
            }
        }

        fn refresh_display_list(&self) {
            unsafe {
                let list = self.controls_hwnd.displays;
                SendMessageW(list, LB_RESETCONTENT, 0, 0);
                for display in &self.displays {
                    add_list_item(list, &format!("{} - {}", display.name, display.pnp_id));
                }
                if !self.displays.is_empty() {
                    SendMessageW(list, LB_SETCURSEL, self.selected_display, 0);
                }
            }
        }

        fn refresh_control_list(&self) {
            unsafe {
                let list = self.controls_hwnd.controls;
                SendMessageW(list, LB_RESETCONTENT, 0, 0);
                for control in &self.controls {
                    let modified = if control.modified { " *" } else { "" };
                    add_list_item(list, &format!("{}{modified}", control.name));
                }
                if !self.controls.is_empty() {
                    SendMessageW(list, LB_SETCURSEL, self.selected_control, 0);
                }
            }
        }

        fn update_ui(&self) {
            unsafe {
                let handles = &self.controls_hwnd;
                set_status_text(handles.status, &self.status);
                let selected = self.current_control();
                if let Some(control) = selected {
                    let modified = if control.modified { "  [Modified]" } else { "" };
                    set_text(
                        handles.control_name,
                        &format!("{}{}", control.name, modified),
                    );
                    set_text(handles.description, &control.desc);
                    ShowWindow(
                        handles.description,
                        if control.desc.is_empty() {
                            SW_HIDE
                        } else {
                            SW_SHOW
                        },
                    );
                    let is_radio = matches!(control.control, Some(DisplayControlType::Radio(_)));
                    let is_bar = matches!(control.control, Some(DisplayControlType::Bar(_)));
                    ShowWindow(handles.options, if is_radio { SW_SHOW } else { SW_HIDE });
                    ShowWindow(handles.trackbar, if is_bar { SW_SHOW } else { SW_HIDE });
                    ShowWindow(handles.value, if is_bar { SW_SHOW } else { SW_HIDE });
                    ShowWindow(
                        handles.information,
                        if control.control.is_none() {
                            SW_SHOW
                        } else {
                            SW_HIDE
                        },
                    );
                    if let Some(display) = self.current_display() {
                        let info = format!(
                            "Model:  {}\r\nManufacturer:  {}\r\nPnP ID:  {}\r\nDisplay:  {}\r\nCommunication:  {}\r\nSerial:  {}",
                            display.name,
                            display.manufacturer,
                            display.pnp_id,
                            display.gdi_device_name,
                            display.comm_method,
                            display.serial_number.as_deref().unwrap_or("Unknown")
                        );
                        set_text(handles.information, &info);
                    }
                    match &control.control {
                        Some(DisplayControlType::Radio(radio)) => {
                            SendMessageW(handles.options, LB_RESETCONTENT, 0, 0);
                            for option in &radio.radio_control_options {
                                add_list_item(handles.options, &option.name);
                            }
                            if let Some(index) = radio
                                .radio_control_options
                                .iter()
                                .position(|option| option.id == control.val)
                            {
                                SendMessageW(handles.options, LB_SETCURSEL, index, 0);
                            } else {
                                SendMessageW(handles.options, LB_SETCURSEL, usize::MAX, 0);
                            }
                        }
                        Some(DisplayControlType::Bar(bar)) => {
                            SendMessageW(
                                handles.trackbar,
                                TBM_SETRANGEMIN,
                                1,
                                bar.min.min(i32::MAX as u32) as isize,
                            );
                            SendMessageW(
                                handles.trackbar,
                                TBM_SETRANGEMAX,
                                1,
                                bar.max.min(i32::MAX as u32) as isize,
                            );
                            SendMessageW(
                                handles.trackbar,
                                TBM_SETPOS,
                                1,
                                reverse_trackbar_value(bar.min, bar.max, control.val)
                                    .min(i32::MAX as u32) as isize,
                            );
                            set_text(
                                handles.value,
                                &format!(
                                    "Value: {}    Range: {} - {}",
                                    control.val, bar.min, bar.max
                                ),
                            );
                        }
                        None => {}
                    }
                } else {
                    set_text(handles.control_name, "No control selected");
                    set_text(handles.description, "");
                    ShowWindow(handles.description, SW_HIDE);
                    set_text(handles.information, "");
                    ShowWindow(handles.options, SW_HIDE);
                    ShowWindow(handles.trackbar, SW_HIDE);
                    ShowWindow(handles.value, SW_HIDE);
                    ShowWindow(handles.information, SW_HIDE);
                }
                for control in [
                    handles.displays,
                    handles.controls,
                    handles.apply,
                    handles.refresh,
                    handles.revert,
                    handles.quit,
                ] {
                    InvalidateRect(control, null(), 1);
                }
            }
        }

        unsafe fn update_focus_styles(&mut self) {
            let focus = GetFocus();
            let handles = &self.controls_hwnd;
            let focused_column = if focus == handles.displays {
                handles.displays_label
            } else if focus == handles.controls {
                handles.controls_label
            } else if is_setting_focus(self, focus) {
                handles.setting_label
            } else {
                null_mut()
            };

            if focused_column != self.focused_column {
                for (label, font) in [
                    (
                        handles.displays_label,
                        if focused_column == handles.displays_label {
                            self.bold_font
                        } else {
                            self.font
                        },
                    ),
                    (
                        handles.controls_label,
                        if focused_column == handles.controls_label {
                            self.bold_font
                        } else {
                            self.font
                        },
                    ),
                    (
                        handles.setting_label,
                        if focused_column == handles.setting_label {
                            self.bold_font
                        } else {
                            self.font
                        },
                    ),
                ] {
                    SendMessageW(label, WM_SETFONT, font as WPARAM, 1);
                }
                self.focused_column = focused_column;
            }
        }
    }

    impl Drop for AppState {
        fn drop(&mut self) {
            unsafe {
                if !self.font.is_null() {
                    DeleteObject(self.font as _);
                }
                if !self.bold_font.is_null() {
                    DeleteObject(self.bold_font as _);
                }
            }
        }
    }

    fn spawn_worker() -> (Sender<WorkerCommand>, Receiver<WorkerEvent>) {
        let (command_tx, command_rx) = mpsc::channel::<WorkerCommand>();
        let (event_tx, event_rx) = mpsc::channel::<WorkerEvent>();
        thread::spawn(move || {
            while let Ok(command) = command_rx.recv() {
                match command {
                    WorkerCommand::LoadDisplays => match get_display_list() {
                        Ok(displays) => {
                            let _ = event_tx.send(WorkerEvent::DisplaysLoaded(displays));
                        }
                        Err(error) => {
                            let _ = event_tx.send(WorkerEvent::Error(error.to_string()));
                        }
                    },
                    WorkerCommand::LoadControls(display) => match get_display_controls(&display) {
                        Ok(controls) => {
                            let _ = event_tx.send(WorkerEvent::ControlsLoaded {
                                display_id: display.id,
                                controls,
                            });
                        }
                        Err(error) => {
                            let _ = event_tx.send(WorkerEvent::Error(error.to_string()));
                        }
                    },
                    WorkerCommand::ApplyControl(display, control, val) => {
                        match set_display_control(&display, &control, val) {
                            Ok(_updated) if control.id == CTRL_ID_RESTORE_DEFAULTS => {
                                match get_display_controls(&display) {
                                    Ok(controls) => {
                                        let _ = event_tx.send(WorkerEvent::ControlsLoaded {
                                            display_id: display.id,
                                            controls,
                                        });
                                    }
                                    Err(error) => {
                                        let _ = event_tx.send(WorkerEvent::Error(format!(
                                            "Restore Defaults was applied but controls could not be refreshed: {error}"
                                        )));
                                    }
                                }
                            }
                            Ok(updated) => {
                                let _ = event_tx.send(WorkerEvent::ControlApplied {
                                    display_id: display.id,
                                    control_id: control.id,
                                    applied_val: updated.val,
                                });
                            }
                            Err(error) => {
                                let _ = event_tx.send(WorkerEvent::Error(error.to_string()));
                            }
                        }
                    }
                    WorkerCommand::RevertControls(display, items) => {
                        let mut reverted = Vec::new();
                        let mut first_error = None;
                        let mut reload_controls = false;
                        for (control, value) in items {
                            match set_display_control(&display, &control, value) {
                                Ok(_) => {
                                    if control.id == CTRL_ID_RESOLUTION {
                                        reload_controls = true;
                                    }
                                    reverted.push((control.id, value));
                                }
                                Err(error) => {
                                    if first_error.is_none() {
                                        first_error = Some(format!("{}: {error}", control.name));
                                    }
                                }
                            }
                        }
                        let _ = event_tx.send(WorkerEvent::ControlsReverted {
                            display_id: display.id,
                            reverted,
                            error: first_error,
                            reload_controls,
                        });
                    }
                }
            }
        });
        (command_tx, event_rx)
    }

    pub fn run() -> Result<(), String> {
        unsafe {
            let instance = GetModuleHandleW(null());
            if instance.is_null() {
                return Err("Could not retrieve the application instance.".into());
            }
            let common_controls = INITCOMMONCONTROLSEX {
                dwSize: mem::size_of::<INITCOMMONCONTROLSEX>() as DWORD,
                dwICC: ICC_BAR_CLASSES,
            };
            if InitCommonControlsEx(&common_controls) == 0 {
                return Err("Could not initialize the Windows trackbar control.".into());
            }

            let class_name = wide(APP_CLASS);
            let window_class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: GetSysColorBrush(COLOR_WINDOW),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
            };
            if RegisterClassW(&window_class) == 0 {
                return Err("Could not register the application window class.".into());
            }

            let (font, bold_font) = system_message_fonts()?;
            let state = Box::into_raw(Box::new(AppState::new(font, bold_font)));
            let title = wide(APP_TITLE);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1120,
                700,
                null_mut(),
                null_mut(),
                instance,
                state.cast(),
            );
            if hwnd.is_null() {
                drop(Box::from_raw(state));
                return Err("Could not create the application window.".into());
            }
            ShowWindow(hwnd, SW_SHOW);
            SetFocus((*state).controls_hwnd.displays);
            (*state).update_focus_styles();
            UpdateWindow(hwnd);

            let mut message = mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                if process_keyboard_message(hwnd, &mut *state, &message) {
                    (*state).update_focus_styles();
                    continue;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            drop(Box::from_raw(state));
        }
        Ok(())
    }

    unsafe fn process_keyboard_message(hwnd: HWND, state: &mut AppState, message: &MSG) -> bool {
        if message.message != WM_KEYDOWN
            || (message.hwnd != hwnd && IsChild(hwnd, message.hwnd) == 0)
        {
            return false;
        }

        match message.wParam {
            key if key == b'R' as WPARAM || key == VK_F5 as WPARAM => {
                SendMessageW(hwnd, WM_COMMAND, ID_REFRESH as WPARAM, 0);
                true
            }
            key if key == b'V' as WPARAM => {
                SendMessageW(hwnd, WM_COMMAND, ID_REVERT as WPARAM, 0);
                true
            }
            key if key == b'Q' as WPARAM => {
                DestroyWindow(hwnd);
                true
            }
            key if key == VK_TAB as WPARAM => {
                let focus = GetFocus();
                let previous = GetKeyState(VK_SHIFT) < 0;
                let next = GetNextDlgTabItem(hwnd, focus, previous as i32);
                if !next.is_null() {
                    SetFocus(next);
                }
                true
            }
            key if key == VK_LEFT as WPARAM => {
                let focus = GetFocus();
                if focus == state.controls_hwnd.controls {
                    SetFocus(state.controls_hwnd.displays);
                } else if is_setting_focus(state, focus) {
                    SetFocus(state.controls_hwnd.controls);
                } else if focus != state.controls_hwnd.displays {
                    return false;
                }
                true
            }
            key if key == VK_RIGHT as WPARAM => {
                let focus = GetFocus();
                if focus == state.controls_hwnd.displays {
                    SetFocus(state.controls_hwnd.controls);
                } else if focus == state.controls_hwnd.controls {
                    SetFocus(setting_focus(state));
                } else if !is_setting_focus(state, focus) {
                    return false;
                }
                true
            }
            key if key == VK_RETURN as WPARAM => {
                let focus = GetFocus();
                if focus == state.controls_hwnd.displays {
                    if !state.displays.is_empty() {
                        SetFocus(state.controls_hwnd.controls);
                    }
                    true
                } else if focus == state.controls_hwnd.controls {
                    if !state.controls.is_empty() {
                        SetFocus(setting_focus(state));
                    }
                    true
                } else if is_setting_focus(state, focus) {
                    SendMessageW(hwnd, WM_COMMAND, ID_APPLY as WPARAM, 0);
                    true
                } else {
                    false
                }
            }
            key if key == VK_ESCAPE as WPARAM => {
                let focus = GetFocus();
                if focus == state.controls_hwnd.displays {
                    DestroyWindow(hwnd);
                    true
                } else if focus == state.controls_hwnd.controls {
                    SetFocus(state.controls_hwnd.displays);
                    true
                } else if is_setting_focus(state, focus) {
                    if let Some(control) = state.controls.get_mut(state.selected_control) {
                        if control.modified {
                            control.reset();
                            state.refresh_control_list();
                            state.update_ui();
                        }
                    }
                    SetFocus(state.controls_hwnd.controls);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn is_setting_focus(state: &AppState, focus: HWND) -> bool {
        focus == state.controls_hwnd.options
            || focus == state.controls_hwnd.trackbar
            || focus == state.controls_hwnd.information
            || focus == state.controls_hwnd.apply
    }

    fn setting_focus(state: &AppState) -> HWND {
        match state.current_control().map(|control| &control.control) {
            Some(Some(DisplayControlType::Radio(_))) => state.controls_hwnd.options,
            Some(Some(DisplayControlType::Bar(_))) => state.controls_hwnd.trackbar,
            Some(None) => state.controls_hwnd.information,
            None => state.controls_hwnd.apply,
        }
    }

    pub fn show_error(message: &str) {
        unsafe {
            let message = wide(message);
            let title = wide(APP_TITLE);
            MessageBoxW(
                null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    unsafe fn system_message_fonts() -> Result<(HFONT, HFONT), String> {
        let mut metrics: NONCLIENTMETRICSW = mem::zeroed();
        metrics.cbSize = mem::size_of::<NONCLIENTMETRICSW>() as UINT;
        if SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
            0,
        ) == 0
        {
            return Err("Could not read the Windows default application font.".into());
        }
        let font = CreateFontIndirectW(&metrics.lfMessageFont);
        if font.is_null() {
            return Err("Could not create the Windows default application font.".into());
        }
        metrics.lfMessageFont.lfWeight = FW_BOLD;
        let bold_font = CreateFontIndirectW(&metrics.lfMessageFont);
        if bold_font.is_null() {
            DeleteObject(font as _);
            return Err("Could not create the bold Windows application font.".into());
        }
        Ok((font, bold_font))
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: UINT,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_NCCREATE {
            let create = lparam as *const CREATESTRUCTW;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
        }
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if state_ptr.is_null() {
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        let state = &mut *state_ptr;
        match message {
            WM_CREATE => {
                state.hwnd = hwnd;
                create_controls(state);
                SetTimer(hwnd, TIMER_ID, 50, None);
                state.send(WorkerCommand::LoadDisplays, "Loading displays...".into());
                0
            }
            WM_SIZE => {
                if wparam != SIZE_MINIMIZED as WPARAM {
                    layout_controls(
                        state,
                        loword(lparam as usize) as i32,
                        hiword(lparam as usize) as i32,
                    );
                }
                0
            }
            WM_COMMAND => {
                handle_command(state, wparam);
                0
            }
            WM_DRAWITEM => {
                if draw_action_button(state, lparam) {
                    1
                } else {
                    DefWindowProcW(hwnd, message, wparam, lparam)
                }
            }
            WM_CTLCOLORBTN => control_color(wparam as HDC, COLOR_BTNTEXT, COLOR_BTNFACE) as LRESULT,
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC => {
                let control = lparam as HWND;
                let dim = state.busy
                    && (control == state.controls_hwnd.displays
                        || control == state.controls_hwnd.controls);
                control_color(
                    wparam as HDC,
                    if dim {
                        COLOR_GRAYTEXT
                    } else {
                        COLOR_WINDOWTEXT
                    },
                    if dim { COLOR_BTNFACE } else { COLOR_WINDOW },
                ) as LRESULT
            }
            WM_HSCROLL | WM_VSCROLL => {
                if lparam as HWND == state.controls_hwnd.trackbar && !state.busy {
                    let pos = SendMessageW(state.controls_hwnd.trackbar, TBM_GETPOS, 0, 0);
                    if pos >= 0 {
                        let range =
                            state
                                .current_control()
                                .and_then(|control| match &control.control {
                                    Some(DisplayControlType::Bar(bar)) => Some((bar.min, bar.max)),
                                    _ => None,
                                });
                        if let Some((min, max)) = range {
                            state.update_local_value(reverse_trackbar_value(min, max, pos as u32));
                        }
                    }
                }
                0
            }
            WM_TIMER if wparam == TIMER_ID => {
                state.poll_worker();
                state.update_focus_styles();
                0
            }
            WM_GETMINMAXINFO => {
                let info = lparam as *mut MINMAXINFO;
                (*info).ptMinTrackSize.x = 640;
                (*info).ptMinTrackSize.y = 480;
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                KillTimer(hwnd, TIMER_ID);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }

    unsafe fn create_controls(state: &mut AppState) {
        let parent = state.hwnd;
        let mut handles = Controls::default();
        handles.status = child(parent, STATUSCLASSNAME, "", ID_STATUS, SBARS_SIZEGRIP);
        handles.displays_label = child(parent, "STATIC", "Displays", ID_DISPLAYS_LABEL, SS_LEFT);
        handles.controls_label = child(parent, "STATIC", "Controls", ID_CONTROLS_LABEL, SS_LEFT);
        handles.setting_label = child(parent, "STATIC", "Setting", ID_SETTING_LABEL, SS_LEFT);
        handles.control_name = child(
            parent,
            "STATIC",
            "No control selected",
            ID_CONTROL_NAME,
            SS_LEFT,
        );
        handles.displays = child(
            parent,
            "LISTBOX",
            "",
            ID_DISPLAYS,
            LBS_NOTIFY | WS_VSCROLL | WS_BORDER | WS_TABSTOP,
        );
        handles.controls = child(
            parent,
            "LISTBOX",
            "",
            ID_CONTROLS,
            LBS_NOTIFY | WS_VSCROLL | WS_BORDER | WS_TABSTOP,
        );
        handles.options = child(
            parent,
            "LISTBOX",
            "",
            ID_OPTIONS,
            LBS_NOTIFY | WS_VSCROLL | WS_BORDER | WS_TABSTOP,
        );
        handles.trackbar = child(
            parent,
            TRACKBAR_CLASS,
            "",
            ID_TRACKBAR,
            TBS_AUTOTICKS | TBS_VERT | WS_TABSTOP,
        );
        handles.value = child(parent, "STATIC", "", ID_VALUE, SS_LEFT);
        handles.description = child(parent, "STATIC", "", ID_DESCRIPTION, SS_LEFT);
        handles.information = child(
            parent,
            "EDIT",
            "",
            ID_INFORMATION,
            ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_BORDER | WS_TABSTOP,
        );
        handles.apply = child(
            parent,
            "BUTTON",
            "Apply [Enter]",
            ID_APPLY,
            BS_OWNERDRAW | WS_TABSTOP,
        );
        handles.refresh = child(
            parent,
            "BUTTON",
            "Refresh [R]",
            ID_REFRESH,
            BS_OWNERDRAW | WS_TABSTOP,
        );
        handles.revert = child(
            parent,
            "BUTTON",
            "Revert [V]",
            ID_REVERT,
            BS_OWNERDRAW | WS_TABSTOP,
        );
        handles.quit = child(
            parent,
            "BUTTON",
            "Quit [Q]",
            ID_QUIT,
            BS_OWNERDRAW | WS_TABSTOP,
        );
        for control in [
            handles.status,
            handles.displays_label,
            handles.controls_label,
            handles.setting_label,
            handles.control_name,
            handles.displays,
            handles.controls,
            handles.options,
            handles.trackbar,
            handles.value,
            handles.description,
            handles.information,
            handles.apply,
            handles.refresh,
            handles.revert,
            handles.quit,
        ] {
            SendMessageW(control, WM_SETFONT, state.font as WPARAM, 1);
        }
        state.controls_hwnd = handles;
        ShowWindow(state.controls_hwnd.options, SW_HIDE);
        ShowWindow(state.controls_hwnd.trackbar, SW_HIDE);
        ShowWindow(state.controls_hwnd.value, SW_HIDE);
        ShowWindow(state.controls_hwnd.information, SW_HIDE);
        layout_controls(state, 1120, 700);
        state.update_ui();
    }

    unsafe fn child(parent: HWND, class_name: &str, title: &str, id: i32, style: DWORD) -> HWND {
        let class_name = wide(class_name);
        let title = wide(title);
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            parent,
            id as usize as HMENU,
            GetModuleHandleW(null()),
            null_mut(),
        )
    }

    unsafe fn layout_controls(state: &AppState, width: i32, height: i32) {
        if state.controls_hwnd.status.is_null() {
            return;
        }
        let c = &state.controls_hwnd;
        let pad = 14;
        let gap = 14;
        let footer_height = 50;
        let status_height = 24;
        let content_top = 14;
        let content_bottom = height - status_height - footer_height - 12;
        let content_height = (content_bottom - content_top).max(0);
        let first_width = ((width - pad * 2 - gap * 2) as f32 * 0.26) as i32;
        let second_width = ((width - pad * 2 - gap * 2) as f32 * 0.30) as i32;
        let third_width = width - pad * 2 - gap * 2 - first_width - second_width;
        let first_x = pad;
        let second_x = first_x + first_width + gap;
        let third_x = second_x + second_width + gap;
        let label_height = 24;
        let list_y = content_top + label_height;
        let list_height = content_height - label_height;

        MoveWindow(
            c.displays_label,
            first_x,
            content_top,
            first_width,
            label_height,
            1,
        );
        MoveWindow(
            c.controls_label,
            second_x,
            content_top,
            second_width,
            label_height,
            1,
        );
        MoveWindow(
            c.setting_label,
            third_x,
            content_top,
            third_width,
            label_height,
            1,
        );
        MoveWindow(c.displays, first_x, list_y, first_width, list_height, 1);
        MoveWindow(c.controls, second_x, list_y, second_width, list_height, 1);
        MoveWindow(c.control_name, third_x, list_y, third_width, 28, 1);
        let apply_top = content_bottom - 38;
        let description_height = 96;
        let description_gap = 8;
        let description_top = apply_top - description_height - description_gap;
        let options_top = list_y + 42;
        let options_bottom = description_top - description_gap;
        MoveWindow(
            c.options,
            third_x,
            options_top,
            third_width,
            (options_bottom - options_top).max(0),
            1,
        );
        MoveWindow(
            c.trackbar,
            third_x + 8,
            options_top,
            48,
            (options_bottom - options_top).max(0),
            1,
        );
        MoveWindow(
            c.value,
            third_x + 64,
            options_top + 8,
            (third_width - 64).max(0),
            24,
            1,
        );
        MoveWindow(c.information, third_x, list_y + 42, third_width, 180, 1);
        MoveWindow(
            c.description,
            third_x,
            description_top,
            third_width,
            description_height,
            1,
        );
        MoveWindow(c.apply, third_x + third_width - 110, apply_top, 110, 30, 1);
        let button_y = height - status_height - footer_height + 8;
        MoveWindow(c.refresh, pad, button_y, 142, 30, 1);
        MoveWindow(c.revert, pad + 152, button_y, 90, 30, 1);
        MoveWindow(c.quit, width - pad - 100, button_y, 100, 30, 1);
        MoveWindow(c.status, 0, height - status_height, width, status_height, 1);
        RedrawWindow(
            state.hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }

    unsafe fn handle_command(state: &mut AppState, wparam: WPARAM) {
        let id = loword(wparam);
        let notification = hiword(wparam);
        match id as i32 {
            ID_DISPLAYS if notification == LBN_SELCHANGE as u16 && !state.busy => {
                let selected = SendMessageW(state.controls_hwnd.displays, LB_GETCURSEL, 0, 0);
                if selected >= 0 {
                    state.select_display(selected as usize);
                }
            }
            ID_CONTROLS if notification == LBN_SELCHANGE as u16 && !state.busy => {
                let selected = SendMessageW(state.controls_hwnd.controls, LB_GETCURSEL, 0, 0);
                if selected >= 0 {
                    state.select_control(selected as usize);
                }
            }
            ID_OPTIONS if notification == LBN_SELCHANGE as u16 && !state.busy => {
                let selected = SendMessageW(state.controls_hwnd.options, LB_GETCURSEL, 0, 0);
                if selected >= 0 {
                    if let Some(DisplayControl {
                        control: Some(DisplayControlType::Radio(radio)),
                        ..
                    }) = state.controls.get(state.selected_control)
                    {
                        if let Some(option) = radio.radio_control_options.get(selected as usize) {
                            state.update_local_value(option.id);
                        }
                    }
                }
            }
            ID_APPLY if notification == BN_CLICKED as u16 => state.apply_selected(),
            ID_REFRESH if notification == BN_CLICKED as u16 => state.refresh_displays(),
            ID_REVERT if notification == BN_CLICKED as u16 => state.revert(),
            ID_QUIT if notification == BN_CLICKED as u16 => {
                DestroyWindow(state.hwnd);
            }
            _ => {}
        }
    }

    unsafe fn add_list_item(hwnd: HWND, value: &str) {
        let text = wide(value);
        SendMessageW(hwnd, LB_ADDSTRING, 0, text.as_ptr() as LPARAM);
    }

    unsafe fn draw_action_button(state: &AppState, lparam: LPARAM) -> bool {
        if lparam == 0 {
            return false;
        }
        let item = &mut *(lparam as *mut DRAWITEMSTRUCT);
        let id = item.CtlID as i32;
        let (label, visually_disabled) = match id {
            ID_APPLY => (
                "Apply [Enter]",
                state.busy
                    || !state.current_control().map_or(false, |control| {
                        control.modified || control.id == CTRL_ID_RESTORE_DEFAULTS
                    }),
            ),
            ID_REFRESH => ("Refresh [R]", state.busy),
            ID_REVERT => ("Revert [V]", state.busy || !state.can_revert()),
            ID_QUIT => ("Quit [Q]", false),
            _ => return false,
        };

        let mut frame = RECT {
            left: item.rcItem.left,
            top: item.rcItem.top,
            right: item.rcItem.right,
            bottom: item.rcItem.bottom,
        };
        let mut frame_state = DFCS_BUTTONPUSH;
        if visually_disabled {
            frame_state |= DFCS_INACTIVE;
        } else if item.itemState & ODS_SELECTED != 0 {
            frame_state |= DFCS_PUSHED;
        }
        DrawFrameControl(item.hDC, &mut frame, DFC_BUTTON, frame_state);

        let mut text_rect = RECT {
            left: item.rcItem.left + 5,
            top: item.rcItem.top + 2,
            right: item.rcItem.right - 5,
            bottom: item.rcItem.bottom - 2,
        };
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(
            item.hDC,
            GetSysColor(if visually_disabled {
                COLOR_GRAYTEXT
            } else {
                COLOR_BTNTEXT
            }),
        );
        let font = if item.itemState & ODS_FOCUS != 0 {
            state.bold_font
        } else {
            state.font
        };
        let previous_font = SelectObject(item.hDC, font as _);
        let text = wide(label);
        DrawTextW(
            item.hDC,
            text.as_ptr(),
            -1,
            &mut text_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(item.hDC, previous_font);
        if item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0 {
            let mut focus_rect = RECT {
                left: item.rcItem.left + 4,
                top: item.rcItem.top + 4,
                right: item.rcItem.right - 4,
                bottom: item.rcItem.bottom - 4,
            };
            DrawFocusRect(item.hDC, &mut focus_rect);
        }
        true
    }

    unsafe fn control_color(dc: HDC, text_color: i32, background_color: i32) -> HBRUSH {
        SetTextColor(dc, GetSysColor(text_color));
        SetBkColor(dc, GetSysColor(background_color));
        GetSysColorBrush(background_color)
    }

    unsafe fn set_text(hwnd: HWND, value: &str) {
        if !hwnd.is_null() {
            let text = wide(value);
            SetWindowTextW(hwnd, text.as_ptr());
        }
    }

    unsafe fn set_status_text(hwnd: HWND, value: &str) {
        if !hwnd.is_null() {
            let text = wide(value);
            SendMessageW(hwnd, SB_SETTEXTW, 0, text.as_ptr() as LPARAM);
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }

    fn reverse_trackbar_value(min: u32, max: u32, value: u32) -> u32 {
        if min >= max {
            return min;
        }
        max - (value.clamp(min, max) - min)
    }

    fn loword(value: usize) -> u16 {
        (value & 0xffff) as u16
    }

    fn hiword(value: usize) -> u16 {
        ((value >> 16) & 0xffff) as u16
    }

    #[allow(dead_code)]
    fn _keep_types(_: LPARAM, _: LRESULT, _: HINSTANCE) {}

    #[cfg(test)]
    mod tests {
        use super::reverse_trackbar_value;

        #[test]
        fn trackbar_mapping_reverses_the_value_range() {
            assert_eq!(reverse_trackbar_value(0, 100, 0), 100);
            assert_eq!(reverse_trackbar_value(0, 100, 100), 0);
            assert_eq!(reverse_trackbar_value(20, 80, 35), 65);
            assert_eq!(reverse_trackbar_value(10, 10, 10), 10);
        }
    }
}

#[cfg(windows)]
pub fn run() -> Result<(), String> {
    win32_app::run()
}

#[cfg(windows)]
pub fn show_error(message: &str) {
    win32_app::show_error(message);
}

#[cfg(not(windows))]
pub fn run() -> Result<(), String> {
    Err("The GUI is only available on Windows.".into())
}

#[cfg(not(windows))]
pub fn show_error(message: &str) {
    eprintln!("{message}");
}
