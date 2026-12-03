use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            },
            DACL_SECURITY_INFORMATION, GetTokenInformation, PSECURITY_DESCRIPTOR,
            SECURITY_ATTRIBUTES, SetFileSecurityW, TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    },
    core::{PCWSTR, PWSTR},
};

struct Allocation(HLOCAL);
impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(self.0);
        }
    }
}
struct Token(HANDLE);
impl Drop for Token {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(crate) fn current_user() -> windows::core::Result<String> {
    // SAFETY: token remains owned; aligned allocation retains TOKEN_USER and SID
    // while converting. Windows-allocated SID string is freed after conversion.
    unsafe {
        let mut handle = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle)?;
        let token = Token(handle);
        let mut needed = 0;
        let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut needed);
        let mut buffer = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let _allocation = Allocation(HLOCAL(text.0.cast()));
        Ok(text.to_string()?)
    }
}
fn descriptor(inherit: bool) -> windows::core::Result<Allocation> {
    let sid = current_user()?;
    let flags = if inherit { "OICI" } else { "" };
    from_sddl(&format!("D:P(A;{flags};GA;;;{sid})(A;{flags};GA;;;SY)"))
}
fn from_sddl(value: &str) -> windows::core::Result<Allocation> {
    let sddl: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            1,
            &mut sd,
            None,
        )?;
    }
    Ok(Allocation(HLOCAL(sd.0)))
}
pub fn pipe(name: &str, first: bool) -> std::io::Result<NamedPipeServer> {
    let descriptor = descriptor(false).map_err(std::io::Error::other)?;
    create_pipe(name, first, descriptor)
}
/// Only for the one-shot elevated helper. Ordinary owner IPC never grants administrators access.
pub fn setup_pipe(name: &str) -> std::io::Result<NamedPipeServer> {
    let sid = current_user().map_err(std::io::Error::other)?;
    // PipeAccessRights.ReadWrite | Synchronize; exclude CreateNewInstance.
    let descriptor = from_sddl(&format!("D:P(D;;GA;;;NU)(A;;GA;;;{sid})(A;;0x12019B;;;BA)"))
        .map_err(std::io::Error::other)?;
    create_pipe(name, true, descriptor)
}
fn create_pipe(
    name: &str,
    first: bool,
    descriptor: Allocation,
) -> std::io::Result<NamedPipeServer> {
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: attributes/descriptor remain valid for the synchronous create call.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                name,
                (&mut attributes as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
}
pub fn restrict_directory(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let descriptor = descriptor(true).map_err(std::io::Error::other)?;
    unsafe {
        SetFileSecurityW(
            PCWSTR(name.as_ptr()),
            DACL_SECURITY_INFORMATION
                | windows::Win32::Security::PROTECTED_DACL_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR(descriptor.0.0),
        )
        .ok()
        .map_err(std::io::Error::other)
    }
}
