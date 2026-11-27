use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::db::DisplayDatabase;
use crate::error::DisplayError;
use crate::types::{
    restore_defaults_control, Display, DisplayControl, DisplayControlRadio, DisplayControlType,
    RadioControlOption, CTRL_ID_INFORMATION, CTRL_ID_REFRESH_RATE, CTRL_ID_RESOLUTION,
    CTRL_ID_RESTORE_DEFAULTS, DEFAULT_VCP_WRITE_DELAY_MS,
};

static MOCK_STATE: OnceLock<Mutex<HashMap<(String, u32), u32>>> = OnceLock::new();

fn state() -> &'static Mutex<HashMap<(String, u32), u32>> {
    MOCK_STATE.get_or_init(|| {
        let mut map = HashMap::new();
        map.insert(("DISPLAY1#LEN67C5".into(), 0x10), 75);
        map.insert(("DISPLAY1#LEN67C5".into(), 0x12), 50);
        map.insert(("DISPLAY1#LEN67C5".into(), 0x60), 15);
        map.insert(("DISPLAY1#LEN67C5".into(), 0x86), 2);
        map.insert(("DISPLAY1#LEN67C5".into(), 0x14), 1);
        map.insert(("DISPLAY1#LEN67C5".into(), 0xE0), 4);
        map.insert(("DISPLAY1#LEN67C5".into(), 0xEA), 0);
        map.insert(("DISPLAY1#LEN67C5".into(), 0xEF), 0);
        map.insert(
            ("DISPLAY1#LEN67C5".into(), CTRL_ID_RESOLUTION),
            (2560 << 16) | 1440,
        );
        map.insert(("DISPLAY1#LEN67C5".into(), CTRL_ID_REFRESH_RATE), 180);
        Mutex::new(map)
    })
}

pub fn enumerate_displays() -> Result<Vec<Display>, DisplayError> {
    Ok(vec![Display {
        id: "DISPLAY1#LEN67C5".into(),
        pnp_id: "LEN67C5".into(),
        name: "Lenovo R27qe".into(),
        gdi_device_name: r"\\.\DISPLAY1".into(),
        comm_method: "DDC/CI (HL)".into(),
        vcp_write_delay_ms: DEFAULT_VCP_WRITE_DELAY_MS,
        manufacturer: "Lenovo".into(),
        serial_number: None,
        physical_index: 0,
        display_handle_raw: 1,
    }])
}

pub fn load_controls(display: &Display) -> Result<Vec<DisplayControl>, DisplayError> {
    let db = DisplayDatabase::load()?;
    let guard = state().lock().expect("mock state poisoned");
    let mut controls = vec![
        DisplayControl {
            name: "Information".into(),
            desc: "".into(), // Information doesn't need a control description, as it is just a display of the display's properties.
            id: CTRL_ID_INFORMATION,
            old_val: 0,
            val: 0,
            modified: false,
            control: None,
        },
        DisplayControl {
            name: "Resolution".into(),
            desc: "Sets desktop resolution via Windows DisplayConfig/GDI.".into(),
            id: CTRL_ID_RESOLUTION,
            old_val: *guard
                .get(&(display.id.clone(), CTRL_ID_RESOLUTION))
                .unwrap_or(&((2560 << 16) | 1440)),
            val: *guard
                .get(&(display.id.clone(), CTRL_ID_RESOLUTION))
                .unwrap_or(&((2560 << 16) | 1440)),
            modified: false,
            control: Some(DisplayControlType::Radio(DisplayControlRadio {
                radio_control_options: vec![
                    RadioControlOption {
                        name: "2560 x 1440".into(),
                        id: (2560 << 16) | 1440,
                    },
                    RadioControlOption {
                        name: "1920 x 1080".into(),
                        id: (1920 << 16) | 1080,
                    },
                ],
            })),
        },
        DisplayControl {
            name: "Refresh Rate".into(),
            desc: "Sets active refresh rate (Hz).".into(),
            id: CTRL_ID_REFRESH_RATE,
            old_val: *guard
                .get(&(display.id.clone(), CTRL_ID_REFRESH_RATE))
                .unwrap_or(&180),
            val: *guard
                .get(&(display.id.clone(), CTRL_ID_REFRESH_RATE))
                .unwrap_or(&180),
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
                    RadioControlOption {
                        name: "180 Hz".into(),
                        id: 180,
                    },
                ],
            })),
        },
    ];

    if let Some(profile) = db.get(&display.pnp_id) {
        for def in &profile.controls {
            let cur = *guard.get(&(display.id.clone(), def.vcp)).unwrap_or(&0);
            controls.push(DisplayControl {
                name: def.name.clone(),
                desc: def.desc.clone(),
                id: def.vcp,
                old_val: cur,
                val: cur,
                modified: false,
                control: Some(def.to_control_type(0, 100)),
            });
        }
    }
    controls.push(restore_defaults_control());

    Ok(controls)
}

pub fn refresh_control(
    display: &Display,
    control: &DisplayControl,
) -> Result<DisplayControl, DisplayError> {
    let guard = state().lock().expect("mock state poisoned");
    let mut updated = control.clone();
    if let Some(&cur) = guard.get(&(display.id.clone(), control.id)) {
        updated.old_val = cur;
        updated.val = cur;
        updated.modified = false;
    }
    Ok(updated)
}

pub fn apply_control(
    display: &Display,
    control: &DisplayControl,
    val: u32,
) -> Result<DisplayControl, DisplayError> {
    if control.id != CTRL_ID_RESTORE_DEFAULTS {
        let mut guard = state().lock().expect("mock state poisoned");
        guard.insert((display.id.clone(), control.id), val);
    }
    refresh_control(display, control)
}
