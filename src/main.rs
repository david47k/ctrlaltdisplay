#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Gui,
    Tui,
}

fn requested_mode(args: &[String]) -> Result<Option<Mode>, String> {
    let gui = args.iter().any(|arg| arg == "--gui");
    let tui = args.iter().any(|arg| arg == "--tui");
    match (gui, tui) {
        (true, true) => Err("Choose only one of --gui or --tui.".into()),
        (true, false) => Ok(Some(Mode::Gui)),
        (false, true) => Ok(Some(Mode::Tui)),
        (false, false) => Ok(None),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let requested = match requested_mode(&args) {
        Ok(mode) => mode,
        Err(error) => {
            report_error(&error, false);
            std::process::exit(2);
        }
    };

    #[cfg(windows)]
    if let Err((error, has_console)) = run_windows(requested) {
        report_error(&error, has_console);
        std::process::exit(1);
    }

    #[cfg(not(windows))]
    if let Err(error) = run_non_windows(requested) {
        report_error(&error, true);
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn run_windows(requested: Option<Mode>) -> Result<(), (String, bool)> {
    use winapi::um::{
        consoleapi::AllocConsole,
        wincon::{AttachConsole, GetConsoleWindow, ATTACH_PARENT_PROCESS},
    };

    let attached_to_parent = match requested {
        Some(Mode::Gui) => false,
        Some(Mode::Tui) | None => {
            !unsafe { GetConsoleWindow() }.is_null()
                || unsafe { AttachConsole(ATTACH_PARENT_PROCESS) != 0 }
        }
    };
    let mode = match requested {
        Some(mode) => mode,
        None if attached_to_parent => Mode::Tui,
        None => Mode::Gui,
    };

    let has_console = match mode {
        Mode::Gui => false,
        Mode::Tui if attached_to_parent => true,
        Mode::Tui => {
            if unsafe { AllocConsole() } == 0 {
                return Err(("Could not create a console for TUI mode.".into(), false));
            }
            true
        }
    };

    let result = match mode {
        Mode::Gui => ctrlaltdisplay_gui::run(),
        Mode::Tui => ctrlaltdisplay_tui::run().map_err(|error| error.to_string()),
    };
    result.map_err(|error| (error, has_console))
}

#[cfg(not(windows))]
fn run_non_windows(requested: Option<Mode>) -> Result<(), String> {
    match requested.unwrap_or(Mode::Tui) {
        Mode::Gui => ctrlaltdisplay_gui::run(),
        Mode::Tui => ctrlaltdisplay_tui::run().map_err(|error| error.to_string()),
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
    use super::{requested_mode, Mode};

    #[test]
    fn selects_gui_when_requested() {
        assert_eq!(requested_mode(&["--gui".into()]).unwrap(), Some(Mode::Gui));
    }

    #[test]
    fn selects_tui_when_requested() {
        assert_eq!(requested_mode(&["--tui".into()]).unwrap(), Some(Mode::Tui));
    }

    #[test]
    fn leaves_mode_automatic_without_a_flag() {
        assert_eq!(requested_mode(&[]).unwrap(), None);
    }

    #[test]
    fn rejects_conflicting_mode_flags() {
        assert!(requested_mode(&["--gui".into(), "--tui".into()]).is_err());
    }
}
