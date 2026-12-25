//! Passwords of backup targets, in the Keychain (macOS) or Credential Manager (Windows).
//! shortcut: Linux has no store here, so passwords stay in a file only the user can read;
//! add keyring's secret-service there once the release build has libdbus.

use uuid::Uuid;

#[cfg(any(target_os = "macos", windows))]
fn entry(id: Uuid) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new("eay-sweep backup", &id.to_string())
}

/// Whether the password is in the store now.
pub fn save(id: Uuid, secret: &str) -> bool {
    #[cfg(any(target_os = "macos", windows))]
    return entry(id).and_then(|e| e.set_password(secret)).is_ok();
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (id, secret);
        false
    }
}

/// `None` when nothing was saved for `id`.
pub fn load(id: Uuid) -> Result<Option<String>, String> {
    #[cfg(any(target_os = "macos", windows))]
    match entry(id).and_then(|e| e.get_password()) {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Could not read the saved password: {e}")),
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = id;
        Ok(None)
    }
}

pub fn delete(id: Uuid) {
    #[cfg(any(target_os = "macos", windows))]
    let _ = entry(id).and_then(|e| e.delete_credential());
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = id;
}
