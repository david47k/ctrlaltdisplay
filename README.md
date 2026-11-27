# CtrlAltDisplay

Windows 10+ display/monitor control program for Lenovo R27qe. Other monitors have basic support, and can have advanced support with a custom config file. Written in Rust. Made with AI.

## Why

The controls on my Lenovo monitor are hidden where you cannot see them, so you don't know which button you are pressing. Windows has support for some features (such as resolution, refresh rate, and brightness/contrast with PowerToys) but doesn't support other settings, such as Response Time and Dynamic Contrast. Although there is a "Lenovo Accessories and Display Manager" that lets you access these settings from within Windows, it is a bloated app that has unneccessary AI and uses too many resources. So I used AI to develop this app to replace the bloated one.

## Workspace Layout

- `ctrlaltdisplay-core`: Hardware library (`get_monitor_list`, `get_monitor_controls`, `refresh_monitor_control`, `set_monitor_control`), Win32 DDC/CI + CCD/GDI backends, and TOML PnP capability database.
- `ctrlaltdisplay-tui`: `ratatui` terminal UI with a 2-row, 3-column layout, 4-row control editor, and non-blocking DDC/CI worker thread.
- `ctrlaltdisplay-gui`: Lightweight native Win32 GUI with a three-pane monitor/control layout and the Windows-configured application font.

## Building & Running on Windows 10+

```powershell
# Run unit tests (capability DB, types, TUI state machine)
cargo test --workspace

# Build and run the TUI
cargo run -p ctrlaltdisplay-tui --release

# Build and run the native Windows GUI
cargo run -p ctrlaltdisplay-gui --release
```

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

## TUI Mouse Support

- Click a monitor or control to select it.
- Click a pane border or content area to move focus.
- Click radio options, the bar, or its drag target to change a setting.
- Click `Refresh`, `Revert`, or `Exit` in the footer.
- Click `Apply` in the control setting pane.
- Scroll up or down over a list or setting to navigate or adjust its value.

## Custom Monitor Profiles

Embedded profiles live in `ctrlaltdisplay-core/data/monitors/` (including `LEN67C5.toml` for the Lenovo R27qe). You can add or override monitor profiles at runtime by placing `<PNP_ID>.toml` files in `%APPDATA%\CtrlAltDisplay\monitors\`. Set `vcp_write_delay_ms` in a profile to configure the delay after each control write (default: 200 ms).

## See Also

NirSoft [Control My Monitor](https://www.nirsoft.net/utils/control_my_monitor.html) - Alternative monitor control program, useful for finding VCP codes.

Powertoys [Power Display](https://learn.microsoft.com/en-us/windows/powertoys/power-display) - Basic VCP settings tool (e.g. Contrast, Brightness).