use serde::{Deserialize, Serialize};

/// Synthetic IDs for controls and actions without their own VCP feature code.
pub const CTRL_ID_INFORMATION: u32 = 0x1000_0001;
pub const CTRL_ID_RESOLUTION: u32 = 0x1000_0002;
pub const CTRL_ID_REFRESH_RATE: u32 = 0x1000_0003;
pub const CTRL_ID_RESTORE_DEFAULTS: u32 = 0x1000_0004;
pub const DEFAULT_VCP_WRITE_DELAY_MS: u64 = 200;

pub const VCP_RESTORE_FACTORY_DEFAULTS: u32 = 0x04;
pub const VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST: u32 = 0x05;
pub const VCP_RESTORE_FACTORY_GEOMETRY: u32 = 0x06;
pub const VCP_RESTORE_FACTORY_COLOR: u32 = 0x08;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadioControlOption {
    pub name: String,
    pub id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayControlRadio {
    pub radio_control_options: Vec<RadioControlOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayControlBar {
    pub min: u32,
    pub max: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayControlType {
    Radio(DisplayControlRadio),
    Bar(DisplayControlBar),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayControl {
    pub name: String,
    pub desc: String,
    pub id: u32,
    pub old_val: u32,
    pub val: u32,
    pub modified: bool,
    pub control: Option<DisplayControlType>,
}

impl DisplayControl {
    /// Updates `val` and sets `modified = (val != old_val)`.
    pub fn set_local_val(&mut self, new_val: u32) {
        self.val = new_val;
        self.modified = self.val != self.old_val;
    }

    /// Resets `val` back to `old_val` and clears `modified`.
    pub fn reset(&mut self) {
        self.val = self.old_val;
        self.modified = false;
    }

    /// Marks the current `val` as committed (`old_val = val`, `modified = false`).
    pub fn mark_applied(&mut self) {
        self.old_val = self.val;
        self.modified = false;
    }

    /// Returns the display label for the current `val` if this is a Radio control.
    pub fn current_option_name(&self) -> Option<&str> {
        match &self.control {
            Some(DisplayControlType::Radio(radio)) => radio
                .radio_control_options
                .iter()
                .find(|opt| opt.id == self.val)
                .map(|opt| opt.name.as_str()),
            _ => None,
        }
    }
}

pub fn restore_defaults_control() -> DisplayControl {
    let options = [
        (VCP_RESTORE_FACTORY_DEFAULTS, "Restore Factory Defaults"),
        (
            VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST,
            "Restore Factory Luminance/Contrast",
        ),
        (
            VCP_RESTORE_FACTORY_GEOMETRY,
            "Restore Factory Geometry Defaults",
        ),
        (VCP_RESTORE_FACTORY_COLOR, "Restore Factory Color Defaults"),
    ];
    let default = VCP_RESTORE_FACTORY_DEFAULTS;

    DisplayControl {
        name: "Restore Defaults".into(),
        desc: "Sends a write-only DDC/CI VCP restore command. This action cannot be undone.".into(),
        id: CTRL_ID_RESTORE_DEFAULTS,
        old_val: default,
        val: default,
        modified: false,
        control: Some(DisplayControlType::Radio(DisplayControlRadio {
            radio_control_options: options
                .iter()
                .map(|(id, name)| RadioControlOption {
                    id: *id,
                    name: (*name).into(),
                })
                .collect(),
        })),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Display {
    /// Stable unique identifier (e.g., GDI device name + PnP ID).
    pub id: String,
    /// PnP Display ID extracted from EDID / DisplayConfig (e.g., "LEN67C5").
    pub pnp_id: String,
    /// Friendly display name (e.g., "Lenovo R27qe").
    pub name: String,
    /// Windows GDI device name (e.g., "\\\\.\\DISPLAY1").
    pub gdi_device_name: String,
    /// Communication method (e.g., "DDC/CI (HL)").
    pub comm_method: String,
    /// Delay in milliseconds after each successful DDC/CI VCP write.
    #[serde(default = "default_vcp_write_delay_ms")]
    pub vcp_write_delay_ms: u64,
    /// Manufacturer / PnP vendor code (e.g., "LEN").
    pub manufacturer: String,
    /// Serial number read from the display's EDID, if available.
    #[serde(default)]
    pub serial_number: Option<String>,
    /// Physical display index on the HMONITOR (usually 0).
    pub physical_index: usize,
    /// Raw HMONITOR handle value (stored as isize for Send + Sync safety).
    pub display_handle_raw: isize,
}

fn default_vcp_write_delay_ms() -> u64 {
    DEFAULT_VCP_WRITE_DELAY_MS
}
