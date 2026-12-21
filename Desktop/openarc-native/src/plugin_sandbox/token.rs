//! Shared by the browser and its Windows QuickJS helper. No token or ACL is modified here.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, HANDLE, LocalFree},
    Networking::WinSock::{WSACleanup, WSADATA, WSASYSCALLFAILURE, WSAStartup},
    Security::{
        AccessCheck,
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        DuplicateToken, GetTokenInformation, SecurityIdentification, TOKEN_APPCONTAINER_INFORMATION, TOKEN_DUPLICATE,
        TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenAppContainerSid, TokenCapabilities, TokenIsAppContainer,
        TokenIsLessPrivilegedAppContainer,
    },
    System::{
        Registry::{HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW},
        Threading::{GetCurrentProcess, GetProcessMitigationPolicy, OpenProcessToken, ProcessChildProcessPolicy},
    },
};

pub(super) fn check(status: i32) -> io::Result<()> {
    if status == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

pub(super) fn require(condition: bool, reason: &'static str) -> io::Result<()> {
    if condition { Ok(()) } else { Err(io::Error::new(io::ErrorKind::PermissionDenied, reason)) }
}

pub(super) fn query_token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: a live process and out pointer. OpenProcessToken transfers ownership on success.
    unsafe {
        check(OpenProcessToken(process, TOKEN_QUERY | TOKEN_DUPLICATE, &mut token))?;
        Ok(OwnedHandle::from_raw_handle(token))
    }
}

pub(super) fn information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> io::Result<Box<[usize; 64]>> {
    // TokenAppContainerSid contains a pointer into this allocation. Keep its address stable.
    let mut buffer = Box::new([0usize; 64]);
    let mut bytes = 0;
    // SAFETY: aligned output. An oversized response (e.g. unexpected capabilities) must fail closed.
    check(unsafe {
        GetTokenInformation(token, class, buffer.as_mut_ptr().cast(), size_of_val(&*buffer) as u32, &mut bytes)
    })?;
    require(
        bytes >= if class == TokenAppContainerSid { size_of::<TOKEN_APPCONTAINER_INFORMATION>() as u32 } else { 4 },
        "short token information",
    )?;
    Ok(buffer)
}

/// On Windows 11 GetTokenInformation(TokenIsLessPrivilegedAppContainer) can return
/// ERROR_INVALID_PARAMETER. Require the two effective permissions as well. Only a
/// restricted package should get bit 2 and fail to get bit 1. Everyone grants both
/// for the ordinary side of the token. Missing grants or API failures fail closed.
pub(super) fn lpac(token: HANDLE) -> io::Result<u32> {
    let mut flag = 0u32;
    let mut size = 0;
    // SAFETY: DWORD storage with a live size out-parameter. Honor an explicit negative
    // answer on systems that expose this query, even when the access checks succeed.
    let supported = unsafe {
        GetTokenInformation(
            token,
            TokenIsLessPrivilegedAppContainer,
            (&raw mut flag).cast(),
            size_of_val(&flag) as u32,
            &mut size,
        )
    };
    if supported == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_INVALID_PARAMETER as i32) {
            return Err(error);
        }
    } else if flag != 1 || size as usize != size_of_val(&flag) {
        return Ok(0);
    }
    let mut descriptor = null_mut();
    let mut identification = null_mut();
    // SAFETY: AccessCheck needs an impersonation token. Identification is sufficient.
    // The synthetic descriptor names no real object and grants no access outside this check.
    unsafe {
        check(DuplicateToken(token, SecurityIdentification, &mut identification))?;
        let identification = OwnedHandle::from_raw_handle(identification);
        let acl = windows_sys::w!("O:SYG:SYD:P(A;;0x3;;;WD)(A;;0x1;;;AC)(A;;0x2;;;S-1-15-2-2)");
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(acl, SDDL_REVISION_1, &mut descriptor, null_mut()))?;
        let mut granted = 0;
        let mut status = 0;
        let mut privileges = [0usize; 64];
        let mut bytes = size_of_val(&privileges) as u32;
        const MAXIMUM_ALLOWED: u32 = 0x02000000;
        let result = check(AccessCheck(
            descriptor,
            identification.as_raw_handle(),
            MAXIMUM_ALLOWED,
            &Default::default(),
            privileges.as_mut_ptr().cast(),
            &mut bytes,
            &mut granted,
            &mut status,
        ));
        LocalFree(descriptor.cast());
        result?;
        Ok(u32::from(status != 0 && granted == 2))
    }
}

