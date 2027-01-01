//! Your Notion token in the system's password store: the Keychain on a Mac,
//! Credential Manager on Windows. Android and Linux have none that the app
//! uses; the token then stays in a file that only you (on Android, only this
//! app) can read.

use anyhow::Result;

/// Under these names it shows in the system's own list of passwords.
#[cfg(all(any(target_os = "macos", windows), not(test)))]
const NAMES: (&str, &str) = if cfg!(debug_assertions) {
    ("MarkitPDF (test)", "Notion token")
} else {
    ("MarkitPDF", "Notion token")
};

// (Tests inside the app work with the file: they run side by side, and there
// is only one password store.)
#[cfg(all(any(target_os = "macos", windows), not(test)))]
mod system {
    use super::*;

    fn entry() -> Result<keyring::Entry> {
        Ok(keyring::Entry::new(NAMES.0, NAMES.1)?)
    }

    pub fn set(token: &str) -> Result<()> {
        Ok(entry()?.set_password(token)?)
    }

    pub fn get() -> Result<String> {
        Ok(entry()?.get_password()?)
    }

    pub fn remove() -> Result<()> {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(not(all(any(target_os = "macos", windows), not(test))))]
mod system {
    use super::*;

    pub fn set(_token: &str) -> Result<()> {
        anyhow::bail!("there is no password store")
    }

    pub fn get() -> Result<String> {
        anyhow::bail!("there is no password store")
    }

    pub fn remove() -> Result<()> {
        Ok(())
    }
}

pub use system::*;
