use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitor, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    GetVCPFeatureAndVCPFeatureReply, QueryDisplayConfig, SetVCPFeature,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, MC_VCP_CODE_TYPE,
    PHYSICAL_MONITOR, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{BOOL, ERROR_SUCCESS, HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplayMonitors, EnumDisplaySettingsExW, GetMonitorInfoW,
    CDS_UPDATEREGISTRY, DEVMODEW, DISP_CHANGE_BADMODE, DISP_CHANGE_SUCCESSFUL, DM_DISPLAYFREQUENCY,
    DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_FLAGS,
    ENUM_DISPLAY_SETTINGS_MODE, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY};

use crate::db::{default_standard_vcps, DisplayDatabase};
use crate::error::DisplayError;
use crate::types::{
    restore_defaults_control, Display, DisplayControl, DisplayControlRadio, DisplayControlType,
    RadioControlOption, CTRL_ID_INFORMATION, CTRL_ID_REFRESH_RATE, CTRL_ID_RESOLUTION,
    CTRL_ID_RESTORE_DEFAULTS, DEFAULT_VCP_WRITE_DELAY_MS,
};

struct PhysicalDisplayGuard {
    displays: Vec<PHYSICAL_MONITOR>,
}

impl PhysicalDisplayGuard {
    fn from_display_handle(display_handle: HMONITOR) -> Result<Self, DisplayError> {
        let mut count: u32 = 0;
        unsafe {
            GetNumberOfPhysicalMonitorsFromHMONITOR(display_handle, &mut count).map_err(|e| {
                DisplayError::Win32 {
                    api: "GetNumberOfPhysicalMonitorsFromHMONITOR",
                    message: e.to_string(),
                }
            })?;
        }
        let mut displays = vec![PHYSICAL_MONITOR::default(); count as usize];
        if count > 0 {
            unsafe {
                GetPhysicalMonitorsFromHMONITOR(display_handle, &mut displays).map_err(|e| {
                    DisplayError::Win32 {
                        api: "GetPhysicalMonitorsFromHMONITOR",
                        message: e.to_string(),
                    }
                })?;
            }
        }
        Ok(Self { displays })
    }

    fn handle_at(&self, idx: usize) -> Option<HANDLE> {
        self.displays.get(idx).map(|m| m.hPhysicalMonitor)
    }
}

impl Drop for PhysicalDisplayGuard {
    fn drop(&mut self) {
        for pm in &self.displays {
            unsafe {
                let _ = DestroyPhysicalMonitor(pm.hPhysicalMonitor);
            }
        }
    }
}

