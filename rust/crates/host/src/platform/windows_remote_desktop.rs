//! Read-only service/configuration inventory. Password settings are never requested or returned.
pub use crate::viewer_backend::{CaptureSettings, Status};
use serde::Deserialize;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows::{
    Win32::{
        NetworkManagement::IpHelper::*,
        Networking::WinSock::{AF_INET, AF_INET6},
        Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
        },
        System::WindowsProgramming::GetPrivateProfileIntW,
        UI::Shell::{FOLDERID_ProgramData, FOLDERID_ProgramFiles},
    },
    core::{PCWSTR, w},
};
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Service {
    state: String,
    path_name: Option<String>,
    process_id: u32,
}
pub fn read() -> Result<Status, String> {
    let _com =
        super::windows_audio::ComApartment::initialize().map_err(|_| "Service COM unavailable")?;
    let connection = wmi::WMIConnection::new().map_err(|_| "Service inventory unavailable")?;
    let rows: Vec<Service> = connection
        .raw_query("SELECT State,PathName,ProcessId FROM Win32_Service WHERE Name='uvnc_service'")
        .map_err(|_| "Service inventory failed")?;
    let Some(service) = rows.into_iter().next() else {
        return Ok(Status::default());
    };
    let executable =
        super::windows_paths::known(&FOLDERID_ProgramFiles)?.join(r"uvnc\UltraVNC\winvnc.exe");
    let expected = format!("\"{}\" -service", executable.display());
    let mut status = Status {
        installed: true,
        ..Default::default()
    };
    if !service
        .path_name
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case(&expected))
    {
        status.service_state = "Unrecognized service path".into();
        return Ok(status);
    }
    status.running = service.state == "Running";
    status.service_state = service.state;
    let filename = super::windows_paths::wide(&executable);
    status.version = version(&filename);
    let config = super::windows_paths::wide(
        &super::windows_paths::known(&FOLDERID_ProgramData)?.join(r"UltraVNC\ultravnc.ini"),
    );
    let setting = |section: &str, key: &str, fallback| {
        let section: Vec<_> = section.encode_utf16().chain(Some(0)).collect();
        let key: Vec<_> = key.encode_utf16().chain(Some(0)).collect();
        unsafe {
            GetPrivateProfileIntW(
                PCWSTR(section.as_ptr()),
                PCWSTR(key.as_ptr()),
                fallback,
                PCWSTR(config.as_ptr()),
            )
        }
    };
    status.capture_settings = CaptureSettings {
        max_fps: setting("poll", "MaxFPS", 25),
        keep_wallpaper: setting("admin", "RemoveWallpaper", 0) == 0,
    };
    status.configured = status.version.is_some()
        && [
            ("UseRegistry", 0),
            ("SocketConnect", 1),
            ("AllowLoopback", 1),
            ("LoopbackOnly", 1),
            ("PortNumber", 5900),
            ("AutoPortSelect", 0),
            ("HTTPConnect", 0),
            ("AuthRequired", 1),
        ]
        .iter()
        .all(|(key, value)| setting("admin", key, -1) == *value);
    match listeners(5900) {
        Ok(listeners) => {
            status.has_local_listener = listeners.len() == 1
                && listeners[0].0 == IpAddr::V4(Ipv4Addr::LOCALHOST)
                && service_owns_listener(
                    &connection,
                    service.process_id,
                    listeners[0].1,
                    &expected,
                );
            status.listener = Some(
                if listeners.is_empty() {
                    "Port 5900 has no active listener"
                } else if status.has_local_listener {
                    "127.0.0.1:5900 (local only)"
                } else {
                    "Port 5900 has unexpected bindings or ownership"
                }
                .into(),
            );
        }
        Err(_) => status.listener = Some("Port binding inventory unavailable".into()),
    }
    Ok(status)
}
// UltraVNC's SYSTEM service launches a direct worker in the interactive session.
// Non-admin users cannot open these SYSTEM processes to query their image paths.
// Trust only a same-name direct child of the SCM-verified service, with birth
// times ruling out a stale/reused parent PID. Recheck the live SCM PID afterward.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ProcessEvidence {
    process_id: u32,
    parent_process_id: u32,
    name: String,
    creation_date: Option<String>,
}
fn process_birth(value: &str) -> Option<i128> {
    if value.len() != 25
        || !value.is_ascii()
        || &value[14..15] != "."
        || !matches!(&value[21..22], "+" | "-")
    {
        return None;
    }
    let n = |start, end| value.get(start..end)?.parse::<u32>().ok();
    let date = time::Date::from_calendar_date(
        n(0, 4)? as i32,
        (n(4, 6)? as u8).try_into().ok()?,
        n(6, 8)? as u8,
    )
    .ok()?;
    let time = time::Time::from_hms_micro(
        n(8, 10)? as u8,
        n(10, 12)? as u8,
        n(12, 14)? as u8,
        n(15, 21)?,
    )
    .ok()?;
    let offset = n(22, 25)? as i32 * 60 * if &value[21..22] == "-" { -1 } else { 1 };
    Some(
        time::PrimitiveDateTime::new(date, time)
            .assume_offset(time::UtcOffset::from_whole_seconds(offset).ok()?)
            .unix_timestamp_nanos(),
    )
}
fn trusted_worker(service_pid: u32, owner_pid: u32, processes: &[ProcessEvidence]) -> bool {
    let root = processes
        .iter()
        .find(|p| p.process_id == service_pid && p.name.eq_ignore_ascii_case("winvnc.exe"));
    let worker = processes.iter().find(|p| {
        p.process_id == owner_pid
            && p.parent_process_id == service_pid
            && p.name.eq_ignore_ascii_case("winvnc.exe")
    });
    match (root, worker) {
        (Some(root), Some(worker)) => match (
            root.creation_date.as_deref().and_then(process_birth),
            worker.creation_date.as_deref().and_then(process_birth),
        ) {
            (Some(parent), Some(child)) => child >= parent,
            _ => false,
        },
        _ => false,
    }
}
fn service_owns_listener(
    connection: &wmi::WMIConnection,
    service_pid: u32,
    owner_pid: u32,
    expected_path: &str,
) -> bool {
    if service_pid == 0 || owner_pid == 0 {
        return false;
    }
    if service_pid == owner_pid {
        return true;
    }
    let query = format!(
        "SELECT ProcessId,ParentProcessId,Name,CreationDate FROM Win32_Process WHERE ProcessId={service_pid} OR ProcessId={owner_pid}"
    );
    let Ok(processes) = connection.raw_query::<ProcessEvidence>(&query) else {
        return false;
    };
    if !trusted_worker(service_pid, owner_pid, &processes) {
        return false;
    }
    let Ok(services) = connection.raw_query::<Service>(
        "SELECT State,PathName,ProcessId FROM Win32_Service WHERE Name='uvnc_service'",
    ) else {
        return false;
    };
    services.iter().any(|s| {
        s.process_id == service_pid
            && s.state == "Running"
            && s.path_name
                .as_deref()
                .is_some_and(|path| path.eq_ignore_ascii_case(expected_path))
    })
}

