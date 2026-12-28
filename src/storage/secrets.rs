//! Passwords in the system's secret store, addressed by service and user.
//! Items keep the names the earlier keyring crates used, so saved passwords
//! stay readable:
//! - macOS: a generic password in the default keychain search list. Snack
//!   only reads and deletes these; new passwords are sealed with Touch ID.
//! - Linux and other Unix systems: the Secret Service through libsecret's
//!   `secret-tool`, attributes `service` and `username`.
//! - Windows: a generic Credential Manager entry named `{user}.{service}`,
//!   holding the password as UTF-16.
//! - Phone apps: whatever the app uses (see `mobile::host`), e.g. Keychain.
//!
//! Tests use an in-memory store per thread.

use std::fmt;

#[derive(Debug)]
pub enum Error {
    NoEntry,
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoEntry => f.write_str("No matching entry found in secure storage"),
            Error::Failed(reason) => write!(f, "Couldn't access platform secure storage: {reason}"),
        }
    }
}

pub use backend::*;

#[cfg(all(not(test), feature = "mobile"))]
use crate::mobile::host::secrets as backend;

#[cfg(test)]
mod backend {
    use super::Error;
    use std::cell::RefCell;
    use std::collections::HashMap;

    std::thread_local! {
        static PASSWORDS: RefCell<HashMap<(String, String), String>> = Default::default();
        static FAIL_NEXT: RefCell<HashMap<(String, String), String>> = Default::default();
    }

    /// The next operation on this item fails with `reason`.
    pub fn fail_next(service: &str, user: &str, reason: &str) {
        FAIL_NEXT.with(|fail| fail.borrow_mut().insert((service.into(), user.into()), reason.into()));
    }

    fn check(service: &str, user: &str) -> Result<(), Error> {
        match FAIL_NEXT.with(|fail| fail.borrow_mut().remove(&(service.into(), user.into()))) {
            Some(reason) => Err(Error::Failed(reason)),
            None => Ok(()),
        }
    }

    pub fn get(service: &str, user: &str) -> Result<String, Error> {
        check(service, user)?;
        PASSWORDS.with(|map| map.borrow().get(&(service.into(), user.into())).cloned()).ok_or(Error::NoEntry)
    }

    pub fn set(service: &str, user: &str, password: &str) -> Result<(), Error> {
        check(service, user)?;
        PASSWORDS.with(|map| map.borrow_mut().insert((service.into(), user.into()), password.into()));
        Ok(())
    }

    pub fn delete(service: &str, user: &str) -> Result<(), Error> {
        check(service, user)?;
        PASSWORDS.with(|map| map.borrow_mut().remove(&(service.into(), user.into()))).map(|_| ()).ok_or(Error::NoEntry)
    }
}

#[cfg(all(not(test), feature = "desktop", target_os = "macos"))]
mod backend {
    use super::Error;
    use std::ffi::c_void;

    const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecKeychainFindGenericPassword(keychains: *const c_void, service_length: u32, service: *const u8,
            account_length: u32, account: *const u8, password_length: *mut u32, password: *mut *mut c_void,
            item: *mut *mut c_void) -> i32;
        fn SecKeychainItemFreeContent(attributes: *mut c_void, data: *mut c_void) -> i32;
        fn SecKeychainItemDelete(item: *mut c_void) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }

    fn status(code: i32) -> Error {
        if code == ERR_SEC_ITEM_NOT_FOUND { Error::NoEntry } else { Error::Failed(format!("keychain error {code}")) }
    }

    fn length(text: &str) -> Result<u32, Error> {
        u32::try_from(text.len()).map_err(|_| Error::Failed("name too long".into()))
    }

    pub fn get(service: &str, user: &str) -> Result<String, Error> {
        let (mut size, mut data) = (0u32, std::ptr::null_mut());
        let code = unsafe { SecKeychainFindGenericPassword(std::ptr::null(), length(service)?, service.as_ptr(),
            length(user)?, user.as_ptr(), &mut size, &mut data, std::ptr::null_mut()) };
        if code != 0 { return Err(status(code)); }
        let bytes = unsafe { std::slice::from_raw_parts(data as *const u8, size as usize) }.to_vec();
        unsafe { SecKeychainItemFreeContent(std::ptr::null_mut(), data) };
        String::from_utf8(bytes).map_err(|_| Error::Failed("the saved password is not UTF-8".into()))
    }

    pub fn delete(service: &str, user: &str) -> Result<(), Error> {
        let mut item = std::ptr::null_mut();
        let code = unsafe { SecKeychainFindGenericPassword(std::ptr::null(), length(service)?, service.as_ptr(),
            length(user)?, user.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), &mut item) };
        if code != 0 { return Err(status(code)); }
        let code = unsafe { SecKeychainItemDelete(item) };
        unsafe { CFRelease(item) };
        if code == 0 { Ok(()) } else { Err(status(code)) }
    }
}

