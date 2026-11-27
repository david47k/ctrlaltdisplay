pub mod db;
pub mod error;
pub mod types;

#[cfg(any(not(windows), test))]
mod mock;
#[cfg(windows)]
mod win32;

#[cfg(not(windows))]
use mock as backend;
#[cfg(windows)]
use win32 as backend;

pub use error::DisplayError;
pub use types::{
    Display, DisplayControl, DisplayControlBar, DisplayControlRadio, DisplayControlType,
    RadioControlOption, CTRL_ID_INFORMATION, CTRL_ID_REFRESH_RATE, CTRL_ID_RESOLUTION,
    CTRL_ID_RESTORE_DEFAULTS, DEFAULT_VCP_WRITE_DELAY_MS, VCP_RESTORE_FACTORY_COLOR,
    VCP_RESTORE_FACTORY_DEFAULTS, VCP_RESTORE_FACTORY_GEOMETRY,
    VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST,
};

/// Returns all detected displays with identity and communication metadata.
pub fn get_display_list() -> Result<Vec<Display>, DisplayError> {
    backend::enumerate_displays()
}

/// Returns all supported controls for the given display.
pub fn get_display_controls(display: &Display) -> Result<Vec<DisplayControl>, DisplayError> {
    backend::load_controls(display)
}

/// Refreshes a single control's current value from hardware / Windows APIs.
pub fn get_display_control(
    display: &Display,
    control: &DisplayControl,
) -> Result<DisplayControl, DisplayError> {
    backend::refresh_control(display, control)
}

/// Validates and applies a new value for the given display control.
pub fn set_display_control(
    display: &Display,
    control: &DisplayControl,
    val: u32,
) -> Result<DisplayControl, DisplayError> {
    validate_value(control, val)?;
    backend::apply_control(display, control, val)
}

fn validate_value(control: &DisplayControl, val: u32) -> Result<(), DisplayError> {
    if control.id == CTRL_ID_RESTORE_DEFAULTS
        && ![
            VCP_RESTORE_FACTORY_DEFAULTS,
            VCP_RESTORE_FACTORY_LUMINANCE_CONTRAST,
            VCP_RESTORE_FACTORY_GEOMETRY,
            VCP_RESTORE_FACTORY_COLOR,
        ]
        .contains(&val)
    {
        return Err(DisplayError::InvalidOption {
            control: control.name.clone(),
            val,
        });
    }

    match &control.control {
        None => Ok(()),
        Some(DisplayControlType::Bar(bar)) => {
            if val < bar.min || val > bar.max {
                Err(DisplayError::ValueOutOfRange {
                    control: control.name.clone(),
                    val,
                    min: bar.min,
                    max: bar.max,
                })
            } else {
                Ok(())
            }
        }
        Some(DisplayControlType::Radio(radio)) => {
            if radio.radio_control_options.iter().any(|o| o.id == val) {
                Ok(())
            } else {
                Err(DisplayError::InvalidOption {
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
        let displays = mock::enumerate_displays().unwrap();
        let controls = mock::load_controls(&displays[0]).unwrap();
        let brightness = controls.iter().find(|c| c.id == 0x10).unwrap();
        assert!(validate_value(brightness, 80).is_ok());
        assert!(validate_value(brightness, 150).is_err());

        let hdr = controls.iter().find(|c| c.id == 0xEF).unwrap();
        assert!(validate_value(hdr, 6).is_ok());
        assert!(validate_value(hdr, 99).is_err());
    }

    #[test]
    fn mock_apply_and_refresh_roundtrip() {
        let displays = mock::enumerate_displays().unwrap();
        let controls = mock::load_controls(&displays[0]).unwrap();
        let contrast = controls.iter().find(|c| c.id == 0x12).unwrap();

        let applied = mock::apply_control(&displays[0], contrast, 64).unwrap();
        assert_eq!(applied.val, 64);
        let refreshed = mock::refresh_control(&displays[0], contrast).unwrap();
        assert_eq!(refreshed.val, 64);
        assert_eq!(refreshed.old_val, 64);
        assert!(!refreshed.modified);
    }

    #[test]
    fn validates_restore_defaults_vcp_options() {
        let displays = mock::enumerate_displays().unwrap();
        let controls = mock::load_controls(&displays[0]).unwrap();
        let loaded_control = controls
            .iter()
            .find(|control| control.id == CTRL_ID_RESTORE_DEFAULTS)
            .expect("restore defaults control should be available");
        let Some(DisplayControlType::Radio(radio)) = &loaded_control.control else {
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
            Err(DisplayError::InvalidOption { .. })
        ));
    }
}
