//! DDC handles exist only during one serialized native operation.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tapmypc_core::monitors::{MonitorController, MonitorError, MonitorStatus};
use windows::{
    Win32::{
        Devices::Display::*,
        Foundation::{BOOL, HANDLE, LPARAM, RECT},
        Graphics::Gdi::*,
    },
    core::PCWSTR,
};
use wmi::WMIConnection;

#[derive(Default)]
pub struct WindowsMonitors {
    cached: Vec<MonitorStatus>,
    refreshed: Option<Instant>,
    confirmed_power: std::collections::HashSet<String>,
}
struct Panel {
    id: String,
    name: String,
    path: String,
    handle: Option<HANDLE>,
}
#[derive(Default)]
struct Panels {
    items: Vec<Panel>,
    handles: Vec<Vec<PHYSICAL_MONITOR>>,
}
impl Drop for Panels {
    fn drop(&mut self) {
        for handles in &self.handles {
            unsafe {
                let _ = DestroyPhysicalMonitors(handles);
            }
        }
    }
}
fn text(value: &[u16]) -> String {
    String::from_utf16_lossy(&value[..value.iter().position(|c| *c == 0).unwrap_or(value.len())])
}
unsafe extern "system" fn enumerate(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // Never unwind across the Windows callback ABI.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        let panels = &mut *(data.0 as *mut Panels);
        if panels.items.len() >= 64 {
            return BOOL(0);
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
            return BOOL(1);
        }
        let mut device = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        let name = text(&info.szDevice).replace(r"\\.\", "");
        let path =
            if EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut device, 1).as_bool() {
                let path = text(&device.DeviceID);
                if path.is_empty() {
                    text(&info.szDevice)
                } else {
                    path
                }
            } else {
                text(&info.szDevice)
            };
        let mut count = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).is_ok()
            && count > 0
            && count <= 64
        {
            let mut handles = vec![PHYSICAL_MONITOR::default(); count as usize];
            if GetPhysicalMonitorsFromHMONITOR(monitor, &mut handles).is_ok() {
                // Establish ownership before allocating strings for individual panels.
                panels.handles.push(handles);
                for (index, physical) in panels.handles.last().unwrap().iter().enumerate() {
                    let description = physical.szPhysicalMonitorDescription;
                    panels.items.push(Panel {
                        id: format!("monitor:{path}:{index}"),
                        name: format!("{name} · {}", text(&description)),
                        path: path.clone(),
                        handle: Some(physical.hPhysicalMonitor),
                    });
                }
                return BOOL(1);
            }
        }
        panels.items.push(Panel {
            id: format!("monitor:{path}:0"),
            name,
            path,
            handle: None,
        });
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}
fn panels() -> Result<Panels, MonitorError> {
    let mut panels = Panels::default();
    if !unsafe {
        EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enumerate),
            LPARAM((&mut panels as *mut Panels) as isize),
        )
    }
    .as_bool()
    {
        return Err(MonitorError::Failed("Display enumeration failed".into()));
    }
    Ok(panels)
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WmiPanel {
    instance_name: String,
    current_brightness: u8,
}
fn wmi_read() -> Vec<WmiPanel> {
    WMIConnection::with_namespace_path(r"ROOT\WMI").and_then(|c| c.raw_query("SELECT InstanceName, CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")).unwrap_or_default()
}
fn normalized(value: &str) -> String {
    let value = value.replace('#', "\\");
    let mut value = value.trim_start_matches(['\\', '?']).to_uppercase();
    if let Some((prefix, suffix)) = value.rsplit_once('_')
        && suffix.parse::<u32>().is_ok()
    {
        value = prefix.into();
    }
    value
}
fn match_wmi<'a>(panel: &Panel, count: usize, rows: &'a [WmiPanel]) -> Option<&'a WmiPanel> {
    rows.iter()
        .find(|r| normalized(&panel.path).starts_with(&normalized(&r.instance_name)))
        .or_else(|| {
            if count == 1 && rows.len() == 1 {
                rows.first()
            } else {
                None
            }
        })
}
fn brightness(handle: HANDLE) -> Option<(u32, u32, u32, bool)> {
    let (mut min, mut current, mut max) = (0, 0, 0);
    if unsafe { GetMonitorBrightness(handle, &mut min, &mut current, &mut max) } != 0 && max > min {
        return Some((min, current, max, false));
    }
    if unsafe { GetVCPFeatureAndVCPFeatureReply(handle, 0x10, None, &mut current, Some(&mut max)) }
        != 0
        && max > 0
    {
        return Some((0, current, max, true));
    }
    None
}
impl MonitorController for WindowsMonitors {
    fn list(&mut self) -> Result<Vec<MonitorStatus>, MonitorError> {
        if self
            .refreshed
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return Ok(self.cached.clone());
        }
        let panels = panels()?;
        let wmi = wmi_read();
        let mut result = vec![];
        self.confirmed_power.clear();
        for panel in &panels.items {
            let mut value = panel
                .handle
                .and_then(brightness)
                .map(|(min, current, max, _)| {
                    (((current as f64 - min as f64) * 100.0 / (max - min) as f64).round_ties_even()
                        as i32)
                        .clamp(0, 100)
                });
            if let Some(built_in) = match_wmi(panel, panels.items.len(), &wmi) {
                value = Some(built_in.current_brightness as i32);
            }
            let mut state = 0;
            let mut power = panel.handle.is_some_and(|h| unsafe { GetVCPFeatureAndVCPFeatureReply(h, 0xD6, None, &mut state, None) } != 0);
            let mut is_on = if power {
                match state {
                    1 => Some(true),
                    2..=5 => Some(false),
                    _ => None,
                }
            } else {
                None
            };
            if power && is_on.is_some() {
                self.confirmed_power.insert(panel.id.clone());
            }
            if !power
                && self
                    .cached
                    .iter()
                    .any(|old| old.id == panel.id && old.can_set_power && old.is_on == Some(false))
            {
                power = true;
                is_on = Some(false);
            }
            result.push(MonitorStatus { id: panel.id.clone(), name: panel.name.clone(), brightness: value,
                can_set_brightness: value.is_some(), can_set_power: power, is_on,
                message: Some(if value.is_none() && !power { "Brightness and individual power control are unavailable. Check DDC/CI in the monitor settings." }
                    else if !power { "Individual power control is unavailable for this display." }
                    else { "Some monitors need their physical button to wake after being turned off." }.into()) });
        }
        for old in self.cached.iter().filter(|old| old.is_on == Some(false)) {
            if !result.iter().any(|m| m.id == old.id) {
                let mut old = old.clone();
                old.can_set_brightness = false;
                old.can_set_power = false;
                old.message = Some(
                    "Display is unreachable. Use its physical button to wake it, then refresh."
                        .into(),
                );
                result.push(old);
            }
        }
        self.cached = result.clone();
        self.refreshed = Some(Instant::now());
        Ok(result)
    }
    fn set_brightness(&mut self, id: &str, value: i32) -> Result<(), MonitorError> {
        if !(0..=100).contains(&value) {
            return Err(MonitorError::InvalidRequest);
        }
        self.refreshed = None;
        let panels = panels()?;
        let panel = panels
            .items
            .iter()
            .find(|p| p.id == id)
            .ok_or(MonitorError::InvalidRequest)?;
        let rows = wmi_read();
        if let Some(built_in) = match_wmi(panel, panels.items.len(), &rows) {
            return wmi_set(&built_in.instance_name, value as u8);
        }
        let handle = panel.handle.ok_or(MonitorError::Unavailable)?;
        let (min, _, max, vcp) = brightness(handle).ok_or(MonitorError::Unavailable)?;
        let raw = min + ((max - min) as f64 * value as f64 / 100.0).round_ties_even() as u32;
        let accepted = unsafe {
            if vcp {
                SetVCPFeature(handle, 0x10, raw)
            } else {
                SetMonitorBrightness(handle, raw)
            }
        };
        if accepted == 0 {
            return Err(MonitorError::Failed(
                "Windows rejected monitor brightness".into(),
            ));
        }
        Ok(())
    }
    fn set_power(&mut self, id: &str, enabled: bool) -> Result<(), MonitorError> {
        self.refreshed = None;
        let panels = panels()?;
        let panel = panels
            .items
            .iter()
            .find(|p| p.id == id)
            .ok_or(MonitorError::Unavailable)?;
        let handle = panel.handle.ok_or(MonitorError::Unavailable)?;
        if unsafe { SetVCPFeature(handle, 0xD6, if enabled { 1 } else { 4 }) } == 0 {
            return Err(MonitorError::Failed(
                "Windows rejected monitor power".into(),
            ));
        }
        // Do not invent a confirmed power state when the monitor stops replying.
        self.confirmed_power.remove(id);
        if let Some(previous) = self.cached.iter_mut().find(|m| m.id == id) {
            previous.is_on = Some(enabled);
        }
        Ok(())
    }
    fn power_state_confirmed(&self, id: &str) -> bool {
        self.confirmed_power.contains(id)
    }
}
fn wmi_set(instance: &str, value: u8) -> Result<(), MonitorError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Method {
        instance_name: String,
        #[serde(rename = "__PATH")]
        path: String,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "PascalCase")]
    struct Input {
        timeout: u32,
        brightness: u8,
    }
    #[derive(Deserialize)]
    #[serde(rename = "WmiMonitorBrightnessMethods")]
    struct Methods;
    #[derive(Deserialize)]
    struct Output {
        #[serde(rename = "ReturnValue")]
        result: u32,
    }
    let run = || -> Result<(), Box<dyn std::error::Error>> {
        let connection = WMIConnection::with_namespace_path(r"ROOT\WMI")?;
        let rows: Vec<Method> = connection.raw_query(
            "SELECT InstanceName, __PATH FROM WmiMonitorBrightnessMethods WHERE Active=TRUE",
        )?;
        let row = rows
            .into_iter()
            .find(|m| m.instance_name == instance)
            .ok_or("Built-in monitor disconnected")?;
        let output: Output = connection.exec_instance_method::<Methods, _>(
            row.path,
            "WmiSetBrightness",
            Input {
                timeout: 0,
                brightness: value,
            },
        )?;
        if output.result != 0 {
            return Err("Windows rejected built-in brightness".into());
        }
        Ok(())
    };
    run().map_err(|_| MonitorError::Failed("Built-in brightness change failed".into()))
}
