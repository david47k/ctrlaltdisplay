# CtrlAltDisplay

Windows 10+ display control program for Lenovo R27qe. Other displays have basic support, and can have advanced support with a custom config file. Written in Rust. Made with AI.

## Screenshots

![GUI screenshot](screenshots/ctrlaltdisplay-gui.png)
![TUI screenshot](screenshots/ctrlaltdisplay-tui.png)

## Why

The controls on my Lenovo display are hidden where you cannot see them, so you don't know which button you are pressing. Windows has support for some features (such as resolution, refresh rate, and brightness/contrast with PowerToys) but doesn't support other settings, such as Response Time and Dynamic Contrast. Although there is a "Lenovo Accessories and Display Manager" that lets you access these settings from within Windows, it is a bloated app that has unneccessary AI and uses too many resources. So I used AI to develop this app to replace the bloated one.

## Download

Download the program [here](https://github.com/david47k/ctrlaltdisplay/releases/).

## UI Selection

The `--gui` and `--tui` command-line options explicitly select an interface. Without either option, the app uses the TUI when launched from a console/terminal and the GUI otherwise.

## Command-Line Control

Run `ctrlaltdisplay --help` to display all command-line options.

`--set-control` applies one control value and exits. Bar controls take a numeric value; radio controls accept either an option name or its numeric ID. Without a display selector, the first detected display is used (the same default selection as the UI).

```powershell
ctrlaltdisplay --set-control "Brightness (Luminance)" "75"
ctrlaltdisplay --set-control "Refresh Rate" "60 Hz" --display-pnp LEN67C5
ctrlaltdisplay --set-control "Resolution" "1920 x 1080" --display "\\.\DISPLAY1"
ctrlaltdisplay --get-control "Brightness (Luminance)"
ctrlaltdisplay --get-control "Response Time" --display-pnp LEN67C5
ctrlaltdisplay --list-controls
```

`--get-control` reports the current setting and possible values (the range for a bar control, or each label and ID for a radio control). `--list-controls` lists the available controls for the selected display. Use `--display-pnp PNP_ID` or `--display "\\.\DISPLAY1"` to select a specific display. Display and control names are matched without regard to case. If a PnP ID matches multiple connected displays, specify the GDI display name instead.

## Keybindings

- `Left` / `Right` or `Tab` / `Shift+Tab`: Move between Display Selection, Control Selection, and Control Setting columns
- `Up` / `Down`: Select display, control, or radio option, or increase/decrease bar value
- `PgUp` / `PgDown`: Increase or decrease bar value by 10
- `Enter`: Select item and advance to next column (Columns 1–2), or apply modified value (Column 3)
- Leaving the Control Setting column discards unapplied changes
- `Restore Defaults`: Select a factory reset command in the control setting pane and apply it. These write-only display commands cannot be undone.
- `R`: Refresh display list and controls
- `V`: Revert all display controls to their initial loaded values, ***(useful if your display becomes unusable!)***
- `Esc`: Move to previous column (Columns 2–3), or exit (Column 1)
- `Q`: Exit

## TUI Mouse Support

- Click a display or control to select it.
- Click a pane border or content area to move focus.
- Click radio options, the bar, or its drag target to change a setting.
- Click `Refresh`, `Revert`, or `Quit` in the footer.
- Click `Apply` in the control setting pane.
- Scroll up or down over a list or setting to navigate or adjust its value.

## Custom Display Profiles

Embedded profiles live in `ctrlaltdisplay-core/data/displays/` (including `LEN67C5.toml` for the Lenovo R27qe). Runtime display profiles can be placed in the `%APPDATA%\CtrlAltDisplay\displays\` folder (place `<PNP_ID>.toml` files there). Set `vcp_write_delay_ms` in a profile to configure the delay after each control write (default: 200 ms).

## See Also

NirSoft [Control My Monitor](https://www.nirsoft.net/utils/control_my_monitor.html) - Alternative display control program, useful for finding VCP codes.

Powertoys [Power Display](https://learn.microsoft.com/en-us/windows/powertoys/power-display) - Basic display/VCP settings tool (e.g. Contrast, Brightness).

## Workspace Layout

- `ctrlaltdisplay-core`: Hardware library (`get_display_list`, `get_display_controls`, `get_display_control`, `set_display_control`), Win32 DDC/CI + CCD/GDI backends, and TOML PnP capability database.
- `ctrlaltdisplay.exe`: Console-subsystem application; launches gui or tui or runs command-line instructions depending on context.
- `ctrlaltdisplay-tui` and `ctrlaltdisplay-gui`: TUI and lightweight native Win32 GUI implementation libraries.

## Building on Windows 10+

```powershell
# Run unit tests (capability DB, types, TUI state machine)
cargo test --workspace

# Run from a terminal; automatically chooses TUI in an existing console
cargo run --release

# Force the native Windows GUI; terminal waits until the GUI closes
cargo run --release -- --gui

# Force the TUI
cargo run --release -- --tui
```

## Authors

david47k and various AIs