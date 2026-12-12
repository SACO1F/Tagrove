//! Private Win32 security descriptor for the pipe. No handle is inheritable.
use std::{ffi::c_void, io, mem, ptr, slice};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

struct Token(HANDLE);
impl Drop for Token {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct LocalAllocation(*mut c_void);
impl Drop for LocalAllocation {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

pub(super) fn current_user_sid() -> io::Result<String> {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = Token(token);
    let mut size = 0;
    unsafe {
        GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut size);
    }
    if (size as usize) < mem::size_of::<TOKEN_USER>() {
        return Err(io::Error::last_os_error());
    }
    // TOKEN_USER contains a pointer and must be read from aligned storage.
    let mut data = vec![0usize; (size as usize).div_ceil(mem::size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            data.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let user = unsafe { &*data.as_ptr().cast::<TOKEN_USER>() };
    let mut sid_wide = ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid_wide) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _sid = LocalAllocation(sid_wide.cast());
    // SAFETY: Win32 supplied a null-terminated, non-null LocalAlloc string.
    unsafe { read_wide(sid_wide, 184) }
}

unsafe fn read_wide(wide: *const u16, max_len: usize) -> io::Result<String> {
    let length = (0..max_len)
        .find(|&i| unsafe { *wide.add(i) == 0 })
        .ok_or_else(|| io::Error::other("Invalid Windows security string"))?;
    String::from_utf16(unsafe { slice::from_raw_parts(wide, length) }).map_err(io::Error::other)
}

pub(super) fn listen(path: &str, sid: &str, first: bool) -> io::Result<NamedPipeServer> {
    let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut descriptor = ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let descriptor = LocalAllocation(descriptor);
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // The descriptor and attributes live through CreateNamedPipe on this thread.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                path,
                (&mut attributes as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::{
        Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
        },
        DACL_SECURITY_INFORMATION,
    };

    #[test]
    fn kernel_pipe_dacl_contains_only_the_current_user() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let sid = current_user_sid().unwrap();
                let name = format!(
                    r"\\.\pipe\Shiqian.AclTest.{}",
                    uuid::Uuid::new_v4().simple()
                );
                let pipe = listen(&name, &sid, true).unwrap();
                let mut descriptor = ptr::null_mut();
                let status = unsafe {
                    GetSecurityInfo(
                        pipe.as_raw_handle(),
                        SE_KERNEL_OBJECT,
                        DACL_SECURITY_INFORMATION,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        &mut descriptor,
                    )
                };
                assert_eq!(status, 0);
                let descriptor = LocalAllocation(descriptor);
                let mut serialized = ptr::null_mut();
                let mut len = 0;
                assert_ne!(
                    unsafe {
                        ConvertSecurityDescriptorToStringSecurityDescriptorW(
                            descriptor.0,
                            SDDL_REVISION_1,
                            DACL_SECURITY_INFORMATION,
                            &mut serialized,
                            &mut len,
                        )
                    },
                    0
                );
                let _serialized = LocalAllocation(serialized.cast());
                let text = unsafe { read_wide(serialized, len as usize) }.unwrap();
                // The kernel maps generic all to the file object access mask.
                assert_eq!(text, format!("D:P(A;;FA;;;{sid})"));
            });
    }
}