pub fn enumerate_displays() -> Result<Vec<Display>, DisplayError> {
    let mut display_handles: Vec<HMONITOR> = Vec::new();
    unsafe extern "system" fn enum_proc(
        display_handle: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let vec = &mut *(lparam.0 as *mut Vec<HMONITOR>);
        vec.push(display_handle);
        BOOL(1)
    }

    unsafe {
        let ok = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut display_handles as *mut Vec<HMONITOR> as isize),
        );
        if !ok.as_bool() {
            return Err(DisplayError::Win32 {
                api: "EnumDisplayMonitors",
                message: "failed to enumerate displays".into(),
            });
        }
    }

    let ccd_targets = query_ccd_target_names().unwrap_or_default();
    let db = DisplayDatabase::load()?;
    let mut result = Vec::new();

    for display_handle in display_handles {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            if !GetMonitorInfoW(display_handle, &mut info as *mut _ as *mut _).as_bool() {
                continue;
            }
        }
        let gdi_device_name = utf16_to_string(&info.szDevice);
        let targets_for_gdi = ccd_targets.get(&gdi_device_name);

        match PhysicalDisplayGuard::from_display_handle(display_handle) {
            Ok(guard) if !guard.displays.is_empty() => {
                for (phys_idx, pm) in guard.displays.iter().enumerate() {
                    let desc_buf = pm.szPhysicalMonitorDescription;
                    let fallback_desc = utf16_to_string(&desc_buf);
                    let (pnp_id, friendly_name, serial_number) = targets_for_gdi
                        .and_then(|v| v.get(phys_idx).or_else(|| v.first()))
                        .cloned()
                        .unwrap_or_else(|| ("GENERIC".to_string(), fallback_desc.clone(), None));

                    let profile = db.get(&pnp_id);
                    let name = profile
                        .map(|p| p.model_name.clone())
                        .or_else(|| (!friendly_name.is_empty()).then_some(friendly_name))
                        .or_else(|| (!fallback_desc.is_empty()).then_some(fallback_desc))
                        .unwrap_or_else(|| gdi_device_name.clone());
                    let manufacturer = profile
                        .map(|p| p.manufacturer.clone())
                        .unwrap_or_else(|| pnp_id.chars().take(3).collect());
                    let comm_method = profile
                        .map(|p| p.comm_method.clone())
                        .unwrap_or_else(|| "DDC/CI (HL)".into());
                    let vcp_write_delay_ms = profile
                        .map(|p| p.vcp_write_delay_ms)
                        .unwrap_or(DEFAULT_VCP_WRITE_DELAY_MS);

                    result.push(Display {
                        id: format!("{gdi_device_name}#{pnp_id}#{phys_idx}"),
                        pnp_id,
                        name,
                        gdi_device_name: gdi_device_name.clone(),
                        comm_method,
                        vcp_write_delay_ms,
                        manufacturer,
                        serial_number,
                        physical_index: phys_idx,
                        display_handle_raw: display_handle.0 as isize,
                    });
                }
            }
            _ => {
                let (pnp_id, friendly_name, serial_number) = targets_for_gdi
                    .and_then(|v| v.first())
                    .cloned()
                    .unwrap_or_else(|| ("GENERIC".to_string(), gdi_device_name.clone(), None));

                let profile = db.get(&pnp_id);
                let name = profile
                    .map(|p| p.model_name.clone())
                    .or_else(|| (!friendly_name.is_empty()).then_some(friendly_name))
                    .unwrap_or_else(|| gdi_device_name.clone());
                let manufacturer = profile
                    .map(|p| p.manufacturer.clone())
                    .unwrap_or_else(|| pnp_id.chars().take(3).collect());
                let vcp_write_delay_ms = profile
                    .map(|p| p.vcp_write_delay_ms)
                    .unwrap_or(DEFAULT_VCP_WRITE_DELAY_MS);

                result.push(Display {
                    id: format!("{gdi_device_name}#{pnp_id}#0"),
                    pnp_id,
                    name,
                    gdi_device_name: gdi_device_name.clone(),
                    comm_method: "GDI Only".into(),
                    vcp_write_delay_ms,
                    manufacturer,
                    serial_number,
                    physical_index: 0,
                    display_handle_raw: display_handle.0 as isize,
                });
            }
        }
    }

    Ok(result)
}

pub fn load_controls(display: &Display) -> Result<Vec<DisplayControl>, DisplayError> {
    let db = DisplayDatabase::load()?;

    let mut controls = Vec::new();

    // 1. Information (type: none)
    controls.push(DisplayControl {
        name: "Information".into(),
        desc: "".into(), // Information doesn't need a control description, as it is just a display of the display's properties.
        id: CTRL_ID_INFORMATION,
        old_val: 0,
        val: 0,
        modified: false,
        control: None,
    });

    // 2. Windows DisplayConfig/GDI Resolution & Refresh Rate
    let (res_ctrl, hz_ctrl) = build_display_mode_controls(&display.gdi_device_name)?;
    controls.push(res_ctrl);
    controls.push(hz_ctrl);

    // 3. DDC/CI VCP controls from PnP DB (or standard fallback)
    if display.comm_method != "GDI Only" {
        let display_handle = HMONITOR(display.display_handle_raw as *mut _);
        if let Ok(guard) = PhysicalDisplayGuard::from_display_handle(display_handle) {
            if let Some(handle) = guard.handle_at(display.physical_index) {
                let defs = db
                    .get(&display.pnp_id)
                    .map(|p| p.controls.clone())
                    .unwrap_or_else(default_standard_vcps);

                for def in defs {
                    if let Ok((cur, max)) = read_vcp(handle, def.vcp as u8) {
                        let effective_max = if max == 0 { cur.max(100) } else { max.max(cur) };
                        let ctrl_type = def.to_control_type(0, effective_max);
                        controls.push(DisplayControl {
                            name: def.name,
                            desc: def.desc,
                            id: def.vcp,
                            old_val: cur,
                            val: cur,
                            modified: false,
                            control: Some(ctrl_type),
                        });
                    }
                }
                controls.push(restore_defaults_control());
            }
        }
    }

    Ok(controls)
}

