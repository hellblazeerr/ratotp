use anyhow::{Context, Result, bail};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const MAGIC: &[u8; 8] = b"RATOTP01";
// Read compatibility for vaults created before the application was renamed.
const LEGACY_MAGIC: &[u8; 8] = b"AUTHTUI1";
const HEADER: usize = 8 + 16 + 24;
const MAX_SIZE: u64 = 16 * 1024 * 1024;
const BACKUP_LIMIT: usize = 5;

// Only newly created directories receive private permissions. A user-selected
// location may be inside an existing shared directory whose mode we must preserve.
fn create_private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).context("Cannot inspect vault")?;
    if !meta.file_type().is_file() || meta.len() > MAX_SIZE {
        bail!("Vault is not a regular file or is too large");
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_SIZE + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 <= MAX_SIZE, "Vault is too large");
    Ok(bytes)
}

pub fn backup_directory(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".backups");
    path.with_file_name(name)
}

/// Oldest first. Only application-owned snapshot filenames are considered.
pub fn backups(path: &Path) -> Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(backup_directory(path)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).context("Cannot list encrypted backups"),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if entry.file_type()?.is_file() && name.starts_with("snapshot-") && name.ends_with(".bin") {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn snapshot(path: &Path) -> Result<()> {
    let bytes = read_file(path)?;
    let dir = backup_directory(path);
    create_private_dir(&dir)?;
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let destination = dir.join(format!(
        "snapshot-{timestamp:032}-{:016x}.bin",
        OsRng.next_u64()
    ));
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(destination).map_err(|e| e.error)?;
    #[cfg(unix)]
    fs::File::open(&dir)?.sync_all()?;
    let files = backups(path)?;
    let surplus = files.len().saturating_sub(BACKUP_LIMIT);
    for old in files.into_iter().take(surplus) {
        fs::remove_file(old)?;
    }
    #[cfg(unix)]
    fs::File::open(&dir)?.sync_all()?;
    Ok(())
}

pub fn lock_directory(path: &Path) -> Result<fs::File> {
    let parent = path.parent().context("Invalid vault location")?;
    create_private_dir(parent)?;
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let lock = options.open(parent.join("vault.lock"))?;
    lock.try_lock()
        .context("Cannot lock vault; another RatOTP instance may be running")?;
    Ok(lock)
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Account {
    pub label: String,
    pub uri: String,
}

#[derive(Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Vault {
    pub accounts: Vec<Account>,
}

pub struct Unlocked {
    pub vault: Vault,
    key: Zeroizing<[u8; 32]>,
    salt: [u8; 16],
}

fn derive(password: &str, salt: &[u8; 16]) -> Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(65536, 3, 1, Some(32))
        .map_err(|_| anyhow::anyhow!("Invalid key derivation parameters"))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| anyhow::anyhow!("Key derivation failed"))?;
    Ok(key)
}

impl Unlocked {
    pub fn create(password: &str) -> Result<Self> {
        let mut salt = [0; 16];
        OsRng.fill_bytes(&mut salt);
        Ok(Self {
            vault: Vault::default(),
            key: derive(password, &salt)?,
            salt,
        })
    }