// Built on every Unix so it is always type-checked; used on non-macOS.
#[cfg(all(not(test), feature = "desktop", unix))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod secret_tool {
    use super::Error;
    use std::io::Write;
    use std::process::{ Command, Stdio };

    fn run(args: &[&str], input: Option<&str>) -> Result<(bool, Vec<u8>, String), Error> {
        let mut child = Command::new("secret-tool").args(args)
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
            .map_err(|error| Error::Failed(format!("secret-tool (libsecret) is needed to save passwords: {error}")))?;
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            stdin.write_all(input.as_bytes()).map_err(|error| Error::Failed(error.to_string()))?;
        }
        let output = child.wait_with_output().map_err(|error| Error::Failed(error.to_string()))?;
        Ok((output.status.success(), output.stdout, String::from_utf8_lossy(&output.stderr).trim().to_string()))
    }

    pub fn get(service: &str, user: &str) -> Result<String, Error> {
        let (ok, stdout, stderr) = run(&["lookup", "service", service, "username", user], None)?;
        // A missing item exits with 1 and prints nothing.
        if !ok { return Err(if stderr.is_empty() { Error::NoEntry } else { Error::Failed(stderr) }); }
        String::from_utf8(stdout).map_err(|_| Error::Failed("the saved password is not UTF-8".into()))
    }

    pub fn set(service: &str, user: &str, password: &str) -> Result<(), Error> {
        let label = format!("--label=keyring:{user}@{service}");
        let (ok, _, stderr) = run(&["store", &label, "service", service, "username", user], Some(password))?;
        if ok { Ok(()) } else { Err(Error::Failed(stderr)) }
    }

    pub fn delete(service: &str, user: &str) -> Result<(), Error> {
        let (ok, _, stderr) = run(&["clear", "service", service, "username", user], None)?;
        if ok || stderr.is_empty() { Ok(()) } else { Err(Error::Failed(stderr)) }
    }
}

#[cfg(all(not(test), feature = "desktop", unix, not(target_os = "macos")))]
mod backend {
    pub use super::secret_tool::{ delete, get, set };
}

#[cfg(all(not(test), feature = "desktop", windows))]
mod backend {
    use super::Error;
    use std::ffi::c_void;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_ENTERPRISE: u32 = 3;
    const ERROR_NOT_FOUND: u32 = 1168;

    #[repr(C)]
    struct FileTime { low: u32, high: u32 }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct Credential {
        Flags: u32,
        Type: u32,
        TargetName: *mut u16,
        Comment: *mut u16,
        LastWritten: FileTime,
        CredentialBlobSize: u32,
        CredentialBlob: *mut u8,
        Persist: u32,
        AttributeCount: u32,
        Attributes: *mut c_void,
        TargetAlias: *mut u16,
        UserName: *mut u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredReadW(target: *const u16, kind: u32, flags: u32, credential: *mut *mut Credential) -> i32;
        fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *const c_void);
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLastError() -> u32;
    }

    fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() }

    fn target(service: &str, user: &str) -> Vec<u16> { wide(&format!("{user}.{service}")) }

    fn last_error() -> Error {
        match unsafe { GetLastError() } {
            ERROR_NOT_FOUND => Error::NoEntry,
            code => Error::Failed(format!("Windows error {code}")),
        }
    }

    pub fn get(service: &str, user: &str) -> Result<String, Error> {
        let mut credential = std::ptr::null_mut();
        if unsafe { CredReadW(target(service, user).as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 { return Err(last_error()); }
        let (blob, size) = unsafe { ((*credential).CredentialBlob, (*credential).CredentialBlobSize as usize) };
        let bytes = if size == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(blob, size) }.to_vec() };
        unsafe { CredFree(credential as *const c_void) };
        if bytes.len() % 2 != 0 { return Err(Error::Failed("the saved password is not UTF-16".into())); }
        let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        String::from_utf16(&units).map_err(|_| Error::Failed("the saved password is not UTF-16".into()))
    }

    pub fn set(service: &str, user: &str, password: &str) -> Result<(), Error> {
        let mut target = target(service, user);
        let mut user = wide(user);
        let (mut comment, mut alias) = (wide(""), wide(""));
        let mut blob: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let credential = Credential {
            Flags: 0, Type: CRED_TYPE_GENERIC, TargetName: target.as_mut_ptr(), Comment: comment.as_mut_ptr(),
            LastWritten: FileTime { low: 0, high: 0 }, CredentialBlobSize: blob.len() as u32, CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_ENTERPRISE, AttributeCount: 0, Attributes: std::ptr::null_mut(),
            TargetAlias: alias.as_mut_ptr(), UserName: user.as_mut_ptr(),
        };
        let written = unsafe { CredWriteW(&credential, 0) };
        blob.fill(0);
        if written == 0 { Err(last_error()) } else { Ok(()) }
    }

    pub fn delete(service: &str, user: &str) -> Result<(), Error> {
        if unsafe { CredDeleteW(target(service, user).as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 { Err(last_error()) } else { Ok(()) }
    }
}

#[cfg(all(not(test), feature = "desktop", not(unix), not(windows)))]
mod backend {
    use super::Error;
    fn unsupported() -> Error { Error::Failed("no secret store on this platform".into()) }
    pub fn get(_: &str, _: &str) -> Result<String, Error> { Err(unsupported()) }
    pub fn set(_: &str, _: &str, _: &str) -> Result<(), Error> { Err(unsupported()) }
    pub fn delete(_: &str, _: &str) -> Result<(), Error> { Err(unsupported()) }
}
