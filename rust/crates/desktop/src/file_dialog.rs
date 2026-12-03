//! Native presentation-only file selection. Approval and execution stay in the host.
#[cfg(windows)]
pub fn open(label: &str, patterns: &[&str]) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = format!("{label}\0{}\0\0", patterns.join(";"))
        .encode_utf16()
        .collect();
    let mut buffer = vec![0u16; 32768];
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = buffer.as_mut_ptr();
    dialog.nMaxFile = buffer.len() as u32;
    dialog.Flags = OFN_NODEREFERENCELINKS
        | OFN_EXPLORER
        | OFN_FILEMUSTEXIST
        | OFN_PATHMUSTEXIST
        | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let length = buffer.iter().position(|c| *c == 0)?;
    String::from_utf16(&buffer[..length]).ok()
}
#[cfg(not(windows))]
pub fn open(_: &str, _: &[&str]) -> Option<String> {
    None
}

#[cfg(windows)]
pub fn save_certificate() -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = "Public certificate (*.cer)\0*.cer\0\0"
        .encode_utf16()
        .collect();
    let extension: Vec<u16> = "cer\0".encode_utf16().collect();
    let mut buffer = vec![0u16; 32768];
    for (target, c) in buffer.iter_mut().zip("TapMyPC-public.cer".encode_utf16()) {
        *target = c;
    }
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrDefExt = extension.as_ptr();
    dialog.lpstrFile = buffer.as_mut_ptr();
    dialog.nMaxFile = buffer.len() as u32;
    dialog.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let length = buffer.iter().position(|c| *c == 0)?;
    String::from_utf16(&buffer[..length]).ok()
}
#[cfg(not(windows))]
pub fn save_certificate() -> Option<String> {
    None
}