fn version(path: &[u16]) -> Option<String> {
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None) };
    if size == 0 || size > 1024 * 1024 {
        return None;
    }
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    unsafe {
        GetFileVersionInfoW(PCWSTR(path.as_ptr()), 0, size, buffer.as_mut_ptr().cast()).ok()?;
        let mut pointer = std::ptr::null_mut();
        let mut length = 0;
        if !VerQueryValueW(buffer.as_ptr().cast(), w!("\\"), &mut pointer, &mut length).as_bool()
            || length < std::mem::size_of::<VS_FIXEDFILEINFO>() as u32
            || pointer.is_null()
        {
            return None;
        }
        let info = pointer.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if info.dwSignature != 0xfeef04bd {
            return None;
        }
        Some(format!(
            "{}.{}.{}.{}",
            info.dwFileVersionMS >> 16,
            info.dwFileVersionMS & 65535,
            info.dwFileVersionLS >> 16,
            info.dwFileVersionLS & 65535
        ))
    }
}
pub fn listeners(port: u16) -> Result<Vec<(IpAddr, u32)>, String> {
    let mut result = vec![];
    for family in [AF_INET, AF_INET6] {
        let mut size = 0;
        let code = unsafe {
            GetExtendedTcpTable(
                None,
                &mut size,
                false,
                family.0 as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if code != 0 && code != 122 {
            return Err("TCP table unavailable".into());
        }
        let mut complete = false;
        for _ in 0..3 {
            if !(4..=1024 * 1024).contains(&size) {
                return Err("TCP table exceeds bound".into());
            }
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let code = unsafe {
                GetExtendedTcpTable(
                    Some(buffer.as_mut_ptr().cast()),
                    &mut size,
                    false,
                    family.0 as u32,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if code == 122 {
                continue;
            }
            if code != 0 {
                return Err("TCP table read failed".into());
            }
            let bytes = buffer.as_ptr().cast::<u8>();
            let count = unsafe { bytes.cast::<u32>().read_unaligned() } as usize;
            let row_size = if family == AF_INET {
                std::mem::size_of::<MIB_TCPROW_OWNER_PID>()
            } else {
                std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>()
            };
            if count
                .checked_mul(row_size)
                .and_then(|s| s.checked_add(4))
                .is_none_or(|needed| needed > size as usize)
            {
                return Err("Invalid TCP table layout".into());
            }
            for index in 0..count {
                let row = unsafe { bytes.add(4 + index * row_size) };
                if family == AF_INET {
                    let row = unsafe { row.cast::<MIB_TCPROW_OWNER_PID>().read_unaligned() };
                    if u16::from_be(row.dwLocalPort as u16) == port {
                        result.push((
                            IpAddr::V4(Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes())),
                            row.dwOwningPid,
                        ));
                    }
                } else {
                    let row = unsafe { row.cast::<MIB_TCP6ROW_OWNER_PID>().read_unaligned() };
                    if u16::from_be(row.dwLocalPort as u16) == port {
                        result.push((IpAddr::V6(Ipv6Addr::from(row.ucLocalAddr)), row.dwOwningPid));
                    }
                }
            }
            complete = true;
            break;
        }
        if !complete {
            return Err("TCP table changed repeatedly".into());
        }
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listener_inventory_identifies_only_the_owned_loopback_socket() {
        let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let rows = listeners(port).unwrap();
        assert_eq!(
            rows,
            vec![(IpAddr::V4(Ipv4Addr::LOCALHOST), std::process::id())]
        );
        drop(socket);
        assert!(listeners(port).unwrap().is_empty());
    }
    #[test]
    fn capture_worker_must_belong_to_the_live_service_and_not_a_reused_parent_pid() {
        let process = |pid, parent, name: &str, date: &str| ProcessEvidence {
            process_id: pid,
            parent_process_id: parent,
            name: name.into(),
            creation_date: Some(date.into()),
        };
        let mut evidence = vec![
            process(10, 1, "winvnc.exe", "20261125234834.391741+480"),
            process(20, 10, "winvnc.exe", "20261125234838.514424+480"),
        ];
        assert!(trusted_worker(10, 20, &evidence));
        evidence[1].parent_process_id = 11;
        assert!(!trusted_worker(10, 20, &evidence));
        evidence[1].parent_process_id = 10;
        evidence[1].creation_date = Some("20261125234830.000000+480".into());
        assert!(!trusted_worker(10, 20, &evidence));
        evidence[1].creation_date = Some("20261125234838.514424+480".into());
        evidence[1].name = "unrelated.exe".into();
        assert!(!trusted_worker(10, 20, &evidence));
        evidence[1].name = "winvnc.exe".into();
        evidence[0].creation_date = None;
        assert!(!trusted_worker(10, 20, &evidence));
        assert_eq!(
            process_birth("20261125234834.391741+480"),
            process_birth("20261125154834.391741+000")
        );
        assert!(process_birth("20261125234834.******+480").is_none());
    }
}
