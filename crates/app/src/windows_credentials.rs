//! Adapted from Lexique translation_credentials.rs at 9460380edfcbbd7a6e2d95f3f9918464436f8ebb (MIT).
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use cap_fs_ext::OpenOptionsFollowExt;
use cap_primitives::fs::FollowSymlinks;
use cap_std::fs::{Dir, MetadataExt, OpenOptions};
use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

use vane_core::credentials::CredentialStatus;

pub struct WindowsCredentials(Dir);

enum LoadError {
    Corrupt,
    Other(String),
}
impl From<String> for LoadError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}
impl From<&str> for LoadError {
    fn from(message: &str) -> Self {
        Self::Other(message.into())
    }
}
impl From<LoadError> for String {
    fn from(error: LoadError) -> Self {
        match error {
            LoadError::Corrupt => "Corrupt credentials file".into(),
            LoadError::Other(message) => message,
        }
    }
}

impl WindowsCredentials {
    pub fn new(directory: &Path) -> Result<Self, String> {
        let metadata = std::fs::symlink_metadata(directory)
            .map_err(|_| "Cannot inspect credential directory")?;
        use std::os::windows::fs::MetadataExt as _;
        if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
            return Err("Invalid credential directory".into());
        }
        Ok(Self(
            Dir::open_ambient_dir(directory, cap_std::ambient_authority())
                .map_err(|_| "Cannot open credential directory")?,
        ))
    }

    fn load(&self) -> Result<BTreeMap<String, String>, LoadError> {
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        let file = match self.0.open_with("service-credentials.json", &options) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(BTreeMap::new());
            }
            Err(error) => {
                return Err(format!(
                    "Could not open credentials (OS code {:?})",
                    error.raw_os_error()
                )
                .into());
            }
        };
        let metadata = file.metadata().map_err(|error| {
            format!(
                "Could not inspect credentials (OS code {:?})",
                error.raw_os_error()
            )
        })?;
        if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 || metadata.len() > 65536
        {
            return Err("Invalid credentials file".into());
        }
        let mut content = Vec::new();
        file.take(65537)
            .read_to_end(&mut content)
            .map_err(|error| {
                format!(
                    "Could not read credentials (OS code {:?})",
                    error.raw_os_error()
                )
            })?;
        if content.len() > 65536 {
            return Err("Invalid credentials file".into());
        }
        serde_json::from_slice(&content).map_err(|_| LoadError::Corrupt)
    }

    fn load_for_update(&self) -> Result<(BTreeMap<String, String>, bool), String> {
        let (slots, damaged) = match self.load() {
            Ok(slots) => {
                let damaged = slots.iter().any(|(slot, encoded)| {
                    valid_slot(slot).is_err()
                        || STANDARD
                            .decode(encoded)
                            .ok()
                            .and_then(|encrypted| unprotect(&encrypted, slot).ok())
                            .map(Zeroizing::new)
                            .is_none()
                });
                (slots, damaged)
            }
            Err(LoadError::Corrupt) => (BTreeMap::new(), true),
            Err(error) => return Err(error.into()),
        };
        if !damaged {
            return Ok((slots, false));
        }
        let mut input_options = OpenOptions::new();
        input_options.read(true).follow(FollowSymlinks::No);
        let input = self
            .0
            .open_with("service-credentials.json", &input_options)
            .map_err(|error| {
                format!(
                    "Could not preserve credentials (OS code {:?})",
                    error.raw_os_error()
                )
            })?;
        let metadata = input.metadata().map_err(|error| {
            format!(
                "Could not inspect credentials (OS code {:?})",
                error.raw_os_error()
            )
        })?;
        if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 || metadata.len() > 65536
        {
            return Err("Invalid credentials file".into());
        }
        let mut damaged_content = Vec::new();
        input
            .take(65537)
            .read_to_end(&mut damaged_content)
            .map_err(|_| "Could not preserve credentials")?;
        if damaged_content.len() > 65536 {
            return Err("Invalid credentials file".into());
        }
        for entry in self
            .0
            .entries()
            .map_err(|_| "Could not inspect credential backups")?
        {
            let entry = entry.map_err(|_| "Could not inspect credential backups")?;
            let name = entry.file_name();
            if !name.to_string_lossy().starts_with(".credentials-corrupt-") {
                continue;
            }
            let Ok(existing) = self.0.open_with(&name, &input_options) else {
                continue;
            };
            let mut bytes = Vec::new();
            if existing.take(65537).read_to_end(&mut bytes).is_ok() && bytes == damaged_content {
                return Ok((slots, true));
            }
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Could not preserve credentials")?
            .as_nanos();
        let backup = format!(".credentials-corrupt-{}-{nonce}.json", std::process::id());
        let mut output_options = OpenOptions::new();
        output_options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        let mut output = self
            .0
            .open_with(&backup, &output_options)
            .map_err(|error| {
                format!(
                    "Could not preserve credentials (OS code {:?})",
                    error.raw_os_error()
                )
            })?;
        output.write_all(&damaged_content).map_err(|error| {
            format!(
                "Could not preserve credentials (OS code {:?})",
                error.raw_os_error()
            )
        })?;
        output.sync_all().map_err(|error| {
            format!(
                "Could not preserve credentials (OS code {:?})",
                error.raw_os_error()
            )
        })?;
        Ok((slots, true))
    }

    fn save(&self, slots: &BTreeMap<String, String>) -> Result<(), String> {
        let content = serde_json::to_vec(slots).map_err(|_| "Could not encode credentials")?;
        if content.len() > 65536 {
            return Err("Credentials file is too large".into());
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Could not create credentials file")?
            .as_nanos();
        let temporary = format!(".credentials-{}-{nonce}.tmp", std::process::id());
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        let mut file = self.0.open_with(&temporary, &options).map_err(|error| {
            format!(
                "Could not create credentials file (OS code {:?})",
                error.raw_os_error()
            )
        })?;
        let result = (|| {
            file.write_all(&content).map_err(|error| {
                format!(
                    "Could not write credentials (OS code {:?})",
                    error.raw_os_error()
                )
            })?;
            file.sync_all().map_err(|error| {
                format!(
                    "Could not sync credentials (OS code {:?})",
                    error.raw_os_error()
                )
            })?;
            drop(file);
            self.0
                .rename(&temporary, &self.0, "service-credentials.json")
                .map_err(|error| {
                    format!(
                        "Could not publish credentials (OS code {:?})",
                        error.raw_os_error()
                    )
                })?;
            Ok(())
        })();
        let _ = self.0.remove_file(&temporary);
        result
    }
}

impl WindowsCredentials {
    pub fn status(&self, slot: &str) -> CredentialStatus {
        match self.read(slot) {
            Ok(Some(_)) => CredentialStatus::Configured,
            Ok(None) => CredentialStatus::Missing,
            Err(_) => CredentialStatus::Unreadable,
        }
    }

    pub fn read(&self, slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        valid_slot(slot)?;
        let _lock = lock(&self.0)?;
        let slots = match self.load() {
            Ok(slots) => slots,
            Err(LoadError::Corrupt) => {
                self.load_for_update()?;
                return Err(LoadError::Corrupt.into());
            }
            Err(error) => return Err(error.into()),
        };
        let result = slots
            .get(slot)
            .map(|encoded| {
                let encrypted = STANDARD
                    .decode(encoded)
                    .map_err(|_| "Unreadable credential")?;
                Ok(Zeroizing::new(unprotect(&encrypted, slot)?))
            })
            .transpose();
        if result.is_err() {
            self.load_for_update()?;
        }
        result
    }

    pub fn write(&self, slot: &str, secret: &[u8]) -> Result<(), String> {
        valid_slot(slot)?;
        if secret.is_empty() || secret.len() > 16384 {
            return Err("Invalid credential length".into());
        }
        let encrypted = protect(secret, slot)?;
        let _lock = lock(&self.0)?;
        let (mut slots, _) = self.load_for_update()?;
        slots.insert(slot.into(), STANDARD.encode(encrypted));
        self.save(&slots)
    }

    pub fn clear(&self, slot: &str) -> Result<(), String> {
        valid_slot(slot)?;
        let _lock = lock(&self.0)?;
        let (mut slots, needs_repair) = self.load_for_update()?;
        if slots.remove(slot).is_some() || needs_repair {
            self.save(&slots)?;
        }
        Ok(())
    }
}

fn valid_slot(slot: &str) -> Result<(), String> {
    if slot.is_empty()
        || slot.len() > 64
        || !slot
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Invalid credential slot".into());
    }
    Ok(())
}