pub fn refresh_control(
    display: &Display,
    control: &DisplayControl,
) -> Result<DisplayControl, DisplayError> {
    let mut updated = control.clone();
    match control.id {
        CTRL_ID_INFORMATION | CTRL_ID_RESTORE_DEFAULTS => Ok(updated),
        CTRL_ID_RESOLUTION | CTRL_ID_REFRESH_RATE => {
            let (res_ctrl, hz_ctrl) = build_display_mode_controls(&display.gdi_device_name)?;
            Ok(if control.id == CTRL_ID_RESOLUTION {
                res_ctrl
            } else {
                hz_ctrl
            })
        }
        vcp => {
            let display_handle = HMONITOR(display.display_handle_raw as *mut _);
            let guard = PhysicalDisplayGuard::from_display_handle(display_handle)?;
            let handle = guard
                .handle_at(display.physical_index)
                .ok_or_else(|| DisplayError::DisplayNotFound(display.id.clone()))?;
            let (cur, _max) = read_vcp(handle, vcp as u8)?;
            updated.old_val = cur;
            updated.val = cur;
            updated.modified = false;
            Ok(updated)
        }
    }
}

pub fn apply_control(
    display: &Display,
    control: &DisplayControl,
    val: u32,
) -> Result<DisplayControl, DisplayError> {
    let result = match control.id {
        CTRL_ID_INFORMATION => Ok(()),
        CTRL_ID_RESTORE_DEFAULTS => write_vcp(display, val as u8, 1),
        CTRL_ID_RESOLUTION => {
            let w = val >> 16;
            let h = val & 0xFFFF;
            apply_display_mode(&display.gdi_device_name, Some((w, h)), None)
        }
        CTRL_ID_REFRESH_RATE => apply_display_mode(&display.gdi_device_name, None, Some(val)),
        vcp => write_vcp(display, vcp as u8, val),
    };
    result?;
    std::thread::sleep(Duration::from_millis(display.vcp_write_delay_ms));
    refresh_control(display, control)
}

fn write_vcp(display: &Display, code: u8, val: u32) -> Result<(), DisplayError> {
    let display_handle = HMONITOR(display.display_handle_raw as *mut _);
    let guard = PhysicalDisplayGuard::from_display_handle(display_handle)?;
    let handle = guard
        .handle_at(display.physical_index)
        .ok_or_else(|| DisplayError::DisplayNotFound(display.id.clone()))?;
    let write_result = unsafe {
        let ok = SetVCPFeature(handle, code, val);
        if ok == 0 {
            Err(DisplayError::Win32 {
                api: "SetVCPFeature",
                message: format!("failed to write VCP {code:#04x} = {val}"),
            })
        } else {
            Ok(())
        }
    };
    drop(guard);
    write_result
}

fn read_vcp(handle: HANDLE, code: u8) -> Result<(u32, u32), DisplayError> {
    let mut vcp_type = MC_VCP_CODE_TYPE::default();
    let mut current = 0u32;
    let mut maximum = 0u32;
    unsafe {
        let ok = GetVCPFeatureAndVCPFeatureReply(
            handle,
            code,
            Some(&mut vcp_type),
            &mut current,
            Some(&mut maximum),
        );
        if ok == 0 {
            return Err(DisplayError::UnsupportedControl(code as u32));
        }
    }
    Ok((current, maximum))
}