pub(super) fn child_policy(process: HANDLE) -> io::Result<u32> {
    let mut policy = 0u32;
    // SAFETY: DWORD-sized PROCESS_MITIGATION_CHILD_PROCESS_POLICY and a live process handle.
    check(unsafe {
        GetProcessMitigationPolicy(process, ProcessChildProcessPolicy, (&raw mut policy).cast(), size_of::<u32>())
    })?;
    Ok(policy)
}

/// Verify *both* sides against the same machine's real catalog keys. Neither a
/// missing catalog nor a failed API call establishes the expected denial.
pub(super) fn catalogs(restricted: bool) -> io::Result<()> {
    for key in [
        r"SYSTEM\CurrentControlSet\Services\WinSock2\Parameters",
        r"SYSTEM\CurrentControlSet\Services\WinSock2\Parameters\Protocol_Catalog9",
        r"SYSTEM\CurrentControlSet\Services\WinSock2\Parameters\NameSpace_Catalog5",
    ] {
        let name: Vec<_> = key.encode_utf16().chain([0]).collect();
        for access in [KEY_QUERY_VALUE, KEY_ENUMERATE_SUB_KEYS] {
            let mut handle = null_mut();
            // SAFETY: HKLM is predefined. Only a successful call transfers an open key.
            let status = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, name.as_ptr(), 0, access, &mut handle) };
            if status == 0 {
                unsafe { RegCloseKey(handle) };
                require(!restricted, "LPAC can read Winsock catalogs")?;
            } else if !restricted || status != ERROR_ACCESS_DENIED {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
        }
    }
    Ok(())
}

/// A generic WSASYSCALLFAILURE alone cannot attest a network boundary.
/// This host requires the catalogs to be inaccessible before Winsock can start.
pub(super) fn verify_network_denied() -> io::Result<()> {
    catalogs(true)?;
    let mut data = WSADATA::default();
    // SAFETY: data is writable. Balance unexpected successful startup.
    let status = unsafe { WSAStartup(0x0202, &mut data) };
    if status == 0 {
        unsafe { WSACleanup() };
    }
    require(status == WSASYSCALLFAILURE, "expected Winsock denial before provider initialization")?;
    use windows_sys::Win32::Networking::WinSock::{
        AF_INET, AF_INET6, INVALID_SOCKET, SOCK_DGRAM, SOCK_STREAM, WSAGetLastError, WSANOTINITIALISED, closesocket,
        socket,
    };
    for family in [AF_INET, AF_INET6] {
        for protocol in [SOCK_STREAM, SOCK_DGRAM] {
            // SAFETY: no pointers. Balance any unexpected successful socket call.
            unsafe {
                let handle = socket(family as i32, protocol, 0);
                if handle != INVALID_SOCKET {
                    closesocket(handle);
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "LPAC opened a socket"));
                }
                require(WSAGetLastError() == WSANOTINITIALISED, "unexpected Winsock provider state")?;
            }
        }
    }
    Ok(())
}

/// Fail before reading any messages. The browser also verifies the exact package and private job.
pub fn verify_current_process() -> io::Result<()> {
    // SAFETY: this process's pseudo-handle is live throughout the calls.
    let process = unsafe { GetCurrentProcess() };
    let token = query_token(process)?;
    let raw = token.as_raw_handle();
    require(
        information(raw, TokenIsAppContainer)?[0] as u32 == 1
            && lpac(raw)? == 1
            && information(raw, TokenCapabilities)?[0] as u32 == 0
            && child_policy(process)? == 1,
        "unverified Windows host token",
    )?;
    verify_network_denied()
}