fn lock(dir: &Dir) -> Result<std::fs::File, String> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create(true)
        .follow(FollowSymlinks::No);
    let file = dir
        .open_with(".credentials.lock", &options)
        .map_err(|_| "Cannot open credential lock")?
        .into_std();
    use std::os::windows::fs::MetadataExt as _;
    let metadata = file
        .metadata()
        .map_err(|_| "Cannot inspect credential lock")?;
    if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
        return Err("Invalid credential lock".into());
    }
    let start = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock)
                if start.elapsed() < std::time::Duration::from_secs(2) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            Err(_) => return Err("Credential store is busy or unavailable".into()),
        }
    }
}

fn crypt(input: &[u8], slot: &str, encrypt: bool) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: input
            .len()
            .try_into()
            .map_err(|_| "Credential is too large")?,
        pbData: input.as_ptr().cast_mut(),
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: slot
            .len()
            .try_into()
            .map_err(|_| "Invalid credential slot")?,
        pbData: slot.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // DPAPI allocates output with LocalAlloc; both input buffers remain alive through the call.
    unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
        .map_err(|error| format!("Credential protection failed (OS code {})", error.code().0))?;
        let bytes = if output.cbData == 0 {
            Vec::new()
        } else {
            let slice = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
            let copy = slice.to_vec();
            slice.zeroize();
            copy
        };
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(bytes)
    }
}

fn protect(input: &[u8], slot: &str) -> Result<Vec<u8>, String> {
    crypt(input, slot, true)
}

fn unprotect(input: &[u8], slot: &str) -> Result<Vec<u8>, String> {
    crypt(input, slot, false)
}

impl vane_core::credentials::SecretStore for WindowsCredentials {
    fn read(&self, slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        WindowsCredentials::read(self, slot)
    }
}

#[cfg(test)]
#[path = "credential_tests.rs"]
mod persistence_tests;
