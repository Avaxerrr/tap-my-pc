use tapmypc_core::power::PowerAction;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::{
        Power::{IsPwrHibernateAllowed, IsPwrSuspendAllowed, SetSuspendState},
        Shutdown::LockWorkStation,
    },
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
        },
        WindowsAndMessaging::{SMTO_ABORTIFHUNG, SendMessageTimeoutW},
    },
};

pub fn capabilities() -> (bool, bool) {
    unsafe {
        (
            IsPwrSuspendAllowed().as_bool(),
            IsPwrHibernateAllowed().as_bool(),
        )
    }
}
pub fn media(key: u16) -> Result<(), String> {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(key),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(key),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    if unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) } != 2 {
        return Err("Windows could not deliver the media/volume key.".into());
    }
    Ok(())
}
pub fn display_off() -> Result<(), String> {
    let mut result = 0;
    if unsafe {
        SendMessageTimeoutW(
            HWND(0xffffusize as *mut _),
            0x112,
            WPARAM(0xF170),
            LPARAM(2),
            SMTO_ABORTIFHUNG,
            2000,
            Some(&mut result),
        )
    }
    .0 == 0
    {
        Err("Display-off request did not complete.".into())
    } else {
        Ok(())
    }
}
pub fn power(action: PowerAction) -> Result<(), String> {
    match action {
        PowerAction::Lock => {
            unsafe { LockWorkStation() }.map_err(|_| "Windows rejected the lock request.".into())
        }
        PowerAction::Shutdown | PowerAction::Restart => {
            use std::os::windows::process::CommandExt;
            let executable = std::path::Path::new(
                &std::env::var_os("SystemRoot").ok_or("Windows system path unavailable")?,
            )
            .join("System32/shutdown.exe");
            let mut child = std::process::Command::new(executable)
                .args([
                    if action == PowerAction::Shutdown {
                        "/s"
                    } else {
                        "/r"
                    },
                    "/t",
                    "0",
                ])
                .creation_flags(0x08000000)
                .spawn()
                .map_err(|_| "Windows power request could not start")?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                match child
                    .try_wait()
                    .map_err(|_| "Windows power request failed")?
                {
                    Some(status) => {
                        return if status.success() {
                            Ok(())
                        } else {
                            Err("Windows rejected the power request.".into())
                        };
                    }
                    None if std::time::Instant::now() >= deadline => {
                        return Err("Windows power request timed out; outcome unknown.".into());
                    }
                    None => std::thread::sleep(std::time::Duration::from_millis(20)),
                }
            }
        }
        PowerAction::Sleep | PowerAction::Hibernate => {
            let allowed = capabilities();
            if if action == PowerAction::Sleep {
                !allowed.0
            } else {
                !allowed.1
            } {
                return Err("This power state is unavailable.".into());
            }
            let _privilege = ShutdownPrivilege::enable()?;
            if unsafe { SetSuspendState(action == PowerAction::Hibernate, false, false) }.as_bool()
            {
                Ok(())
            } else {
                Err(format!(
                    "Windows rejected suspend (Win32 error {}).",
                    unsafe { windows::Win32::Foundation::GetLastError() }.0
                ))
            }
        }
    }
}

struct ShutdownPrivilege {
    token: windows::Win32::Foundation::HANDLE,
    previous: windows::Win32::Security::TOKEN_PRIVILEGES,
}
impl ShutdownPrivilege {
    fn enable() -> Result<Self, String> {
        use windows::{
            Win32::{
                Foundation::{ERROR_SUCCESS, GetLastError},
                Security::{
                    AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
                    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
                },
                System::Threading::{GetCurrentProcess, OpenProcessToken},
            },
            core::w,
        };
        let mut token = Default::default();
        unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
        }
        .map_err(|e| format!("Cannot open process token: {e}"))?;
        let mut guard = Self {
            token,
            previous: TOKEN_PRIVILEGES::default(),
        };
        let mut desired = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            ..Default::default()
        };
        unsafe {
            LookupPrivilegeValueW(
                None,
                w!("SeShutdownPrivilege"),
                &mut desired.Privileges[0].Luid,
            )
        }
        .map_err(|e| format!("Shutdown privilege unavailable: {e}"))?;
        desired.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let mut required = 0;
        unsafe {
            AdjustTokenPrivileges(
                token,
                false,
                Some(&desired),
                std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
                Some(&mut guard.previous),
                Some(&mut required),
            )
        }
        .map_err(|e| format!("Cannot enable shutdown privilege: {e}"))?;
        let error = unsafe { GetLastError() };
        if error != ERROR_SUCCESS {
            return Err(format!(
                "Shutdown privilege was not granted (Win32 error {}).",
                error.0
            ));
        }
        Ok(guard)
    }
}
impl Drop for ShutdownPrivilege {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Security::AdjustTokenPrivileges(
                self.token,
                false,
                Some(&self.previous),
                0,
                None,
                None,
            );
            let _ = windows::Win32::Foundation::CloseHandle(self.token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suspend_privilege_can_be_enabled_and_restored_without_suspending() {
        // Only this test process token changes; no power operation is invoked.
        let outer = ShutdownPrivilege::enable().expect("enable shutdown privilege");
        let inner = ShutdownPrivilege::enable().expect("enable already enabled privilege");
        drop(inner);
        drop(outer);
        drop(ShutdownPrivilege::enable().expect("enable after restoration"));
    }
}