fn build_display_mode_controls(
    gdi_device_name: &str,
) -> Result<(DisplayControl, DisplayControl), DisplayError> {
    let device_wide = to_wide(gdi_device_name);
    let mut current_dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };

    unsafe {
        if !EnumDisplaySettingsExW(
            PCWSTR(device_wide.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut current_dm,
            ENUM_DISPLAY_SETTINGS_FLAGS::default(),
        )
        .as_bool()
        {
            return Err(DisplayError::Win32 {
                api: "EnumDisplaySettingsExW",
                message: format!("failed to read current mode for {gdi_device_name}"),
            });
        }
    }

    let cur_res_id = (current_dm.dmPelsWidth << 16) | (current_dm.dmPelsHeight & 0xFFFF);
    let cur_hz = current_dm.dmDisplayFrequency;

    let mut resolutions = BTreeSet::new();
    let mut refresh_rates = BTreeSet::new();
    let mut mode_idx = 0u32;

    loop {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let ok = unsafe {
            EnumDisplaySettingsExW(
                PCWSTR(device_wide.as_ptr()),
                ENUM_DISPLAY_SETTINGS_MODE(mode_idx),
                &mut dm,
                ENUM_DISPLAY_SETTINGS_FLAGS::default(),
            )
            .as_bool()
        };
        if !ok {
            break;
        }
        mode_idx += 1;
        if dm.dmPelsWidth == 0 || dm.dmPelsHeight == 0 || dm.dmDisplayFrequency == 0 {
            continue;
        }
        if current_dm.dmBitsPerPel > 0 && dm.dmBitsPerPel != current_dm.dmBitsPerPel {
            continue;
        }
        resolutions.insert((dm.dmPelsWidth, dm.dmPelsHeight));
        if dm.dmPelsWidth == current_dm.dmPelsWidth && dm.dmPelsHeight == current_dm.dmPelsHeight {
            refresh_rates.insert(dm.dmDisplayFrequency);
        }
    }

    let res_options = resolutions
        .into_iter()
        .map(|(w, h)| RadioControlOption {
            name: format!("{w} x {h}"),
            id: (w << 16) | (h & 0xFFFF),
        })
        .collect();

    let hz_options = refresh_rates
        .into_iter()
        .map(|hz| RadioControlOption {
            name: format!("{hz} Hz"),
            id: hz,
        })
        .collect();

    let res_ctrl = DisplayControl {
        name: "Resolution".into(),
        desc:
            "Sets desktop resolution via Windows EnumDisplaySettingsExW / ChangeDisplaySettingsExW."
                .into(),
        id: CTRL_ID_RESOLUTION,
        old_val: cur_res_id,
        val: cur_res_id,
        modified: false,
        control: Some(DisplayControlType::Radio(DisplayControlRadio {
            radio_control_options: res_options,
        })),
    };

    let hz_ctrl = DisplayControl {
        name: "Refresh Rate".into(),
        desc: "Sets active refresh rate (Hz) for the current resolution via Windows GDI.".into(),
        id: CTRL_ID_REFRESH_RATE,
        old_val: cur_hz,
        val: cur_hz,
        modified: false,
        control: Some(DisplayControlType::Radio(DisplayControlRadio {
            radio_control_options: hz_options,
        })),
    };

    Ok((res_ctrl, hz_ctrl))
}

fn apply_display_mode(
    gdi_device_name: &str,
    resolution: Option<(u32, u32)>,
    refresh_hz: Option<u32>,
) -> Result<(), DisplayError> {
    let device_wide = to_wide(gdi_device_name);
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };

    unsafe {
        if !EnumDisplaySettingsExW(
            PCWSTR(device_wide.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut dm,
            ENUM_DISPLAY_SETTINGS_FLAGS::default(),
        )
        .as_bool()
        {
            return Err(DisplayError::Win32 {
                api: "EnumDisplaySettingsExW",
                message: "failed to read current mode".into(),
            });
        }
    }

    if let Some((w, h)) = resolution {
        dm.dmPelsWidth = w;
        dm.dmPelsHeight = h;
        dm.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT;
    }
    if let Some(hz) = refresh_hz {
        dm.dmDisplayFrequency = hz;
        dm.dmFields |= DM_DISPLAYFREQUENCY;
    }

    let mut status = unsafe {
        ChangeDisplaySettingsExW(
            PCWSTR(device_wide.as_ptr()),
            Some(&dm),
            None,
            CDS_UPDATEREGISTRY,
            None,
        )
    };
    if status == DISP_CHANGE_BADMODE && resolution.is_some() && refresh_hz.is_none() {
        dm.dmFields &= !DM_DISPLAYFREQUENCY;
        dm.dmDisplayFrequency = 0;
        status = unsafe {
            ChangeDisplaySettingsExW(
                PCWSTR(device_wide.as_ptr()),
                Some(&dm),
                None,
                CDS_UPDATEREGISTRY,
                None,
            )
        };
    }
    if status != DISP_CHANGE_SUCCESSFUL {
        return Err(DisplayError::DisplayModeFailed(status.0));
    }
    Ok(())
}

