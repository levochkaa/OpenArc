//! Windows: the generic credentials the shell keeps sign-ins in (Credential Manager), listed by their names' prefix,
//! and the check before a saved password shows or changes: Windows Hello over the window (`UserConsentVerifier`), or,
//! where Hello is not set up, the account's own password in the system's credential dialog, as Chrome asks.

use std::ffi::c_void;

use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_LOGON_FAILURE, HANDLE},
    Security::{
        Credentials::{
            CRED_PACK_PROTECTED_CREDENTIALS, CRED_TYPE_GENERIC, CREDENTIALW, CREDUI_INFOW,
            CREDUI_MAX_DOMAIN_TARGET_LENGTH, CREDUI_MAX_USERNAME_LENGTH, CREDUIWIN_ENUMERATE_CURRENT_USER,
            CredEnumerateW, CredFree, CredUIParseUserNameW, CredUIPromptForWindowsCredentialsW,
            CredUnPackAuthenticationBufferW,
        },
        LOGON32_LOGON_NETWORK, LOGON32_PROVIDER_DEFAULT, LogonUserW,
    },
    System::Com::CoTaskMemFree,
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A NUL-terminated UTF-16 string the system handed over.
fn from_wide(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: the system's strings end with a NUL, which bounds the read.
    unsafe {
        let length = (0..).take_while(|&index| *text.add(index) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    }
}

/// DPAPI for the signed-in user: `protect` seals bytes as `CryptProtectData` does without extra entropy, as Chromium
/// seals its key in `Local State`, and `unprotect` opens such a blob. Neither shows any interface.
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let empty = wide("");
    // SAFETY: an input blob over `data`, which outlives the call, and an output blob the system allocates.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                empty.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 || output.pbData.is_null() {
        return None;
    }
    // SAFETY: `cbData` bytes the system allocated, freed with LocalFree once copied.
    let bytes = unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        bytes
    };
    Some(bytes)
}

/// Seals `data` for the signed-in user.
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, true)
}

/// Opens a blob sealed for the signed-in user.
pub fn unprotect(blob: &[u8]) -> Option<Vec<u8>> {
    dpapi(blob, false)
}

/// The generic credentials whose name starts with `prefix`: their name and username. Their secrets are not read.
pub fn accounts(prefix: &str) -> Vec<(String, String)> {
    let filter = wide(&format!("{prefix}*"));
    let mut count = 0u32;
    let mut list: *mut *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: a NUL-terminated filter and out-parameters; the list is freed below.
    if unsafe { CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut list) } == 0 || list.is_null() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for index in 0..count as usize {
        // SAFETY: `count` valid entries until CredFree.
        let credential = unsafe { &**list.add(index) };
        if credential.Type == CRED_TYPE_GENERIC {
            found.push((from_wide(credential.TargetName), from_wide(credential.UserName)));
        }
    }
    // SAFETY: the list CredEnumerateW allocated.
    unsafe { CredFree(list.cast()) };
    found
}

/// Whether the person proved it is them, asked over `window` (an HWND) with `reason` under the dialog's title. Waits
/// for the answer: call it off the window's thread.
pub fn verify(window: *mut c_void, reason: &str) -> bool {
    // WinRT on this thread.
    // SAFETY: no pointers; a thread may initialize COM more than once.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    match hello(window, reason) {
        Some(verified) => verified,
        None => account_password(window, reason),
    }
}

/// Windows Hello (face, fingerprint or the PIN): `None` where it is not set up.
fn hello(window: *mut c_void, reason: &str) -> Option<bool> {
    use windows::{
        Security::Credentials::UI::{
            UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
        },
        Win32::{Foundation::HWND, System::WinRT::IUserConsentVerifierInterop},
        core::{HSTRING, factory},
    };
    let availability = UserConsentVerifier::CheckAvailabilityAsync().ok()?.join().ok()?;
    if availability != UserConsentVerifierAvailability::Available {
        return None;
    }
    let verified = (|| {
        let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        // SAFETY: the shell's own top-level window.
        let asked: windows_future::IAsyncOperation<UserConsentVerificationResult> =
            unsafe { interop.RequestVerificationForWindowAsync(HWND(window), &HSTRING::from(reason)) }?;
        asked.join()
    })();
    Some(verified.is_ok_and(|result| result == UserConsentVerificationResult::Verified))
}

