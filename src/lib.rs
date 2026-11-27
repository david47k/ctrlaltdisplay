use ctrlaltdisplay_core::{
    get_display_controls, get_display_list, set_display_control, Display, DisplayControl,
    DisplayControlType,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Gui,
    Tui,
}

enum DisplaySelector {
    Pnp(String),
    Gdi(String),
}

#[derive(Default)]
struct CliOptions {
    help: bool,
    mode: Option<Mode>,
    set_control: Option<(String, String)>,
    get_control: Option<String>,
    get_control_list: bool,
    display: Option<DisplaySelector>,
}

fn parse_arguments(args: &[String]) -> Result<CliOptions, String> {
    let mut options = CliOptions::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        index += 1;
        match argument {
            "--help" => {
                options.help = true;
                return Ok(options);
            }
            "--gui" => set_mode(&mut options.mode, Mode::Gui)?,
            "--tui" => set_mode(&mut options.mode, Mode::Tui)?,
            "--debug" => {}
            "--set-control" => {
                if options.set_control.is_some() {
                    return Err("--set-control may only be specified once.".into());
                }
                let name = take_value(args, &mut index, "control name")?;
                let value = take_value(args, &mut index, "control value")?;
                options.set_control = Some((name, value));
            }
            "--get-control" => {
                if options.get_control.is_some() {
                    return Err("--get-control may only be specified once.".into());
                }
                options.get_control = Some(take_value(args, &mut index, "control name")?);
            }
            "--list-controls" => {
                if options.get_control_list {
                    return Err("--list-controls may only be specified once.".into());
                }
                options.get_control_list = true;
            }
            "--display-pnp" => {
                let pnp_id = take_value(args, &mut index, "PnP ID")?;
                set_display_selector(&mut options.display, DisplaySelector::Pnp(pnp_id))?;
            }
            "--display" => {
                let gdi_device = take_value(args, &mut index, "display device name")?;
                set_display_selector(&mut options.display, DisplaySelector::Gdi(gdi_device))?;
            }
            _ => return Err(format!("Unknown command-line argument: {argument}")),
        }
    }

    let operations = options.set_control.is_some() as u8
        + options.get_control.is_some() as u8
        + options.get_control_list as u8;
    if operations > 1 {
        return Err("Choose only one control operation.".into());
    }
    if options.display.is_some() && operations == 0 {
        return Err("--display and --display-pnp require a control operation.".into());
    }
    Ok(options)
}

const HELP_TEXT: &str = "\
Usage: ctrlaltdisplay [OPTIONS]

Options:
  --help                              Display this help and exit
  --gui                               Use the native Windows GUI
  --tui                               Use the terminal UI
  --debug                             Show additional TUI diagnostics
  --set-control \"NAME\" \"VALUE\"        Set one display control
  --get-control \"NAME\"                Show a control's current and possible values
  --list-controls                     List controls for a display
  --display-pnp \"PNP_ID\"              Select a display by PnP ID
  --display \"DISPLAY_NAME\"            Select a display by display name, e.g. \\\\.\\DISPLAY1

Control operations can be combined with one display selector. Without a selector,
the first detected display is used. Only one control operation may be specified.";

fn set_mode(current: &mut Option<Mode>, next: Mode) -> Result<(), String> {
    if current.map_or(false, |current| current != next) {
        return Err("Choose only one of --gui or --tui.".into());
    }
    *current = Some(next);
    Ok(())
}

fn set_display_selector(
    current: &mut Option<DisplaySelector>,
    next: DisplaySelector,
) -> Result<(), String> {
    if current.is_some() {
        return Err("Specify only one of --display-pnp or --display.".into());
    }
    *current = Some(next);
    Ok(())
}

fn take_value(args: &[String], index: &mut usize, label: &str) -> Result<String, String> {
    let value = args
        .get(*index)
        .filter(|value| !value.starts_with("--"))
        .ok_or_else(|| format!("Expected {label} after the command-line option."))?;
    *index += 1;
    Ok(value.clone())
}

