use std::collections::HashMap;
use std::path::PathBuf;

use serde::Deserialize;

use crate::error::MonitorError;
use crate::types::{
    MonitorControlBar, MonitorControlRadio, MonitorControlType, RadioControlOption,
    DEFAULT_VCP_WRITE_DELAY_MS,
};

const EMBEDDED_LEN67C5: &str = include_str!("../data/monitors/LEN67C5.toml");

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbControlKind {
    Bar,
    Radio,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DbControlOption {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DbControlDef {
    pub vcp: u32,
    pub name: String,
    pub desc: String,
    pub kind: DbControlKind,
    #[serde(default)]
    pub options: Vec<DbControlOption>,
}

impl DbControlDef {
    pub fn to_control_type(&self, min: u32, max: u32) -> MonitorControlType {
        match self.kind {
            DbControlKind::Bar => MonitorControlType::Bar(MonitorControlBar { min, max }),
            DbControlKind::Radio => MonitorControlType::Radio(MonitorControlRadio {
                radio_control_options: self
                    .options
                    .iter()
                    .map(|o| RadioControlOption {
                        id: o.id,
                        name: o.name.clone(),
                    })
                    .collect(),
            }),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct MonitorProfile {
    pub pnp_id: String,
    pub model_name: String,
    pub manufacturer: String,
    pub comm_method: String,
    #[serde(default = "default_vcp_write_delay_ms")]
    pub vcp_write_delay_ms: u64,
    pub controls: Vec<DbControlDef>,
}

fn default_vcp_write_delay_ms() -> u64 {
    DEFAULT_VCP_WRITE_DELAY_MS
}

#[derive(Debug, Clone)]
pub struct MonitorDatabase {
    profiles: HashMap<String, MonitorProfile>,
}

impl MonitorDatabase {
    /// Loads embedded monitor profiles and overlays any user-supplied TOML files
    /// from `%APPDATA%\CtrlAltDisplay\monitors\`.
    pub fn load() -> Result<Self, MonitorError> {
        let mut profiles = HashMap::new();

        let len_profile: MonitorProfile = toml::from_str(EMBEDDED_LEN67C5)
            .map_err(|e| MonitorError::Database(format!("LEN67C5.toml parse error: {e}")))?;
        profiles.insert(len_profile.pnp_id.to_uppercase(), len_profile);

        if let Some(dir) = user_profiles_dir() {
            if dir.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.extension().and_then(|s| s.to_str()) == Some("toml") {
                            if let Ok(raw) = std::fs::read_to_string(&path) {
                                if let Ok(profile) = toml::from_str::<MonitorProfile>(&raw) {
                                    profiles.insert(profile.pnp_id.to_uppercase(), profile);
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(Self { profiles })
    }

    pub fn get(&self, pnp_id: &str) -> Option<&MonitorProfile> {
        self.profiles.get(&pnp_id.to_uppercase())
    }
}

fn user_profiles_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|base| {
        PathBuf::from(base)
            .join("CtrlAltDisplay")
            .join("monitors")
    })
}

/// Default standard MCCS VCP definitions used when a monitor is not in the DB.
pub fn default_standard_vcps() -> Vec<DbControlDef> {
    vec![
        DbControlDef {
            vcp: 0x10,
            name: "Brightness".into(),
            desc: "Adjusts display luminance via DDC/CI VCP 0x10.".into(),
            kind: DbControlKind::Bar,
            options: vec![],
        },
        DbControlDef {
            vcp: 0x12,
            name: "Contrast".into(),
            desc: "Adjusts display contrast via DDC/CI VCP 0x12.".into(),
            kind: DbControlKind::Bar,
            options: vec![],
        },
        DbControlDef {
            vcp: 0x62,
            name: "Speaker Volume".into(),
            desc: "Adjusts speaker volume via DDC/CI VCP 0x62.".into(),
            kind: DbControlKind::Bar,
            options: vec![],
        },
        DbControlDef {
            vcp: 0x72,
            name: "Gamma".into(),
            desc: "Adjusts display gamma via DDC/CI VCP 0x72.".into(),
            kind: DbControlKind::Bar,
            options: vec![],
        },
        DbControlDef {
            vcp: 0x87,
            name: "Sharpness".into(),
            desc: "Adjusts image sharpness via DDC/CI VCP 0x87.".into(),
            kind: DbControlKind::Bar,
            options: vec![],
        },
        DbControlDef {
            vcp: 0x60,
            name: "Input Select".into(),
            desc: "Switches active video input via DDC/CI VCP 0x60.".into(),
            kind: DbControlKind::Radio,
            options: vec![
                DbControlOption { id: 15, name: "DP1".into() },
                DbControlOption { id: 16, name: "DP2".into() },
                DbControlOption { id: 17, name: "HDMI1".into() },
                DbControlOption { id: 18, name: "HDMI2".into() },
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_len67c5_profile() {
        let db = MonitorDatabase::load().expect("database should load");
        let profile = db.get("LEN67C5").expect("LEN67C5 profile must exist");
        assert_eq!(profile.model_name, "Lenovo R27qe");
        assert_eq!(profile.comm_method, "DDC/CI (HL)");
        assert_eq!(profile.vcp_write_delay_ms, 100);
        assert!(profile.controls.iter().any(|c| c.vcp == 0xE0 && c.name == "Response Time"));
        assert!(profile.controls.iter().any(|c| c.vcp == 0xEA && c.name == "Dynamic Contrast"));
        assert!(profile.controls.iter().any(|c| c.vcp == 0xEF && c.name == "HDR"));
        assert!(profile
            .controls
            .iter()
            .any(|c| c.vcp == 0x62 && c.name == "Speaker Volume"));
        assert!(profile.controls.iter().any(|c| c.vcp == 0x72 && c.name == "Gamma"));
        assert!(profile.controls.iter().any(|c| c.vcp == 0x87 && c.name == "Sharpness"));
    }

    #[test]
    fn default_standard_vcps_include_volume_gamma_and_sharpness() {
        let controls = default_standard_vcps();
        for (vcp, name) in [
            (0x62, "Speaker Volume"),
            (0x72, "Gamma"),
            (0x87, "Sharpness"),
        ] {
            let control = controls
                .iter()
                .find(|control| control.vcp == vcp)
                .expect("standard control should be defined");
            assert_eq!(control.name, name);
            assert!(matches!(control.kind, DbControlKind::Bar));
        }
    }

    #[test]
    fn monitor_profile_defaults_vcp_write_delay_to_50ms() {
        let profile: MonitorProfile = toml::from_str(
            r#"
                pnp_id = "TEST"
                model_name = "Test Monitor"
                manufacturer = "Test"
                comm_method = "DDC/CI"
                controls = []
            "#,
        )
        .expect("minimal monitor profile should parse");

        assert_eq!(
            profile.vcp_write_delay_ms,
            DEFAULT_VCP_WRITE_DELAY_MS
        );
    }
}
