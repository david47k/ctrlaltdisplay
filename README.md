# CtrlAltDisplay

Windows 10+ display/monitor control program for Lenovo R27qe. Other monitors have basic support, and can have advanced support with a custom config file. Written in Rust. Made with AI.

## Why

The controls on my Lenovo monitor are hidden where you cannot see them, so you don't know which button you are pressing. Windows has support for some features (such as resolution, refresh rate, and brightness/contrast with PowerToys) but doesn't support other settings, such as Response Time and Dynamic Contrast. Although there is a "Lenovo Accessories and Display Manager" that lets you access these settings from within Windows, it is a bloated app that has unneccessary AI and uses too many resources. So I used AI to develop this app to replace the bloated one.

## Workspace Layout

- `ctrlaltdisplay-core`: Hardware library (`get_monitor_list`, `get_monitor_controls`, `refresh_monitor_control`, `set_monitor_control`), Win32 DDC/CI + CCD/GDI backends, and TOML PnP capability database.
- `ctrlaltdisplay.exe`: Console-subsystem launcher; terminal launches wait for it to exit.
- `ctrlaltdisplay-gui.exe`: GUI-subsystem launcher for clean desktop launches without a console window.
- `ctrlaltdisplay-tui` and `ctrlaltdisplay-gui`: TUI and lightweight native Win32 GUI implementation libraries.

## Building & Running on Windows 10+

```powershell
# Run unit tests (capability DB, types, TUI state machine)
cargo test --workspace

# Run from a terminal; automatically chooses TUI in an existing console
cargo run --release

# Force the native Windows GUI; terminal waits until the GUI closes
cargo run --release -- --gui

# Force the TUI
cargo run --release -- --tui

# Launch the GUI directly without a console-subsystem launcher
cargo run --release --bin ctrlaltdisplay-gui
```

For desktop use, launch `ctrlaltdisplay-gui.exe`. The console-subsystem `ctrlaltdisplay.exe` is intended for terminal use; if launched from Explorer, it releases its startup console and opens the GUI, but a brief console flash may occur.

## Command-Line Control

`--set-control` applies one control value and exits. Bar controls take a numeric value; radio controls accept either an option name or its numeric ID. Without a monitor selector, the first detected display is used (the same default selection as the UI).

```powershell
ctrlaltdisplay --set-control "Brightness" "75"
ctrlaltdisplay --set-control "Refresh Rate" "60 Hz" --monitor-pnp LEN67C5
ctrlaltdisplay --set-control "Resolution" "1920 x 1080" --monitor "\\.\DISPLAY1"
ctrlaltdisplay --get-control "Brightness"
ctrlaltdisplay --get-control "Response Time" --monitor-pnp LEN67C5
ctrlaltdisplay --get-control-list
```

`--get-control` reports the current setting and possible values (the range for a bar control, or each label and ID for a radio control). `--get-control-list` lists the available controls for the selected display. Use `--monitor-pnp PNP_ID` or `--monitor "\\.\DISPLAY1"` to select a specific display. Monitor and control names are matched without regard to case. If a PnP ID matches multiple connected displays, specify the GDI display name instead.

## Keybindings

- `Left` / `Right` or `Tab` / `Shift+Tab`: Move between Monitor Selection, Control Selection, and Control Setting columns
- `Up` / `Down`: Select monitor, control, or radio option, or increase/decrease bar value
- `PgUp` / `PgDown`: Increase or decrease bar value by 10
- `Enter`: Select item and advance to next column (Columns 1–2), or apply modified value (Column 3)
- Leaving the Control Setting column discards unapplied changes
- `Restore Defaults`: Select a factory reset command in the control setting pane and apply it. These write-only monitor commands cannot be undone.
- `R`: Refresh monitor list and controls
- `V`: Revert all monitor controls to their initial loaded values, (useful if your monitor becomes unusable!)
- `Esc`: Move to previous column (Columns 2–3), or exit (Column 1)
- `Q`: Exit

The `--gui` and `--tui` command-line options explicitly select an interface. Without either option, the app uses the TUI when launched from a console/terminal and the GUI otherwise.

## TUI Mouse Support

- Click a monitor or control to select it.
- Click a pane border or content area to move focus.
- Click radio options, the bar, or its drag target to change a setting.
- Click `Refresh`, `Revert`, or `Quit` in the footer.
- Click `Apply` in the control setting pane.
- Scroll up or down over a list or setting to navigate or adjust its value.

## Custom Monitor Profiles

Embedded profiles live in `ctrlaltdisplay-core/data/monitors/` (including `LEN67C5.toml` for the Lenovo R27qe). You can add or override monitor profiles at runtime by placing `<PNP_ID>.toml` files in `%APPDATA%\CtrlAltDisplay\monitors\`. Set `vcp_write_delay_ms` in a profile to configure the delay after each control write (default: 200 ms).

## See Also

NirSoft [Control My Monitor](https://www.nirsoft.net/utils/control_my_monitor.html) - Alternative monitor control program, useful for finding VCP codes.

Powertoys [Power Display](https://learn.microsoft.com/en-us/windows/powertoys/power-display) - Basic VCP settings tool (e.g. Contrast, Brightness).