pub fn run(args: &[String]) -> Result<(), (String, bool)> {
    let options = match parse_arguments(args) {
        Ok(options) => options,
        Err(error) => {
            #[cfg(windows)]
            let has_console = attach_parent_console();
            #[cfg(not(windows))]
            let has_console = true;
            return Err((error, has_console));
        }
    };

    if options.help {
        println!("{HELP_TEXT}");
        return Ok(());
    }

    if let Some((control, value)) = options.set_control {
        #[cfg(windows)]
        return run_set_control(options.display.as_ref(), &control, &value);

        #[cfg(not(windows))]
        return run_set_control(options.display.as_ref(), &control, &value)
            .map_err(|error| (error, true));
    }

    if let Some(control) = options.get_control {
        #[cfg(windows)]
        return run_get_control(options.display.as_ref(), &control);

        #[cfg(not(windows))]
        return run_get_control(options.display.as_ref(), &control).map_err(|error| (error, true));
    }

    if options.get_control_list {
        #[cfg(windows)]
        return run_get_control_list(options.display.as_ref());

        #[cfg(not(windows))]
        return run_get_control_list(options.display.as_ref()).map_err(|error| (error, true));
    }

    #[cfg(windows)]
    return run_windows(options.mode);

    #[cfg(not(windows))]
    run_non_windows(options.mode).map_err(|error| (error, true))
}

#[cfg(windows)]
fn attach_parent_console() -> bool {
    use winapi::um::wincon::{AttachConsole, GetConsoleWindow, ATTACH_PARENT_PROCESS};

    !unsafe { GetConsoleWindow() }.is_null() || unsafe { AttachConsole(ATTACH_PARENT_PROCESS) != 0 }
}

#[cfg(windows)]
fn ensure_console() -> Result<(), String> {
    use winapi::um::consoleapi::AllocConsole;

    if attach_parent_console() || unsafe { AllocConsole() } != 0 {
        Ok(())
    } else {
        Err("Could not create or attach to a console.".into())
    }
}

