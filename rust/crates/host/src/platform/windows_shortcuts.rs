use tapmypc_core::preferences::{Shortcut, ShortcutKind};
pub fn validate_app(target: &str) -> Result<(), String> {
    let path = std::path::Path::new(target);
    if !path.is_absolute()
        || !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("exe") || s.eq_ignore_ascii_case("lnk"))
    {
        return Err("Choose a full application (.exe) or Windows shortcut (.lnk) path.".into());
    }
    Ok(())
}
pub fn launch(shortcut: &Shortcut) -> Result<(), String> {
    if !shortcut.valid() {
        return Err("Invalid approved shortcut".into());
    }
    if shortcut.kind == ShortcutKind::App {
        validate_app(&shortcut.target)?;
        if !std::path::Path::new(&shortcut.target).is_file() {
            return Err("Approved application is no longer available.".into());
        }
    }
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            UI::{
                Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
                WindowsAndMessaging::SW_SHOWNORMAL,
            },
        },
        core::{PCWSTR, w},
    };
    let target: Vec<u16> = shortcut.target.encode_utf16().chain(Some(0)).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("open"),
        lpFile: PCWSTR(target.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "Windows could not open the approved shortcut")?;
        if !info.hProcess.is_invalid() {
            let _ = CloseHandle(info.hProcess);
        }
    }
    Ok(())
}