fn query_ccd_target_names(
) -> Result<HashMap<String, Vec<(String, String, Option<String>)>>, DisplayError> {
    let mut num_paths = 0u32;
    let mut num_modes = 0u32;
    unsafe {
        let err =
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes);
        if err != ERROR_SUCCESS {
            return Err(DisplayError::Win32 {
                api: "GetDisplayConfigBufferSizes",
                message: format!("error {}", err.0),
            });
        }
    }

    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
    unsafe {
        let err = QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        );
        if err != ERROR_SUCCESS {
            return Err(DisplayError::Win32 {
                api: "QueryDisplayConfig",
                message: format!("error {}", err.0),
            });
        }
    }

    let mut out: HashMap<String, Vec<(String, String, Option<String>)>> = HashMap::new();
    for path in paths.iter().take(num_paths as usize) {
        let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        let src_err = unsafe { DisplayConfigGetDeviceInfo(&mut source_name.header) };
        if src_err != ERROR_SUCCESS.0 as i32 {
            continue;
        }
        let gdi_name = utf16_to_string(&source_name.viewGdiDeviceName);

        let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };
        let err = unsafe { DisplayConfigGetDeviceInfo(&mut target_name.header) };
        if err == ERROR_SUCCESS.0 as i32 {
            let friendly = utf16_to_string(&target_name.monitorFriendlyDeviceName);
            let dev_path = utf16_to_string(&target_name.monitorDevicePath);
            let pnp = extract_pnp_id(&dev_path).unwrap_or_else(|| "GENERIC".into());
            let serial_number = read_display_serial(&dev_path);
            out.entry(gdi_name)
                .or_default()
                .push((pnp, friendly, serial_number));
        }
    }
    Ok(out)
}

fn read_display_serial(device_path: &str) -> Option<String> {
    let mut parts = device_path.split('#');
    parts.next()?;
    let pnp_id = parts.next()?;
    let instance_id = parts.next()?;
    if pnp_id.is_empty() || instance_id.is_empty() {
        return None;
    }

    let subkey = to_wide(&format!(
        "SYSTEM\\CurrentControlSet\\Enum\\DISPLAY\\{pnp_id}\\{instance_id}\\Device Parameters"
    ));
    let value_name = to_wide("EDID");
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            None,
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || size < 128 {
        return None;
    }

    let mut edid = vec![0u8; size as usize];
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            Some(edid.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    edid.truncate(size as usize);
    extract_edid_serial_number(&edid)
}

fn extract_edid_serial_number(edid: &[u8]) -> Option<String> {
    if edid.len() < 128 {
        return None;
    }

    for descriptor in edid[54..126].chunks_exact(18) {
        if descriptor[..5] == [0, 0, 0, 0xff, 0] {
            let serial = String::from_utf8_lossy(&descriptor[5..18])
                .trim_matches(|character: char| character == '\0' || character.is_whitespace())
                .to_string();
            if !serial.is_empty() {
                return Some(serial);
            }
        }
    }

    let serial = u32::from_le_bytes(edid[12..16].try_into().ok()?);
    if serial == 0 || serial == u32::MAX {
        None
    } else {
        Some(serial.to_string())
    }
}

fn extract_pnp_id(device_path: &str) -> Option<String> {
    // Device paths look like: \\?\DISPLAY#LEN67C5#5&...
    device_path
        .split('#')
        .nth(1)
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
}

fn utf16_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..len])
        .to_string_lossy()
        .into_owned()
}

fn to_wide(s: &str) -> Vec<u16> {
    OsString::from(s).encode_wide().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::extract_edid_serial_number;

    #[test]
    fn edid_serial_prefers_text_descriptor() {
        let mut edid = [0; 128];
        edid[12..16].copy_from_slice(&12345u32.to_le_bytes());
        edid[57] = 0xff;
        edid[59..65].copy_from_slice(b"ABC123");

        assert_eq!(extract_edid_serial_number(&edid), Some("ABC123".into()));
    }

    #[test]
    fn edid_serial_uses_numeric_field_when_no_text_descriptor_exists() {
        let mut edid = [0; 128];
        edid[12..16].copy_from_slice(&12345u32.to_le_bytes());

        assert_eq!(extract_edid_serial_number(&edid), Some("12345".into()));
    }
}