#[cfg(windows)]
fn configure_tui_stdio() -> Result<(), String> {
    use std::ptr::null_mut;
    use winapi::um::{
        fileapi::{CreateFileW, OPEN_EXISTING},
        handleapi::{CloseHandle, INVALID_HANDLE_VALUE},
        processenv::SetStdHandle,
        winbase::{STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        winnt::{FILE_SHARE_READ, FILE_SHARE_WRITE, GENERIC_READ, GENERIC_WRITE},
    };

    // Inherited standard handles may not refer to the attached console.
    unsafe {
        let input_path: Vec<u16> = "CONIN$\0".encode_utf16().collect();
        let input = CreateFileW(
            input_path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null_mut(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if input == INVALID_HANDLE_VALUE {
            return Err("Could not open the attached console input.".into());
        }

        let output_path: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
        let output = CreateFileW(
            output_path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null_mut(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if output == INVALID_HANDLE_VALUE {
            CloseHandle(input);
            return Err("Could not open the attached console output.".into());
        }

        if SetStdHandle(STD_INPUT_HANDLE, input) == 0
            || SetStdHandle(STD_OUTPUT_HANDLE, output) == 0
            || SetStdHandle(STD_ERROR_HANDLE, output) == 0
        {
            return Err("Could not bind standard I/O to the attached console.".into());
        }
    }

    Ok(())
}

#[cfg(windows)]
fn run_windows(requested: Option<Mode>) -> Result<(), (String, bool)> {
    let shared_console = console_has_other_processes();
    let mode = select_mode(requested, shared_console);

    let auto_detach = mode == Mode::Gui && !shared_console;
    if auto_detach {
        use winapi::um::wincon::{FreeConsole, GetConsoleWindow};

        if !unsafe { GetConsoleWindow() }.is_null() && unsafe { FreeConsole() } == 0 {
            return Err(("Could not detach the startup console.".into(), true));
        }
    }

    let has_console = !auto_detach;
    if mode == Mode::Tui {
        ensure_console().map_err(|error| (error, false))?;
        if let Err(error) = configure_tui_stdio() {
            return Err((error, true));
        }
    }

    let result = match mode {
        Mode::Gui => ctrlaltdisplay_gui::run(),
        Mode::Tui => ctrlaltdisplay_tui::run().map_err(|error| error.to_string()),
    };
    result.map_err(|error| (error, has_console))
}

#[cfg(windows)]
fn console_has_other_processes() -> bool {
    use winapi::shared::minwindef::DWORD;
    use winapi::um::wincon::GetConsoleProcessList;

    let mut process_ids = [0 as DWORD; 16];
    unsafe { GetConsoleProcessList(process_ids.as_mut_ptr(), process_ids.len() as DWORD) > 1 }
}

fn select_mode(requested: Option<Mode>, shared_console: bool) -> Mode {
    requested.unwrap_or(if shared_console { Mode::Tui } else { Mode::Gui })
}

#[cfg(windows)]
fn run_set_control(
    selector: Option<&DisplaySelector>,
    name: &str,
    value: &str,
) -> Result<(), (String, bool)> {
    ensure_console().map_err(|error| (error, false))?;
    match apply_control(selector, name, value) {
        Ok(message) => {
            println!("{message}");
            Ok(())
        }
        Err(error) => Err((error, true)),
    }
}

#[cfg(windows)]
fn run_get_control(selector: Option<&DisplaySelector>, name: &str) -> Result<(), (String, bool)> {
    ensure_console().map_err(|error| (error, false))?;
    match get_control_report(selector, name) {
        Ok(report) => {
            println!("{report}");
            Ok(())
        }
        Err(error) => Err((error, true)),
    }
}

#[cfg(windows)]
fn run_get_control_list(selector: Option<&DisplaySelector>) -> Result<(), (String, bool)> {
    ensure_console().map_err(|error| (error, false))?;
    match get_control_list_report(selector) {
        Ok(report) => {
            println!("{report}");
            Ok(())
        }
        Err(error) => Err((error, true)),
    }
}

#[cfg(not(windows))]
fn run_set_control(
    selector: Option<&DisplaySelector>,
    name: &str,
    value: &str,
) -> Result<(), String> {
    let message = apply_control(selector, name, value)?;
    println!("{message}");
    Ok(())
}

#[cfg(not(windows))]
fn run_get_control(selector: Option<&DisplaySelector>, name: &str) -> Result<(), String> {
    let report = get_control_report(selector, name)?;
    println!("{report}");
    Ok(())
}

#[cfg(not(windows))]
fn run_get_control_list(selector: Option<&DisplaySelector>) -> Result<(), String> {
    let report = get_control_list_report(selector)?;
    println!("{report}");
    Ok(())
}

#[cfg(not(windows))]
fn run_non_windows(requested: Option<Mode>) -> Result<(), String> {
    let mode = select_mode(requested, true);
    match mode {
        Mode::Gui => ctrlaltdisplay_gui::run(),
        Mode::Tui => ctrlaltdisplay_tui::run().map_err(|error| error.to_string()),
    }
}

fn apply_control(
    selector: Option<&DisplaySelector>,
    name: &str,
    value: &str,
) -> Result<String, String> {
    let displays = get_display_list().map_err(|error| error.to_string())?;
    let display = select_display(&displays, selector)?;
    let controls = get_display_controls(display).map_err(|error| error.to_string())?;
    let control = select_control(&controls, name)?;
    let new_value = parse_control_value(control, value)?;
    let applied =
        set_display_control(display, control, new_value).map_err(|error| error.to_string())?;
    let value_name = applied
        .current_option_name()
        .map(str::to_owned)
        .unwrap_or_else(|| applied.val.to_string());
    Ok(format!(
        "Set '{}' to '{}' on {} ({})",
        applied.name, value_name, display.name, display.gdi_device_name
    ))
}

fn get_control_report(selector: Option<&DisplaySelector>, name: &str) -> Result<String, String> {
    let displays = get_display_list().map_err(|error| error.to_string())?;
    let display = select_display(&displays, selector)?;
    let controls = get_display_controls(display).map_err(|error| error.to_string())?;
    let control = select_control(&controls, name)?;
    let (current, possible) = control_readout(control);
    Ok(format!(
        "Control: {}\nDisplay: {} ({})\nCurrent setting: {}\nPossible values: {}",
        control.name, display.name, display.gdi_device_name, current, possible
    ))
}

fn get_control_list_report(selector: Option<&DisplaySelector>) -> Result<String, String> {
    let displays = get_display_list().map_err(|error| error.to_string())?;
    let display = select_display(&displays, selector)?;
    let controls = get_display_controls(display).map_err(|error| error.to_string())?;
    Ok(format_control_list(display, &controls))
}

fn format_control_list(display: &Display, controls: &[DisplayControl]) -> String {
    let list = if controls.is_empty() {
        "  (none)".to_owned()
    } else {
        controls
            .iter()
            .map(|control| format!("  {}", control.name))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "Controls for {} ({}):\n{}",
        display.name, display.gdi_device_name, list
    )
}

fn control_readout(control: &DisplayControl) -> (String, String) {
    match &control.control {
        Some(DisplayControlType::Bar(bar)) => (
            control.val.to_string(),
            format!("{}..={}", bar.min, bar.max),
        ),
        Some(DisplayControlType::Radio(radio)) => {
            let current = control
                .current_option_name()
                .map(|name| format!("{name} ({})", control.val))
                .unwrap_or_else(|| control.val.to_string());
            let possible = radio
                .radio_control_options
                .iter()
                .map(|option| format!("{} ({})", option.name, option.id))
                .collect::<Vec<_>>()
                .join(", ");
            (current, possible)
        }
        None => ("not applicable".into(), "none".into()),
    }
}

fn select_display<'a>(
    displays: &'a [Display],
    selector: Option<&DisplaySelector>,
) -> Result<&'a Display, String> {
    let Some(selector) = selector else {
        return displays
            .first()
            .ok_or_else(|| "No displays were detected.".into());
    };

    let matches: Vec<&Display> = displays
        .iter()
        .filter(|display| match selector {
            DisplaySelector::Pnp(pnp_id) => display.pnp_id.eq_ignore_ascii_case(pnp_id.trim()),
            DisplaySelector::Gdi(gdi_device) => display
                .gdi_device_name
                .eq_ignore_ascii_case(gdi_device.trim()),
        })
        .collect();
    match matches.as_slice() {
        [display] => Ok(*display),
        [] => {
            let target = match selector {
                DisplaySelector::Pnp(pnp_id) => format!("PnP ID '{}'", pnp_id),
                DisplaySelector::Gdi(gdi_device) => format!("display '{}'", gdi_device.trim()),
            };
            Err(format!("No display matches {target}."))
        }
        _ => {
            let target = match selector {
                DisplaySelector::Pnp(pnp_id) => format!("PnP ID '{}'", pnp_id),
                DisplaySelector::Gdi(gdi_device) => format!("display '{}'", gdi_device.trim()),
            };
            Err(format!(
                "More than one display matches {target}; use --display to select a display."
            ))
        }
    }
}

fn select_control<'a>(
    controls: &'a [DisplayControl],
    name: &str,
) -> Result<&'a DisplayControl, String> {
    let matches: Vec<&DisplayControl> = controls
        .iter()
        .filter(|control| control.name.eq_ignore_ascii_case(name.trim()))
        .collect();
    match matches.as_slice() {
        [control] => Ok(*control),
        [] => Err(format!("No control named '{}' was found.", name.trim())),
        _ => Err(format!("More than one control is named '{}'.", name.trim())),
    }
}

fn parse_control_value(control: &DisplayControl, value: &str) -> Result<u32, String> {
    let value = value.trim();
    match &control.control {
        Some(DisplayControlType::Bar(bar)) => value.parse::<u32>().map_err(|_| {
            format!(
                "Value for '{}' must be a number in the range {}..={}.",
                control.name, bar.min, bar.max
            )
        }),
        Some(DisplayControlType::Radio(radio)) => {
            if let Some(option) = radio
                .radio_control_options
                .iter()
                .find(|option| option.name.eq_ignore_ascii_case(value))
            {
                return Ok(option.id);
            }
            if let Ok(id) = value.parse::<u32>() {
                if radio
                    .radio_control_options
                    .iter()
                    .any(|option| option.id == id)
                {
                    return Ok(id);
                }
            }
            let valid_values = radio
                .radio_control_options
                .iter()
                .map(|option| format!("'{}' ({})", option.name, option.id))
                .collect::<Vec<_>>()
                .join(", ");
            Err(format!(
                "Invalid value '{}' for '{}'; choose one of: {}.",
                value, control.name, valid_values
            ))
        }
        None => Err(format!("Control '{}' cannot be set.", control.name)),
    }
}

pub fn report_error(message: &str, has_console: bool) {
    #[cfg(windows)]
    if !has_console {
        ctrlaltdisplay_gui::show_error(message);
        return;
    }

    let _ = has_console;
    eprintln!("ctrlaltdisplay: {message}");
}

#[cfg(test)]
mod tests {
    use super::{
        control_readout, format_control_list, parse_arguments, parse_control_value, select_control,
        select_display, select_mode, DisplaySelector, Mode,
    };
    use ctrlaltdisplay_core::{
        Display, DisplayControl, DisplayControlBar, DisplayControlRadio, DisplayControlType,
        RadioControlOption,
    };

    fn display(pnp_id: &str, gdi_device_name: &str) -> Display {
        Display {
            id: format!("{gdi_device_name}#{pnp_id}"),
            pnp_id: pnp_id.into(),
            name: format!("Display {pnp_id}"),
            gdi_device_name: gdi_device_name.into(),
            comm_method: "DDC/CI".into(),
            vcp_write_delay_ms: 200,
            manufacturer: String::new(),
            serial_number: None,
            physical_index: 0,
            display_handle_raw: 0,
        }
    }

    fn brightness_control() -> DisplayControl {
        DisplayControl {
            name: "Brightness".into(),
            desc: String::new(),
            id: 0x10,
            old_val: 50,
            val: 50,
            modified: false,
            control: Some(DisplayControlType::Bar(DisplayControlBar {
                min: 0,
                max: 100,
            })),
        }
    }

    #[test]
    fn parses_mode_flags() {
        assert_eq!(
            parse_arguments(&["--gui".into()]).unwrap().mode,
            Some(Mode::Gui)
        );
        assert_eq!(
            parse_arguments(&["--tui".into()]).unwrap().mode,
            Some(Mode::Tui)
        );
    }

    #[test]
    fn help_flag_parses_and_takes_precedence() {
        assert!(parse_arguments(&["--help".into()]).unwrap().help);
        assert!(
            parse_arguments(&["--help".into(), "--unknown".into()])
                .unwrap()
                .help
        );
    }

    #[test]
    fn default_mode_follows_console_context() {
        assert_eq!(select_mode(None, true), Mode::Tui);
        assert_eq!(select_mode(None, false), Mode::Gui);
        assert_eq!(select_mode(Some(Mode::Gui), true), Mode::Gui);
        assert_eq!(select_mode(Some(Mode::Tui), false), Mode::Tui);
    }

    #[test]
    fn parses_control_and_display_arguments() {
        let args = [
            "--set-control".into(),
            "Brightness".into(),
            "75".into(),
            "--display".into(),
            r"\\.\DISPLAY1".into(),
        ];
        let parsed = parse_arguments(&args).unwrap();
        assert_eq!(parsed.set_control, Some(("Brightness".into(), "75".into())));
        assert!(matches!(
            parsed.display,
            Some(super::DisplaySelector::Gdi(_))
        ));

        let parsed = parse_arguments(&[
            "--get-control".into(),
            "Brightness".into(),
            "--display-pnp".into(),
            "LEN67C5".into(),
        ])
        .unwrap();
        assert_eq!(parsed.get_control, Some("Brightness".into()));

        let parsed = parse_arguments(&[
            "--list-controls".into(),
            "--display".into(),
            r"\\.\DISPLAY1".into(),
        ])
        .unwrap();
        assert!(parsed.get_control_list);
    }

    #[test]
    fn rejects_conflicting_ui_modes_and_display_selectors() {
        assert!(parse_arguments(&["--gui".into(), "--tui".into()]).is_err());
        assert!(parse_arguments(&[
            "--set-control".into(),
            "Brightness".into(),
            "75".into(),
            "--display".into(),
            r"\\.\DISPLAY1".into(),
            "--display-pnp".into(),
            "LEN67C5".into(),
        ])
        .is_err());
        assert!(parse_arguments(&[
            "--get-control".into(),
            "Brightness".into(),
            "--list-controls".into(),
        ])
        .is_err());
        assert!(parse_arguments(&[
            "--set-control".into(),
            "Brightness".into(),
            "75".into(),
            "--get-control".into(),
            "Brightness".into(),
        ])
        .is_err());
    }

    #[test]
    fn resolves_bar_and_radio_values() {
        let bar = brightness_control();
        assert_eq!(parse_control_value(&bar, "75").unwrap(), 75);

        let radio = DisplayControl {
            name: "Refresh Rate".into(),
            desc: String::new(),
            id: 0x100,
            old_val: 60,
            val: 60,
            modified: false,
            control: Some(DisplayControlType::Radio(DisplayControlRadio {
                radio_control_options: vec![
                    RadioControlOption {
                        name: "60 Hz".into(),
                        id: 60,
                    },
                    RadioControlOption {
                        name: "120 Hz".into(),
                        id: 120,
                    },
                ],
            })),
        };
        assert_eq!(parse_control_value(&radio, "120 Hz").unwrap(), 120);
        assert_eq!(parse_control_value(&radio, "120").unwrap(), 120);
        assert!(parse_control_value(&radio, "90 Hz").is_err());
        assert_eq!(control_readout(&bar), ("50".into(), "0..=100".into()));
        assert_eq!(
            control_readout(&radio),
            ("60 Hz (60)".into(), "60 Hz (60), 120 Hz (120)".into())
        );
    }

    #[test]
    fn selects_default_display_and_matches_selectors_without_case() {
        let displays = [
            display("LEN67C5", r"\\.\DISPLAY1"),
            display("ACM1234", r"\\.\DISPLAY2"),
        ];
        assert_eq!(select_display(&displays, None).unwrap().pnp_id, "LEN67C5");
        assert_eq!(
            select_display(&displays, Some(&DisplaySelector::Pnp("acm1234".into())))
                .unwrap()
                .pnp_id,
            "ACM1234"
        );
        assert_eq!(
            select_display(
                &displays,
                Some(&DisplaySelector::Gdi(r" \\.\display2 ".into()))
            )
            .unwrap()
            .gdi_device_name,
            r"\\.\DISPLAY2"
        );
    }

    #[test]
    fn rejects_ambiguous_display_selection_and_matches_control_names() {
        let displays = [
            display("LEN67C5", r"\\.\DISPLAY1"),
            display("LEN67C5", r"\\.\DISPLAY2"),
        ];
        assert!(select_display(&displays, Some(&DisplaySelector::Pnp("LEN67C5".into()))).is_err());
        assert_eq!(
            select_control(&[brightness_control()], "brightness")
                .unwrap()
                .name,
            "Brightness"
        );
    }

    #[test]
    fn formats_control_list_for_selected_display() {
        let display = display("LEN67C5", r"\\.\DISPLAY1");
        assert_eq!(
            format_control_list(&display, &[brightness_control()]),
            "Controls for Display LEN67C5 (\\\\.\\DISPLAY1):\n  Brightness"
        );
        assert!(format_control_list(&display, &[]).ends_with("(none)"));
    }
}
