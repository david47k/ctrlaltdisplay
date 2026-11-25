# CtrlAltDisplay

Windows 11 DDC/CI & DisplayConfig monitor control suite written in Rust.

## Workspace Layout

- `ctrlaltdisplay-core`: Hardware library (`get_monitor_list`, `get_monitor_controls`, `refresh_monitor_control`, `set_monitor_control`), Win32 DDC/CI + CCD/GDI backends, and TOML PnP capability database.
- `ctrlaltdisplay-tui`: `ratatui` terminal UI with a 2-row, 3-column layout, 4-row control editor, and non-blocking DDC/CI worker thread.
- `ctrlaltdisplay-gui`: Reserved stub for Phase 4 (`eframe`/`egui`).

## Building & Running on Windows 11

```powershell
# Run unit tests (capability DB, types, TUI state machine)
cargo test --workspace

# Build and run the TUI
cargo run -p ctrlaltdisplay-tui --release
```

## TUI Keybindings

- `Left` / `Right` or `Tab` / `Shift+Tab`: Move between Monitor Selection, Control Selection, and Control Setting columns
- `Up` / `Down`: Select monitor, control, or radio option, or increase/decrease bar value
- `-` / `+`: Decrease or increase bar value (hold `Shift` for ±10)
- `Z`: Reset modified value back to `old_val`
- `Enter`: Select item and advance to next column (Columns 1–2), or apply modified value (Column 3)
- `R`: Refresh monitor list and controls
- `V`: Revert all monitor controls to their initial loaded values
- `Esc`: Move to previous column (Columns 2–3), or exit (Column 1)
- `Q`: Exit

## TUI Mouse Support

- Click a monitor or control to select it.
- Click a pane border or content area to move focus.
- Click radio options, the bar, or its drag target to change a setting.
- Click `Refresh`, `Revert`, or `Exit` in the header.
- Click `Reset` or `Apply` in the control setting pane.
- Scroll up or down over a list or setting to navigate or adjust its value.

## Custom Monitor Profiles

Embedded profiles live in `ctrlaltdisplay-core/data/monitors/` (including `LEN67C5.toml` for the Lenovo R27qe). You can add or override monitor profiles at runtime by placing `<PNP_ID>.toml` files in `%APPDATA%\CtrlAltDisplay\monitors\`.
