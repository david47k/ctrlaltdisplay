pub mod db;
pub mod error;
pub mod types;

#[cfg(windows)]
mod win32;
#[cfg(any(not(windows), test))]
mod mock;

#[cfg(windows)]
use win32 as backend;
#[cfg(not(windows))]
use mock as backend;

pub use error::MonitorError;
pub use types::{
    Monitor, MonitorControl, MonitorControlBar, MonitorControlRadio, MonitorControlType,
    RadioControlOption, CTRL_ID_INFORMATION, CTRL_ID_REFRESH_RATE, CTRL_ID_RESOLUTION,
    CTRL_ID_RESTORE_DEFAULTS, VCP_RESTORE_FACTORY_COLOR, VCP_RESTORE_FACTORY_DEFAULTS,
    VCP_RESTORE_FACTORY_GEOMETRY, VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST,
    DEFAULT_VCP_WRITE_DELAY_MS,
};

/// Returns all detected monitors with identity and communication metadata.
pub fn get_monitor_list() -> Result<Vec<Monitor>, MonitorError> {
    backend::enumerate_monitors()
}

/// Returns all supported controls for the given monitor.
pub fn get_monitor_controls(monitor: &Monitor) -> Result<Vec<MonitorControl>, MonitorError> {
    backend::load_controls(monitor)
}

/// Refreshes a single control's current value from hardware / Windows APIs.
pub fn refresh_monitor_control(
    monitor: &Monitor,
    control: &MonitorControl,
) -> Result<MonitorControl, MonitorError> {
    backend::refresh_control(monitor, control)
}

/// Validates and applies a new value for the given monitor control.
pub fn set_monitor_control(
    monitor: &Monitor,
    control: &MonitorControl,
    val: u32,
) -> Result<(), MonitorError> {
    validate_value(control, val)?;
    backend::apply_control(monitor, control, val)
}

// PascalCase aliases matching the original specification signatures.
#[allow(non_snake_case)]
pub fn GetMonitorList() -> Result<Vec<Monitor>, MonitorError> {
    get_monitor_list()
}

#[allow(non_snake_case)]
pub fn GetMonitorControls(monitor: &Monitor) -> Result<Vec<MonitorControl>, MonitorError> {
    get_monitor_controls(monitor)
}

#[allow(non_snake_case)]
pub fn RefreshMonitorControl(
    monitor: &Monitor,
    control: &MonitorControl,
) -> Result<MonitorControl, MonitorError> {
    refresh_monitor_control(monitor, control)
}

#[allow(non_snake_case)]
pub fn SetMonitorControl(
    monitor: &Monitor,
    control: &MonitorControl,
    val: u32,
) -> Result<(), MonitorError> {
    set_monitor_control(monitor, control, val)
}

fn validate_value(control: &MonitorControl, val: u32) -> Result<(), MonitorError> {
    if control.id == CTRL_ID_RESTORE_DEFAULTS
        && ![
            VCP_RESTORE_FACTORY_DEFAULTS,
            VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST,
            VCP_RESTORE_FACTORY_GEOMETRY,
            VCP_RESTORE_FACTORY_COLOR,
        ]
        .contains(&val)
    {
        return Err(MonitorError::InvalidOption {
            control: control.name.clone(),
            val,
        });
    }

    match &control.control {
        None => Ok(()),
        Some(MonitorControlType::Bar(bar)) => {
            if val < bar.min || val > bar.max {
                Err(MonitorError::ValueOutOfRange {
                    control: control.name.clone(),
                    val,
                    min: bar.min,
                    max: bar.max,
                })
            } else {
                Ok(())
            }
        }
        Some(MonitorControlType::Radio(radio)) => {
            if radio.radio_control_options.iter().any(|o| o.id == val) {
                Ok(())
            } else {
                Err(MonitorError::InvalidOption {
                    control: control.name.clone(),
                    val,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bar_and_radio_bounds() {
        let monitors = mock::enumerate_monitors().unwrap();
        let controls = mock::load_controls(&monitors[0]).unwrap();
        let brightness = controls.iter().find(|c| c.id == 0x10).unwrap();
        assert!(validate_value(brightness, 80).is_ok());
        assert!(validate_value(brightness, 150).is_err());

        let hdr = controls.iter().find(|c| c.id == 0xEF).unwrap();
        assert!(validate_value(hdr, 6).is_ok());
        assert!(validate_value(hdr, 99).is_err());
    }

    #[test]
    fn mock_apply_and_refresh_roundtrip() {
        let monitors = mock::enumerate_monitors().unwrap();
        let controls = mock::load_controls(&monitors[0]).unwrap();
        let contrast = controls.iter().find(|c| c.id == 0x12).unwrap();

        mock::apply_control(&monitors[0], contrast, 64).unwrap();
        let refreshed = mock::refresh_control(&monitors[0], contrast).unwrap();
        assert_eq!(refreshed.val, 64);
        assert_eq!(refreshed.old_val, 64);
        assert!(!refreshed.modified);
    }

    #[test]
    fn validates_restore_defaults_vcp_options() {
        let monitors = mock::enumerate_monitors().unwrap();
        let controls = mock::load_controls(&monitors[0]).unwrap();
        let loaded_control = controls
            .iter()
            .find(|control| control.id == CTRL_ID_RESTORE_DEFAULTS)
            .expect("restore defaults control should be available");
        let Some(MonitorControlType::Radio(radio)) = &loaded_control.control else {
            panic!("restore defaults should expose radio options");
        };
        assert_eq!(
            radio
                .radio_control_options
                .iter()
                .map(|option| option.id)
                .collect::<Vec<_>>(),
            vec![
                VCP_RESTORE_FACTORY_DEFAULTS,
                VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST,
                VCP_RESTORE_FACTORY_GEOMETRY,
                VCP_RESTORE_FACTORY_COLOR,
            ]
        );

        for value in [
            VCP_RESTORE_FACTORY_DEFAULTS,
            VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST,
            VCP_RESTORE_FACTORY_GEOMETRY,
            VCP_RESTORE_FACTORY_COLOR,
        ] {
            assert!(validate_value(loaded_control, value).is_ok());
        }
        assert!(matches!(
            validate_value(loaded_control, 0x07),
            Err(MonitorError::InvalidOption { .. })
        ));
    }
}