    pub fn open(path: &Path, password: &str) -> Result<Self> {
        let bytes = read_file(path).context("Cannot read vault")?;
        if bytes.len() < HEADER + 16 || (&bytes[..8] != MAGIC && &bytes[..8] != LEGACY_MAGIC) {
            bail!("Unsupported or damaged vault");
        }
        let salt: [u8; 16] = bytes[8..24].try_into()?;
        let key = derive(password, &salt)?;
        let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref()).unwrap();
        let plain = Zeroizing::new(
            cipher
                .decrypt(
                    XNonce::from_slice(&bytes[24..HEADER]),
                    Payload {
                        msg: &bytes[HEADER..],
                        aad: &bytes[..HEADER],
                    },
                )
                .map_err(|_| anyhow::anyhow!("Incorrect password or damaged vault"))?,
        );
        let vault = serde_json::from_slice(&plain).context("Invalid vault contents")?;
        Ok(Self { vault, key, salt })
    }

    pub fn save(&self, path: &Path, initial: bool) -> Result<()> {
        let parent = path.parent().context("Invalid vault location")?;
        create_private_dir(parent)?;
        let mut nonce = [0; 24];
        OsRng.fill_bytes(&mut nonce);
        let mut bytes = Vec::from(MAGIC.as_slice());
        bytes.extend_from_slice(&self.salt);
        bytes.extend_from_slice(&nonce);
        let plain = Zeroizing::new(serde_json::to_vec(&self.vault)?);
        if plain.len() as u64 + HEADER as u64 + 16 > MAX_SIZE {
            bail!("Vault size limit reached");
        }
        let cipher = XChaCha20Poly1305::new_from_slice(self.key.as_ref()).unwrap();
        let encrypted = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: &bytes,
                },
            )
            .map_err(|_| anyhow::anyhow!("Encryption failed"))?;
        bytes.extend_from_slice(&encrypted);
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        if !initial {
            snapshot(path).context("Could not back up current vault; save cancelled")?;
        }
        if initial {
            tmp.persist_noclobber(path).map_err(|e| e.error)?;
        } else {
            tmp.persist(path).map_err(|e| e.error)?;
        }
        #[cfg(unix)]
        fs::File::open(parent)?.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_retain_five_previous_versions_and_failed_backup_aborts_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.bin");
        let mut vault = Unlocked::create("snapshot password").unwrap();
        vault.save(&path, true).unwrap();
        let mut previous_versions = Vec::new();
        for index in 0..7 {
            previous_versions.push(fs::read(&path).unwrap());
            vault.vault.accounts.push(Account {
                label: format!("account-{index}"),
                uri: "secret".into(),
            });
            vault.save(&path, false).unwrap();
        }
        let snapshots = backups(&path).unwrap();
        assert_eq!(snapshots.len(), BACKUP_LIMIT);
        for (snapshot, expected) in snapshots.iter().zip(&previous_versions[2..]) {
            assert_eq!(&fs::read(snapshot).unwrap(), expected);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs::metadata(snapshot).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
        }
        let newest = snapshots.last().unwrap();
        assert_eq!(
            Unlocked::open(newest, "snapshot password")
                .unwrap()
                .vault
                .accounts
                .len(),
            6
        );

        // A blocked backup location must never silently discard the previous vault.
        let before = fs::read(&path).unwrap();
        fs::rename(backup_directory(&path), dir.path().join("saved-backups")).unwrap();
        fs::write(backup_directory(&path), b"blocked").unwrap();
        assert!(vault.save(&path, false).is_err());
        assert_eq!(before, fs::read(&path).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn custom_location_preserves_existing_directory_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o750)).unwrap();
        let path = dir.path().join("portable.bin");
        let _lock = lock_directory(&path).unwrap();
        Unlocked::create("portable password")
            .unwrap()
            .save(&path, true)
            .unwrap();
        assert_eq!(
            fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn legacy_vault_opens_and_upgrades_on_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let vault = Unlocked::create("legacy test password").unwrap();
        let mut nonce = [0; 24];
        OsRng.fill_bytes(&mut nonce);
        let mut bytes = Vec::from(LEGACY_MAGIC.as_slice());
        bytes.extend_from_slice(&vault.salt);
        bytes.extend_from_slice(&nonce);
        let plain = Zeroizing::new(serde_json::to_vec(&vault.vault).unwrap());
        let cipher = XChaCha20Poly1305::new_from_slice(vault.key.as_ref()).unwrap();
        let ciphertext = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: &bytes,
                },
            )
            .unwrap();
        bytes.extend_from_slice(&ciphertext);
        fs::write(&path, bytes).unwrap();
        let reopened = Unlocked::open(&path, "legacy test password").unwrap();
        reopened.save(&path, false).unwrap();
        assert_eq!(&fs::read(&path).unwrap()[..8], MAGIC);
        assert!(Unlocked::open(&path, "legacy test password").is_ok());
    }

    #[test]
    fn encrypted_roundtrip_authentication_and_nonce() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let mut vault = Unlocked::create("correct horse battery staple").unwrap();
        vault.vault.accounts.push(Account {
            label: "private-account".into(),
            uri: "private-secret".into(),
        });
        vault.save(&path, true).unwrap();
        let first = fs::read(&path).unwrap();
        assert!(!first.windows(14).any(|w| w == b"private-secret"));
        assert!(Unlocked::open(&path, "wrong").is_err());
        let reopened = Unlocked::open(&path, "correct horse battery staple").unwrap();
        assert_eq!(reopened.vault.accounts[0].label, "private-account");
        reopened.save(&path, false).unwrap();
        assert_ne!(first, fs::read(&path).unwrap());
        assert!(reopened.save(&path, true).is_err());
        let mut damaged = fs::read(&path).unwrap();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&path, damaged).unwrap();
        assert!(Unlocked::open(&path, "correct horse battery staple").is_err());
    }
}
