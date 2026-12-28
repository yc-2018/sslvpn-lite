//! Windows Credential Manager (DPAPI-backed, per-user) for the password only.

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Security::Credentials::{
    CredWriteW, CREDENTIALW, CRED_TYPE_GENERIC, CRED_PERSIST_LOCAL_MACHINE, CredDeleteW, CredFree,
    CredReadW,
};

fn target(profile_id: &str) -> String {
    if profile_id == "default" {
        // Keep the existing Windows credential for the migrated first profile.
        "SSLVPNLite/password".to_string()
    } else {
        format!("SSLVPNLite/password/{profile_id}")
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn save(profile_id: &str, username: &str, password: &str) -> Result<(), String> {
    let mut target = wide(&target(profile_id));
    let mut user = wide(username);
    // Credential Manager generic blobs are opaque. We store UTF-16LE bytes, no trailing NUL.
    let mut blob: Vec<u8> = password
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();

    let mut cred = CREDENTIALW::default();
    cred.Type = CRED_TYPE_GENERIC;
    cred.TargetName = target.as_mut_ptr();
    cred.UserName = user.as_mut_ptr();
    cred.CredentialBlobSize = u32::try_from(blob.len()).map_err(|_| "密码太长".to_string())?;
    cred.CredentialBlob = blob.as_mut_ptr();
    cred.Persist = CRED_PERSIST_LOCAL_MACHINE;

    let ok = unsafe { CredWriteW(&cred, 0) };
    blob.fill(0);
    if ok == 0 {
        Err(format!("CredWriteW 失败: {}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

pub fn read(profile_id: &str) -> Result<String, String> {
    let target = wide(&target(profile_id));
    let mut pointer: *mut CREDENTIALW = ptr::null_mut();
    let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pointer) };
    if ok == 0 {
        return Err(format!("CredReadW 失败: {}", std::io::Error::last_os_error()));
    }
    if pointer.is_null() {
        return Err("CredReadW 返回空指针".into());
    }
    let credential = unsafe { &*pointer };
    let result = if credential.CredentialBlob.is_null() || credential.CredentialBlobSize == 0 {
        Ok(String::new())
    } else if credential.CredentialBlobSize % 2 == 0 {
        let bytes = unsafe {
            std::slice::from_raw_parts(
                credential.CredentialBlob,
                credential.CredentialBlobSize as usize,
            )
        };
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).map_err(|e| format!("保存的密码不是合法 UTF-16: {e}"))
    } else {
        Err("保存的密码格式无效".into())
    };
    unsafe { CredFree(pointer as *const c_void) };
    result
}

pub fn delete(profile_id: &str) -> Result<(), String> {
    let target = wide(&target(profile_id));
    let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok != 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    // 1168 = ERROR_NOT_FOUND: deleting a non-existent credential is already the desired state.
    if err.raw_os_error() == Some(1168) {
        Ok(())
    } else {
        Err(format!("CredDeleteW 失败: {err}"))
    }
}
