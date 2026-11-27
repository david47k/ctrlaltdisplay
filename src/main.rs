#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use ctrlaltdisplay_core::{
    get_monitor_controls, get_monitor_list, set_monitor_control, Monitor, MonitorControl,
    MonitorControlType,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Gui,
    Tui,
}

enum MonitorSelector {
    Pnp(String),
    Gdi(String),
}

#[derive(Default)]
struct CliOptions {
    mode: Option<Mode>,
    set_control: Option<(String, String)>,
    get_control: Option<String>,
    get_control_list: bool,
    monitor: Option<MonitorSelector>,
}

fn parse_arguments(args: &[String]) -> Result<CliOptions, String> {
    let mut options = CliOptions::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        index += 1;
        match argument {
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
            "--get-control-list" => {
                if options.get_control_list {
                    return Err("--get-control-list may only be specified once.".into());
                }
                options.get_control_list = true;
            }
            "--monitor-pnp" => {
                let pnp_id = take_value(args, &mut index, "PnP ID")?;
                set_monitor_selector(&mut options.monitor, MonitorSelector::Pnp(pnp_id))?;
            }
            "--monitor" => {
                let gdi_device = take_value(args, &mut index, "display device name")?;
                set_monitor_selector(&mut options.monitor, MonitorSelector::Gdi(gdi_device))?;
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
    if options.monitor.is_some() && operations == 0 {
        return Err("--monitor and --monitor-pnp require a control operation.".into());
    }
    Ok(options)
}

fn set_mode(current: &mut Option<Mode>, next: Mode) -> Result<(), String> {
    if current.map_or(false, |current| current != next) {
        return Err("Choose only one of --gui or --tui.".into());
    }
    *current = Some(next);
    Ok(())
}

fn set_monitor_selector(
    current: &mut Option<MonitorSelector>,
    next: MonitorSelector,
) -> Result<(), String> {
    if current.is_some() {
        return Err("Specify only one of --monitor-pnp or --monitor.".into());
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse_arguments(&args) {
        Ok(options) => options,
        Err(error) => {
            #[cfg(windows)]
            let has_console = attach_parent_console();
            #[cfg(not(windows))]
            let has_console = true;
            report_error(&error, has_console);
            std::process::exit(2);
        }
    };

    if let Some((control, value)) = options.set_control {
        #[cfg(windows)]
        if let Err((error, has_console)) =
            run_set_control(options.monitor.as_ref(), &control, &value)
        {
            report_error(&error, has_console);
            std::process::exit(1);
        }

        #[cfg(not(windows))]
        if let Err(error) = run_set_control(options.monitor.as_ref(), &control, &value) {
            report_error(&error, true);
            std::process::exit(1);
        }
        return;
    }

    if let Some(control) = options.get_control {
        #[cfg(windows)]
        if let Err((error, has_console)) = run_get_control(options.monitor.as_ref(), &control) {
            report_error(&error, has_console);
            std::process::exit(1);
        }

        #[cfg(not(windows))]
        if let Err(error) = run_get_control(options.monitor.as_ref(), &control) {
            report_error(&error, true);
            std::process::exit(1);
        }
        return;
    }

    if options.get_control_list {
        #[cfg(windows)]
        if let Err((error, has_console)) = run_get_control_list(options.monitor.as_ref()) {
            report_error(&error, has_console);
            std::process::exit(1);
        }

        #[cfg(not(windows))]
        if let Err(error) = run_get_control_list(options.monitor.as_ref()) {
            report_error(&error, true);
            std::process::exit(1);
        }
        return;
    }

    #[cfg(windows)]
    if let Err((error, has_console)) = run_windows(options.mode) {
        report_error(&error, has_console);
        std::process::exit(1);
    }

    #[cfg(not(windows))]
    if let Err(error) = run_non_windows(options.mode) {
        report_error(&error, true);
        std::process::exit(1);
    }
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
fn run_windows(requested: Option<Mode>) -> Result<(), (String, bool)> {
    let attached_to_parent = match requested {
        Some(Mode::Gui) => false,
        Some(Mode::Tui) => {
            ensure_console().map_err(|error| (error, false))?;
            true
        }
        None => attach_parent_console(),
    };
    let mode = match requested {
        Some(mode) => mode,
        None if attached_to_parent => Mode::Tui,
        None => Mode::Gui,
    };

    let has_console = mode == Mode::Tui;

    let result = match mode {
        Mode::Gui => ctrlaltdisplay_gui::run(),
        Mode::Tui => ctrlaltdisplay_tui::run().map_err(|error| error.to_string()),
    };
    result.map_err(|error| (error, has_console))
}

#[cfg(windows)]
fn run_set_control(
    selector: Option<&MonitorSelector>,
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
fn run_get_control(selector: Option<&MonitorSelector>, name: &str) -> Result<(), (String, bool)> {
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
fn run_get_control_list(selector: Option<&MonitorSelector>) -> Result<(), (String, bool)> {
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
    selector: Option<&MonitorSelector>,
    name: &str,
    value: &str,
) -> Result<(), String> {
    let message = apply_control(selector, name, value)?;
    println!("{message}");
    Ok(())
}

#[cfg(not(windows))]
fn run_get_control(selector: Option<&MonitorSelector>, name: &str) -> Result<(), String> {
    let report = get_control_report(selector, name)?;
    println!("{report}");
    Ok(())
}

#[cfg(not(windows))]
fn run_get_control_list(selector: Option<&MonitorSelector>) -> Result<(), String> {
    let report = get_control_list_report(selector)?;
    println!("{report}");
    Ok(())
}

#[cfg(not(windows))]
fn run_non_windows(requested: Option<Mode>) -> Result<(), String> {
    match requested.unwrap_or(Mode::Tui) {
        Mode::Gui => ctrlaltdisplay_gui::run(),
        Mode::Tui => ctrlaltdisplay_tui::run().map_err(|error| error.to_string()),
    }
}

fn apply_control(
    selector: Option<&MonitorSelector>,
    name: &str,
    value: &str,
) -> Result<String, String> {
    let monitors = get_monitor_list().map_err(|error| error.to_string())?;
    let monitor = select_monitor(&monitors, selector)?;
    let controls = get_monitor_controls(monitor).map_err(|error| error.to_string())?;
    let control = select_control(&controls, name)?;
    let new_value = parse_control_value(control, value)?;
    let applied =
        set_monitor_control(monitor, control, new_value).map_err(|error| error.to_string())?;
    let value_name = applied
        .current_option_name()
        .map(str::to_owned)
        .unwrap_or_else(|| applied.val.to_string());
    Ok(format!(
        "Set '{}' to '{}' on {} ({})",
        applied.name, value_name, monitor.name, monitor.gdi_device_name
    ))
}

fn get_control_report(selector: Option<&MonitorSelector>, name: &str) -> Result<String, String> {
    let monitors = get_monitor_list().map_err(|error| error.to_string())?;
    let monitor = select_monitor(&monitors, selector)?;
    let controls = get_monitor_controls(monitor).map_err(|error| error.to_string())?;
    let control = select_control(&controls, name)?;
    let (current, possible) = control_readout(control);
    Ok(format!(
        "Control: {}\nMonitor: {} ({})\nCurrent setting: {}\nPossible values: {}",
        control.name, monitor.name, monitor.gdi_device_name, current, possible
    ))
}

fn get_control_list_report(selector: Option<&MonitorSelector>) -> Result<String, String> {
    let monitors = get_monitor_list().map_err(|error| error.to_string())?;
    let monitor = select_monitor(&monitors, selector)?;
    let controls = get_monitor_controls(monitor).map_err(|error| error.to_string())?;
    Ok(format_control_list(monitor, &controls))
}

fn format_control_list(monitor: &Monitor, controls: &[MonitorControl]) -> String {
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
        monitor.name, monitor.gdi_device_name, list
    )
}

fn control_readout(control: &MonitorControl) -> (String, String) {
    match &control.control {
        Some(MonitorControlType::Bar(bar)) => (
            control.val.to_string(),
            format!("{}..={}", bar.min, bar.max),
        ),
        Some(MonitorControlType::Radio(radio)) => {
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

fn select_monitor<'a>(
    monitors: &'a [Monitor],
    selector: Option<&MonitorSelector>,
) -> Result<&'a Monitor, String> {
    let Some(selector) = selector else {
        return monitors
            .first()
            .ok_or_else(|| "No displays were detected.".into());
    };

    let matches: Vec<&Monitor> = monitors
        .iter()
        .filter(|monitor| match selector {
            MonitorSelector::Pnp(pnp_id) => monitor.pnp_id.eq_ignore_ascii_case(pnp_id.trim()),
            MonitorSelector::Gdi(gdi_device) => monitor
                .gdi_device_name
                .eq_ignore_ascii_case(gdi_device.trim()),
        })
        .collect();
    match matches.as_slice() {
        [monitor] => Ok(*monitor),
        [] => {
            let target = match selector {
                MonitorSelector::Pnp(pnp_id) => format!("PnP ID '{}'", pnp_id),
                MonitorSelector::Gdi(gdi_device) => format!("display '{}'", gdi_device.trim()),
            };
            Err(format!("No monitor matches {target}."))
        }
        _ => {
            let target = match selector {
                MonitorSelector::Pnp(pnp_id) => format!("PnP ID '{}'", pnp_id),
                MonitorSelector::Gdi(gdi_device) => format!("display '{}'", gdi_device.trim()),
            };
            Err(format!(
                "More than one monitor matches {target}; use --monitor to select a display."
            ))
        }
    }
}

fn select_control<'a>(
    controls: &'a [MonitorControl],
    name: &str,
) -> Result<&'a MonitorControl, String> {
    let matches: Vec<&MonitorControl> = controls
        .iter()
        .filter(|control| control.name.eq_ignore_ascii_case(name.trim()))
        .collect();
    match matches.as_slice() {
        [control] => Ok(*control),
        [] => Err(format!("No control named '{}' was found.", name.trim())),
        _ => Err(format!("More than one control is named '{}'.", name.trim())),
    }
}

fn parse_control_value(control: &MonitorControl, value: &str) -> Result<u32, String> {
    let value = value.trim();
    match &control.control {
        Some(MonitorControlType::Bar(bar)) => value.parse::<u32>().map_err(|_| {
            format!(
                "Value for '{}' must be a number in the range {}..={}.",
                control.name, bar.min, bar.max
            )
        }),
        Some(MonitorControlType::Radio(radio)) => {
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

fn report_error(message: &str, has_console: bool) {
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
        select_monitor, Mode, MonitorSelector,
    };
    use ctrlaltdisplay_core::{
        Monitor, MonitorControl, MonitorControlBar, MonitorControlRadio, MonitorControlType,
        RadioControlOption,
    };

    fn monitor(pnp_id: &str, gdi_device_name: &str) -> Monitor {
        Monitor {
            id: format!("{gdi_device_name}#{pnp_id}"),
            pnp_id: pnp_id.into(),
            name: format!("Display {pnp_id}"),
            gdi_device_name: gdi_device_name.into(),
            comm_method: "DDC/CI".into(),
            vcp_write_delay_ms: 200,
            manufacturer: String::new(),
            serial_number: None,
            physical_index: 0,
            hmonitor_raw: 0,
        }
    }

    fn brightness_control() -> MonitorControl {
        MonitorControl {
            name: "Brightness".into(),
            desc: String::new(),
            id: 0x10,
            old_val: 50,
            val: 50,
            modified: false,
            control: Some(MonitorControlType::Bar(MonitorControlBar {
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
    fn parses_control_and_monitor_arguments() {
        let args = [
            "--set-control".into(),
            "Brightness".into(),
            "75".into(),
            "--monitor".into(),
            r"\\.\DISPLAY1".into(),
        ];
        let parsed = parse_arguments(&args).unwrap();
        assert_eq!(parsed.set_control, Some(("Brightness".into(), "75".into())));
        assert!(matches!(
            parsed.monitor,
            Some(super::MonitorSelector::Gdi(_))
        ));

        let parsed = parse_arguments(&[
            "--get-control".into(),
            "Brightness".into(),
            "--monitor-pnp".into(),
            "LEN67C5".into(),
        ])
        .unwrap();
        assert_eq!(parsed.get_control, Some("Brightness".into()));

        let parsed = parse_arguments(&[
            "--get-control-list".into(),
            "--monitor".into(),
            r"\\.\DISPLAY1".into(),
        ])
        .unwrap();
        assert!(parsed.get_control_list);
    }

    #[test]
    fn rejects_conflicting_ui_modes_and_monitor_selectors() {
        assert!(parse_arguments(&["--gui".into(), "--tui".into()]).is_err());
        assert!(parse_arguments(&[
            "--set-control".into(),
            "Brightness".into(),
            "75".into(),
            "--monitor".into(),
            r"\\.\DISPLAY1".into(),
            "--monitor-pnp".into(),
            "LEN67C5".into(),
        ])
        .is_err());
        assert!(parse_arguments(&[
            "--get-control".into(),
            "Brightness".into(),
            "--get-control-list".into(),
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

        let radio = MonitorControl {
            name: "Refresh Rate".into(),
            desc: String::new(),
            id: 0x100,
            old_val: 60,
            val: 60,
            modified: false,
            control: Some(MonitorControlType::Radio(MonitorControlRadio {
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
    fn selects_default_monitor_and_matches_selectors_without_case() {
        let monitors = [
            monitor("LEN67C5", r"\\.\DISPLAY1"),
            monitor("ACM1234", r"\\.\DISPLAY2"),
        ];
        assert_eq!(select_monitor(&monitors, None).unwrap().pnp_id, "LEN67C5");
        assert_eq!(
            select_monitor(&monitors, Some(&MonitorSelector::Pnp("acm1234".into())))
                .unwrap()
                .pnp_id,
            "ACM1234"
        );
        assert_eq!(
            select_monitor(
                &monitors,
                Some(&MonitorSelector::Gdi(r" \\.\display2 ".into()))
            )
            .unwrap()
            .gdi_device_name,
            r"\\.\DISPLAY2"
        );
    }

    #[test]
    fn rejects_ambiguous_monitor_selection_and_matches_control_names() {
        let monitors = [
            monitor("LEN67C5", r"\\.\DISPLAY1"),
            monitor("LEN67C5", r"\\.\DISPLAY2"),
        ];
        assert!(select_monitor(&monitors, Some(&MonitorSelector::Pnp("LEN67C5".into()))).is_err());
        assert_eq!(
            select_control(&[brightness_control()], "brightness")
                .unwrap()
                .name,
            "Brightness"
        );
    }

    #[test]
    fn formats_control_list_for_selected_display() {
        let monitor = monitor("LEN67C5", r"\\.\DISPLAY1");
        assert_eq!(
            format_control_list(&monitor, &[brightness_control()]),
            "Controls for Display LEN67C5 (\\\\.\\DISPLAY1):\n  Brightness"
        );
        assert!(format_control_list(&monitor, &[]).ends_with("(none)"));
    }
}
