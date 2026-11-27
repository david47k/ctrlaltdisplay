use thiserror::Error;

#[derive(Debug, Error)]
pub enum DisplayError {
    #[error("display not found: {0}")]
    DisplayNotFound(String),

    #[error("control {0:#04x} is not supported on this display")]
    UnsupportedControl(u32),

    #[error("value {val} is out of range ({min}..={max}) for control {control}")]
    ValueOutOfRange {
        control: String,
        val: u32,
        min: u32,
        max: u32,
    },

    #[error("invalid radio option id {val} for control {control}")]
    InvalidOption { control: String, val: u32 },

    #[error("Win32 API call `{api}` failed: {message}")]
    Win32 { api: &'static str, message: String },

    #[error("display mode change failed with status code {0}")]
    DisplayModeFailed(i32),

    #[error("capability database error: {0}")]
    Database(String),
}