/// The signed-in account's password in the system's credential dialog, checked with a network sign-in; three tries.
fn account_password(window: *mut c_void, reason: &str) -> bool {
    let (caption, message) = (wide("OpenArc"), wide(reason));
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: window,
        pszMessageText: message.as_ptr(),
        pszCaptionText: caption.as_ptr(),
        hbmBanner: std::ptr::null_mut(),
    };
    let mut error = 0;
    for _ in 0..3 {
        let (mut package, mut buffer, mut size) = (0u32, std::ptr::null_mut::<c_void>(), 0u32);
        // SAFETY: the info's strings outlive the call; the answer's buffer is freed below.
        let answer = unsafe {
            CredUIPromptForWindowsCredentialsW(
                &info,
                error,
                &mut package,
                std::ptr::null(),
                0,
                &mut buffer,
                &mut size,
                std::ptr::null_mut(),
                CREDUIWIN_ENUMERATE_CURRENT_USER,
            )
        };
        if answer != 0 {
            // Cancelled, or the dialog could not show.
            return false;
        }
        let signed_in = sign_in(buffer, size);
        // SAFETY: the buffer the dialog allocated, `size` bytes; its secret is wiped before it goes back.
        unsafe {
            for offset in 0..size as usize {
                std::ptr::write_volatile(buffer.cast::<u8>().add(offset), 0);
            }
            CoTaskMemFree(buffer);
        }
        if signed_in {
            return true;
        }
        error = ERROR_LOGON_FAILURE;
    }
    false
}

/// Whether the dialog's answer signs in to this machine.
fn sign_in(buffer: *const c_void, size: u32) -> bool {
    let mut name = vec![0u16; CREDUI_MAX_USERNAME_LENGTH as usize + CREDUI_MAX_DOMAIN_TARGET_LENGTH as usize + 2];
    let mut password = vec![0u16; 1024];
    let (mut name_length, mut domain_length, mut password_length) = (name.len() as u32, 0u32, password.len() as u32);
    // SAFETY: the dialog's buffer and buffers of the lengths given.
    let unpacked = unsafe {
        CredUnPackAuthenticationBufferW(
            CRED_PACK_PROTECTED_CREDENTIALS,
            buffer,
            size,
            name.as_mut_ptr(),
            &mut name_length,
            std::ptr::null_mut(),
            &mut domain_length,
            password.as_mut_ptr(),
            &mut password_length,
        )
    } != 0;
    let mut signed_in = false;
    if unpacked {
        let mut user = vec![0u16; CREDUI_MAX_USERNAME_LENGTH as usize + 1];
        let mut domain = vec![0u16; CREDUI_MAX_DOMAIN_TARGET_LENGTH as usize + 1];
        // "DOMAIN\user" (or "MicrosoftAccount\…") apart; a name it cannot part goes whole.
        // SAFETY: NUL-terminated input and buffers of the lengths given.
        let parted = unsafe {
            CredUIParseUserNameW(
                name.as_ptr(),
                user.as_mut_ptr(),
                user.len() as u32,
                domain.as_mut_ptr(),
                domain.len() as u32,
            )
        } == 0;
        let (user, domain) = if parted { (user.as_ptr(), domain.as_ptr()) } else { (name.as_ptr(), std::ptr::null()) };
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: NUL-terminated strings and an out-parameter, closed below.
        signed_in = unsafe {
            LogonUserW(user, domain, password.as_ptr(), LOGON32_LOGON_NETWORK, LOGON32_PROVIDER_DEFAULT, &mut token)
        } != 0;
        if signed_in {
            // SAFETY: the token LogonUserW opened.
            unsafe { CloseHandle(token) };
        }
    }
    for unit in password.iter_mut() {
        // SAFETY: a valid element of the buffer.
        unsafe { std::ptr::write_volatile(unit, 0) };
    }
    signed_in
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_opens_what_it_sealed_for_this_user() {
        // A made-up key, as a Chromium browser's in `Local State`; DPAPI keeps no state of its own for it.
        let key = [0x5Au8; 32];
        let blob = protect(&key).expect("DPAPI seals");
        assert_ne!(blob.as_slice(), key.as_slice());
        assert_eq!(unprotect(&blob).as_deref(), Some(key.as_slice()));
        assert_eq!(unprotect(b"not a blob"), None);
    }
}
