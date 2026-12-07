use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

use crate::vault::{self, Unlocked};

#[derive(Parser)]
#[command(version, about = "RatOTP — offline encrypted terminal authenticator")]
pub struct Cli {
    /// Vault file to use (default: platform application data directory)
    #[arg(long, global = true, env = "RATOTP_VAULT", value_name = "FILE")]
    vault: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Show the active vault and automatic-backup locations
    Paths,
    /// List automatic encrypted snapshots, newest first
    Backups,
    /// Export an encrypted vault; never overwrites an existing file
    Export {
        #[arg(value_name = "DESTINATION")]
        destination: PathBuf,
    },
    /// Import an encrypted vault (replaces accounts; does not merge)
    Import {
        #[arg(value_name = "SOURCE")]
        source: PathBuf,
        /// Replace an existing vault, saving its previous version first
        #[arg(long)]
        replace: bool,
    },
    /// Restore a snapshot; omit SOURCE to use the newest automatic snapshot
    Restore {
        #[arg(value_name = "SOURCE")]
        source: Option<PathBuf>,
        /// Replace an existing vault, saving its previous version first
        #[arg(long)]
        replace: bool,
    },
}

impl Cli {
    pub fn path(&self) -> Result<PathBuf> {
        if let Some(path) = &self.vault {
            anyhow::ensure!(!path.as_os_str().is_empty(), "Vault path cannot be empty");
            let path = std::path::absolute(path)?;
            anyhow::ensure!(path.file_name().is_some(), "Specify a vault filename");
            return Ok(path);
        }
        let dirs = directories::ProjectDirs::from("io", "ratotp", "ratotp")
            .context("Cannot determine private application data directory")?;
        let path = dirs.data_local_dir().join("vault.bin");
        if !path.try_exists()?
            && let Some(legacy) = directories::ProjectDirs::from("io", "authtui", "authtui")
        {
            let legacy_path = legacy.data_local_dir().join("vault.bin");
            if legacy_path.try_exists()? {
                return Ok(legacy_path);
            }
        }
        Ok(path)
    }

    /// Returns true if a CLI command was handled; false opens the TUI.
    pub fn execute(&self, path: &Path) -> Result<bool> {
        let Some(command) = &self.command else {
            return Ok(false);
        };
        match command {
            Command::Paths => {
                println!("Vault: {}", path.display());
                println!("Backups: {}", vault::backup_directory(path).display());
                println!(
                    "Custom theme: {}",
                    path.with_file_name("custom-theme.json").display()
                );
            }
            Command::Backups => {
                let files = vault::backups(path)?;
                if files.is_empty() {
                    println!("No snapshots yet. A snapshot is saved before each account change.");
                }
                for file in files.iter().rev() {
                    println!("{}", file.display());
                }
            }
            Command::Export { destination } => {
                let destination = std::path::absolute(destination)?;
                anyhow::ensure!(
                    !destination.try_exists()?,
                    "Export destination already exists"
                );
                let password =
                    Zeroizing::new(rpassword::prompt_password("Vault master password: ")?);
                let unlocked = Unlocked::open(path, &password)?;
                unlocked.save(&destination, true)?;
                println!("Encrypted export saved to {}", destination.display());
                println!("Unlock it with the same master password.");
            }
            Command::Import { source, replace } => import(path, source, *replace)?,
            Command::Restore { source, replace } => {
                let source = match source {
                    Some(source) => source.clone(),
                    None => vault::backups(path)?
                        .pop()
                        .context("No automatic snapshots available")?,
                };
                import(path, &source, *replace)?;
            }
        }
        Ok(true)
    }
}

fn import(path: &Path, source: &Path, replace: bool) -> Result<()> {
    let exists = path.try_exists()?;
    if exists && !replace {
        bail!(
            "Vault already exists. Use --replace to replace it and back up its current contents."
        );
    }
    if exists && std::fs::canonicalize(path)? == std::fs::canonicalize(source)? {
        bail!("Source and destination are the same vault");
    }
    let password = Zeroizing::new(rpassword::prompt_password("Backup master password: ")?);
    restore_from(path, source, &password, replace)?;
    println!("Vault restored to {}", path.display());
    println!("Use the backup's master password to unlock it. Accounts were replaced, not merged.");
    Ok(())
}

fn restore_from(path: &Path, source: &Path, password: &str, replace: bool) -> Result<()> {
    let exists = path.try_exists()?;
    anyhow::ensure!(!exists || replace, "Destination exists");
    // Authenticate and deserialize the complete source before touching the target.
    let unlocked = Unlocked::open(source, password)?;
    unlocked.save(path, !exists)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_import_preserves_destination_and_restore_keeps_old_version() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("portable.bin");
        let target = dir.path().join("vault.bin");
        Unlocked::create("source password")
            .unwrap()
            .save(&source, true)
            .unwrap();
        Unlocked::create("target password")
            .unwrap()
            .save(&target, true)
            .unwrap();
        let before = std::fs::read(&target).unwrap();
        assert!(restore_from(&target, &source, "wrong password", true).is_err());
        assert_eq!(before, std::fs::read(&target).unwrap());
        assert!(restore_from(&target, &source, "source password", false).is_err());
        restore_from(&target, &source, "source password", true).unwrap();
        assert!(Unlocked::open(&target, "source password").is_ok());
        let snapshots = vault::backups(&target).unwrap();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(std::fs::read(&snapshots[0]).unwrap(), before);
        assert!(Unlocked::open(&snapshots[0], "target password").is_ok());
    }
}
