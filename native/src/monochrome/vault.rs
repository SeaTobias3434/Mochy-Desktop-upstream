use super::Session;
use windows_sys::Win32::Security::Credentials::*;

#[cfg(test)]
fn target() -> Vec<u16> {
    static NAME: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| format!("MochyDesktop/Test/{}\0", uuid::Uuid::new_v4()));
    NAME.encode_utf16().collect()
}

#[cfg(not(test))]
fn target() -> Vec<u16> {
    static PROFILE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| mochy_core::profiles::load().active);
    format!("MochyDesktop/Monochrome/{}\0", *PROFILE)
        .encode_utf16()
        .collect()
}
pub(super) fn read() -> Option<Session> {
    let mut raw = std::ptr::null_mut();
    // Windows owns the returned allocation until CredFree. Deserialize into an owned value first.
    unsafe {
        if CredReadW(target().as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
            return None;
        }
        let entry = &*raw;
        let session = if entry.CredentialBlob.is_null() {
            None
        } else {
            serde_json::from_slice(std::slice::from_raw_parts(
                entry.CredentialBlob,
                entry.CredentialBlobSize as usize,
            ))
            .ok()
        };
        CredFree(raw.cast());
        session
    }
}
pub(super) fn write(session: &Session) -> bool {
    let mut name = target();
    let Ok(mut bytes) = serde_json::to_vec(session) else {
        return false;
    };
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // Both backing buffers outlive the synchronous call.
    unsafe { CredWriteW(&entry, 0) != 0 }
}
pub(super) fn clear() -> bool {
    unsafe {
        CredDeleteW(target().as_ptr(), CRED_TYPE_GENERIC, 0) != 0
            || std::io::Error::last_os_error().raw_os_error() == Some(1168)
    }
}
