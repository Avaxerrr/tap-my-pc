//! Current-user startup registration. Never alter unrecognized reserved entries.
use std::path::Path;
use windows::{
    Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*},
    core::{PCWSTR, w},
};
const KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub available: bool,
    pub enabled: bool,
    pub conflict: bool,
}
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}
enum Value {
    Missing,
    Text(String),
    Other,
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
fn open(path: PCWSTR, create: bool) -> Result<Option<Key>, String> {
    let mut key = HKEY::default();
    let result = unsafe {
        if create {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path,
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                None,
                &mut key,
                None,
            )
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &mut key)
        }
    };
    if result == ERROR_FILE_NOT_FOUND && !create {
        return Ok(None);
    }
    result
        .ok()
        .map_err(|_| "Current-user startup registration unavailable")?;
    Ok(Some(Key(key)))
}
fn read(key: HKEY, name: &str) -> Result<Value, String> {
    let name = wide(name);
    let mut kind = REG_NONE;
    let mut size = 0;
    let result = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(Value::Missing);
    }
    result.ok().map_err(|_| "Cannot read startup value")?;
    if kind != REG_SZ || !(2..=65536).contains(&size) || size % 2 != 0 {
        return Ok(Value::Other);
    }
    let mut buffer = vec![0u16; size as usize / 2];
    unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .map_err(|_| "Cannot read startup command")?;
    if kind != REG_SZ || size < 2 || size as usize > buffer.len() * 2 || size % 2 != 0 {
        return Ok(Value::Other);
    }
    buffer.truncate(size as usize / 2);
    if buffer.pop() != Some(0) || buffer.contains(&0) {
        return Ok(Value::Other);
    }
    Ok(String::from_utf16(&buffer)
        .map(Value::Text)
        .unwrap_or(Value::Other))
}
fn owned(value: &str) -> bool {
    let Some((path, arguments)) = value.strip_prefix('"').and_then(|s| s.rsplit_once('"')) else {
        return false;
    };
    Path::new(path).is_absolute()
        && arguments.trim() == "--tray"
        && Path::new(path)
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| {
                s.eq_ignore_ascii_case("TapMyPC.exe") || s.eq_ignore_ascii_case("PCRemote.exe")
            })
}
fn inspect(key: HKEY) -> Result<Status, String> {
    let values = [read(key, "TapMyPC")?, read(key, "PCRemote")?];
    Ok(Status {
        available: true,
        enabled: values
            .iter()
            .any(|v| matches!(v, Value::Text(s) if owned(s))),
        conflict: values.iter().any(|v| match v {
            Value::Missing => false,
            Value::Text(s) => !owned(s),
            Value::Other => true,
        }),
    })
}
fn write(key: HKEY, name: &str, value: &str) -> Result<(), String> {
    let name = wide(name);
    let value = wide(value);
    let bytes = unsafe { std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), value.len() * 2) };
    unsafe { RegSetValueExW(key, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes)) }
        .ok()
        .map_err(|_| "Cannot save startup preference".into())
}
fn delete(key: HKEY, name: PCWSTR) -> Result<(), String> {
    let result = unsafe { RegDeleteValueW(key, name) };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    result
        .ok()
        .map_err(|_| "Cannot remove old startup entry".into())
}
fn set(key: HKEY, enabled: bool, executable: &Path) -> Result<Status, String> {
    if inspect(key)?.conflict {
        return Err(
            "An unrecognized startup entry was preserved. Manage it in Windows Startup settings."
                .into(),
        );
    }
    if enabled {
        let executable = executable
            .to_str()
            .filter(|_| executable.is_absolute())
            .ok_or("Invalid executable path")?;
        write(key, "TapMyPC", &format!("\"{executable}\" --tray"))?;
    } else {
        delete(key, w!("TapMyPC"))?;
    }
    // Only remove the legacy value after the requested new preference was saved.
    delete(key, w!("PCRemote"))?;
    inspect(key)
}
fn installed(executable: &Path) -> bool {
    executable
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("TapMyPC.exe"))
}
pub fn status() -> Result<Status, String> {
    let executable = std::env::current_exe().map_err(|_| "Executable path unavailable")?;
    if !installed(&executable) {
        return Ok(Status {
            available: false,
            enabled: false,
            conflict: false,
        });
    }
    match open(KEY_PATH, false)? {
        Some(key) => inspect(key.0),
        None => Ok(Status {
            available: true,
            enabled: false,
            conflict: false,
        }),
    }
}
pub fn set_enabled(enabled: bool) -> Result<Status, String> {
    let executable = std::env::current_exe().map_err(|_| "Executable path unavailable")?;
    if !installed(&executable) {
        return Err("Manage startup from the installed TapMyPC app".into());
    }
    let key = open(KEY_PATH, true)?.ok_or("Startup key unavailable")?;
    set(key.0, enabled, &executable)
}
pub fn reconcile_enabled() -> Result<Status, String> {
    let current = status()?;
    if !current.available || !current.enabled || current.conflict {
        return Ok(current);
    }
    let executable = std::env::current_exe().map_err(|_| "Executable path unavailable")?;
    let expected = format!(
        "\"{}\" --tray",
        executable.to_str().ok_or("Invalid executable path")?
    );
    if let Some(key) = open(KEY_PATH, false)?
        && matches!(read(key.0, "TapMyPC")?, Value::Text(s) if s.eq_ignore_ascii_case(&expected))
        && matches!(read(key.0, "PCRemote")?, Value::Missing)
    {
        return Ok(current);
    }
    set_enabled(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        key: Option<Key>,
        path: Vec<u16>,
    }
    impl Fixture {
        fn new() -> Self {
            let path = wide(&format!(
                "Software\\TapMyPC-RustStartupFixture-{}",
                uuid::Uuid::new_v4()
            ));
            let key = open(PCWSTR(path.as_ptr()), true).unwrap();
            Self { key, path }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            self.key.take();
            unsafe {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(self.path.as_ptr()));
            }
        }
    }
    #[test]
    fn startup_migrates_legacy_after_save_preserves_other_values_and_refuses_unknown_commands() {
        let fixture = Fixture::new();
        let key = fixture.key.as_ref().unwrap().0;
        write(key, "OtherTool", "preserve").unwrap();
        write(key, "PCRemote", r#""C:\Old App\PCRemote.exe" --tray"#).unwrap();
        let path = Path::new(r"C:\Example App\TapMyPC.exe");
        assert!(inspect(key).unwrap().enabled);
        assert!(set(key, true, path).unwrap().enabled);
        assert!(matches!(read(key, "PCRemote").unwrap(), Value::Missing));
        assert!(
            matches!(read(key, "TapMyPC").unwrap(), Value::Text(s) if s == r#""C:\Example App\TapMyPC.exe" --tray"#)
        );
        assert!(!set(key, false, path).unwrap().enabled);
        assert!(matches!(read(key, "OtherTool").unwrap(), Value::Text(s) if s == "preserve"));
        write(key, "TapMyPC", "unrecognized command").unwrap();
        assert!(set(key, true, path).is_err());
        assert!(set(key, false, path).is_err());
        assert!(
            matches!(read(key, "TapMyPC").unwrap(), Value::Text(s) if s == "unrecognized command")
        );
    }
}
