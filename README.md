# RatOTP

**Your authenticator, in your terminal.**

A local-first TOTP authenticator written in Rust with [Ratatui](https://ratatui.rs/)
and Crossterm. Store your accounts in an encrypted vault, generate verification
codes offline, and copy them without leaving your terminal.

## Demo

![RatOTP demo: unlocking the vault, adding an account, and copying a live verification code](docs/demo.gif)

## Features

- **Encrypted vault** — master-password protection with Argon2id and XChaCha20-Poly1305.
- **Offline operation** — no sign-up, cloud services, telemetry, or application networking.
- **TOTP support** — add Base32 secrets or `otpauth://totp/…` URIs.
- **Live codes** — large code display and a countdown that turns amber near expiry.
- **Clipboard integration** — copy with a keystroke; automatic cleanup after 30 seconds.
- **Keyboard and mouse** — account selection, scrolling, clickable shortcuts, and forms.
- **Personalization** — five built-in themes plus reloadable, named custom palettes.
- **Automatic locking** — locks after two minutes without input.
- **Recovery and portability** — five encrypted snapshots, verified restore/import,
  encrypted export, and a configurable vault location.

## Installation

### Install from crates.io (recommended)

With [rustup](https://rustup.rs/) or another current stable Rust toolchain:

```sh
cargo install ratotp
```

No repository cloning or separate Rust project is needed. You can also pin the
currently published version explicitly:

```sh
cargo install ratotp@0.1.0
```

To use your published lockfile, use `cargo install ratotp --locked`.
For faster rebuilds on a machine with more than one CPU core, use
`cargo install ratotp -j4` (or choose a different job count).

This builds an optimized binary and installs it into Cargo's binary directory
(normally `~/.cargo/bin`). Start it from any directory:

```sh
ratotp
```

If your shell reports `command not found`, add Cargo's binary directory to `PATH`.
For Bash or Zsh:

```sh
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
```

Add that line to `~/.bashrc` or `~/.zshrc` to keep it across terminal sessions.

### Clone and install from source

```sh
git clone https://github.com/hellblazeerr/ratotp.git
cd ratotp
cargo install --path . --locked
```

This also installs an optimized `ratotp` binary into Cargo's binary directory.
Building from source requires access to the cloned repository.

#### Build without installing

From the repository directory:

```sh
cargo build --release --locked
./target/release/ratotp
```

### Update or uninstall

Reinstall the newest published crates.io release:

```sh
cargo install ratotp --force
```

From a local checkout, rebuild and reinstall your checked-out source instead:

```sh
cargo install --path . --locked --force
```

Remove the installed binary:

```sh
cargo uninstall ratotp
```

Uninstalling the binary does not delete your vault or theme preferences.

### Requirements

- An interactive terminal, at least **38 columns × 24 rows**; **100 × 30** recommended.
- True-color support for the intended theme colors.
- An accurate system clock for valid TOTP codes.
- A desktop clipboard for copying codes. X11 and compatible Wayland clipboard
  support are enabled; clipboard access may be unavailable over SSH or headless sessions.

Development and terminal smoke checks have been performed on Linux.

## Getting started

1. Run `ratotp`.
2. Create and confirm a master password of at least 12 characters.
3. Press **a**, enter an account label, and paste the secret key or TOTP URI
   provided by the service you are setting up.
4. Select an account and press **c** or **Enter** to copy its current code.
5. Press **l** to lock the vault or **q** to quit.

A TOTP secret is a key, not a password hash. Raw Base32 secrets default to
SHA-1, six digits, and a 30-second period. URI imports preserve issuer,
algorithm, digits, and period. Supported algorithms are SHA-1, SHA-256, and
SHA-512, with 6–8 digits and periods of 1–300 seconds.

**There is no master-password recovery.** Keep your providers' recovery codes
somewhere safe and separate from this vault.

## Controls

### Dashboard

| Key | Action |
| --- | --- |
| `↑` / `↓` or `k` / `j` | Select account |
| `a` | Add account |
| `c` or `Enter` | Copy selected code |
| `r` | Rename selected account |
| `d` | Delete selected account, with confirmation |
| `l` or `Esc` | Lock vault |
| `q` | Quit |

### Forms and global shortcuts

| Key | Action |
| --- | --- |
| `Tab` / `Shift+Tab` | Switch fields |
| `Enter` | Advance or submit |
| `Esc` | Cancel form; exit from setup/unlock |
| `Ctrl+u` | Clear the active password/secret field |
| `F2` | Cycle themes and save the selection |
| `F5` | Reload custom themes and apply the selected or first custom palette |
| `Ctrl+c` | Quit from any screen |

Click account rows, footer shortcuts, form buttons, or input fields.
Use the mouse wheel to move through accounts. Label fields support cursor
editing; masked password and secret fields support append/backspace editing.
Bracketed paste inserts text without executing shortcuts.

## Themes

Press **F2** to cycle through:

| Theme | Style |
| --- | --- |
| Midnight | Deep blue with mint accents |
| Catppuccin | Soft dark tones with lavender accents |
| Nord | Cool slate with icy blue accents |
| Dracula | Dark gray with purple accents |
| Paper | Warm light background with teal accents |

The selection is remembered between launches. The layout uses an account sidebar
and code card on wide terminals, and stacks them on narrower screens.

### Create custom themes

After launching the app once, copy the included template beside your vault.
It includes **Ocean** and **Forest**. On Linux with the default vault location,
from the project directory:

```sh
cp custom-theme.example.json "${XDG_DATA_HOME:-$HOME/.local/share}/ratotp/custom-theme.json"
```

For custom or legacy vault locations, use `ratotp paths` to find the correct
custom-theme file. Edit `custom-theme.json` to add named palettes:

```json
{
  "themes": [
    {
      "name": "Ocean",
      "colors": {
        "bg": "#101820",
        "panel": "#18232E",
        "border": "#364B60",
        "text": "#E5EDF5",
        "muted": "#9EADBE",
        "accent": "#7DD3FC",
        "warning": "#FBBF24",
        "selection": "#25435A"
      }
    },
    {
      "name": "Forest",
      "colors": {
        "bg": "#111B16",
        "panel": "#19271F",
        "border": "#3A5142",
        "text": "#E2EDE5",
        "muted": "#A1B5A7",
        "accent": "#8ED6A5",
        "warning": "#F0C674",
        "selection": "#2B4936"
      }
    }
  ]
}
```

| Field | Used for |
| --- | --- |
| `bg` | Screen background |
| `panel` | Card and input backgrounds |
| `border` | Panel and inactive input outlines |
| `text` | Primary text |
| `muted` | Secondary text and help labels |
| `accent` | Codes, focused inputs, and shortcut keys |
| `warning` | Expiring codes and deletion prompts |
| `selection` | Selected account and shortcut-key backgrounds |

Press **F2** to cycle through the five built-ins, then your custom themes in file
order. Their names appear in the footer, and your selection is saved **by name**,
so rearranging the file does not change which theme is selected next launch.

Press **F5** to reload the whole collection without restarting. If your selected
custom theme still exists, it stays selected with its updated colors. Otherwise,
the first custom theme is applied, including when switching from a built-in theme.

- Include 1–32 themes in a file of at most 64 KiB.
- Names must be 1–24 characters, with no surrounding whitespace or control characters.
- Names must be unique (case-insensitively) and cannot match built-in theme names.
  Saved selections match the exact name, including capitalization.
- Each `colors` object must contain all eight `#RRGGBB` fields above.
- Unknown fields and invalid colors are rejected.

An invalid reload keeps the entire current collection and selection intact.
If a saved custom name is missing or the file is invalid on startup, the app
uses Midnight. Invalid-file errors appear in the status line.

**Existing single-palette files still work.** The old format with eight color
fields directly at the root is loaded as one theme named **Custom**. To migrate,
place those fields inside a `colors` object in the named collection format.

## Data and backups

### Choose a vault location

Use the default location, or point RatOTP at a specific file:

```sh
ratotp --vault /path/to/private/vault.bin
```

You can also set `RATOTP_VAULT` in your shell:

```sh
export RATOTP_VAULT="$HOME/private/ratotp/vault.bin"
ratotp
```

`--vault` takes precedence over the environment variable. A new path starts
first-time setup; it does not move an existing vault. Theme preferences live
beside the selected vault. Use `ratotp paths` to show the actual vault, backup,
and custom-theme locations, including legacy installations.

### Automatic snapshots

Before replacing a vault after an account add, rename, deletion, import, or
restore, RatOTP saves its **previous encrypted contents**. The newest five
snapshots are retained in `<vault-filename>.backups/` beside the vault.
If creating the backup fails, the vault change is cancelled.
Initial setup does not create a snapshot.

Older automatic snapshots are deleted as new ones are saved; they do not
accumulate indefinitely. Simply opening the app, viewing or copying codes, and
changing themes does not create snapshots.

With similarly sized versions, the current vault plus five snapshots uses
roughly **six times the vault's size**. This is a version-count limit, not a
total-byte quota; older versions can be larger than the current vault.

Snapshots contain the old state, so a deleted account can still exist in an
encrypted backup until that snapshot is rotated out. Each snapshot requires
the master password belonging to that version.

Close the TUI before running these commands:

```sh
# List available snapshots, newest first
ratotp backups

# Restore the newest snapshot over the current vault
ratotp restore --replace

# Restore a particular snapshot
ratotp restore /path/to/snapshot.bin --replace
```

Omit `--replace` when recovering into a location where no vault exists.
Restoring verifies the source password and decrypts the snapshot before
changing the destination. The destination's previous contents are backed up
first, including when recovering a damaged vault. Restoring replaces the
account list; it does not merge accounts.

### Export and import

```sh
# Create an encrypted portable backup (prompts for the vault password)
ratotp export /path/to/backup/ratotp.bin

# On another device, import into the default vault location
ratotp import /path/to/backup/ratotp.bin

# Replace an existing vault, keeping its previous version as a snapshot
ratotp import /path/to/backup/ratotp.bin --replace

# Import directly into a custom location
ratotp --vault "$HOME/private/vault.bin" import /path/to/backup/ratotp.bin
```

Export never overwrites an existing file. Exports use the same master password
as the source vault and contain encrypted accounts, not appearance preferences.
Manual exports are separate from automatic snapshots: they are never rotated
or deleted by RatOTP, so manage their storage yourself.
Import/restore prompts for the **source backup's password**, which becomes the
destination's password. Passwords are entered without echo and are not passed
as command-line arguments.

Copy exported backups to another device or storage medium for protection
against disk loss. Local snapshots alone cannot protect against disk failure.
This is file-based portability, not live synchronization between running apps.

Run `ratotp --help` or `ratotp restore --help` for command details.

### Default storage

On Linux, data lives in:

```text
${XDG_DATA_HOME:-~/.local/share}/ratotp/
├── vault.bin          # Encrypted accounts
├── vault.bin.backups/ # Up to five encrypted previous versions
├── vault.lock         # Single-instance lock
├── theme              # Selected theme name, after choosing a theme
└── custom-theme.json  # Optional custom palette
```

On other platforms, the app uses the platform-specific local application data
directory provided by the `directories` crate.

You may also close RatOTP and copy `vault.bin` manually. You need the master
password associated with that copy to unlock it. Keep backup access permissions
private.

Theme files are unencrypted and contain only appearance preferences.
They are not needed to restore accounts.

### Upgrading from the previous name

RatOTP was previously called AuthTUI. Existing vaults remain readable.
If no vault exists in the new `ratotp` data directory, the app checks the
previous `authtui` data directory and uses that vault and its theme files.
For these installations, keep `custom-theme.json` alongside the existing vault.
On the next account save, the vault header is updated to the RatOTP format;
use RatOTP to open it thereafter.

To move to the new location on Linux, close both versions and rename
`~/.local/share/authtui` to `~/.local/share/ratotp` only if the destination does
not already exist (substitute `$XDG_DATA_HOME` when configured). Back up first.
If both directories contain vaults, RatOTP uses the new one.

Install the renamed binary with `cargo install --path . --locked`.
If you installed the previous binary through Cargo, remove it with
`cargo uninstall authtui`.

## Security model

| Component | Implementation |
| --- | --- |
| Key derivation | Argon2id: 64 MiB memory, 3 iterations, parallelism 1 |
| Salt | Random 16 bytes per vault |
| Encryption | XChaCha20-Poly1305 authenticated encryption |
| Nonce | Fresh random 24 bytes per save |
| Encrypted contents | Account labels and complete TOTP URIs |
| File header | Authenticated version, salt, and nonce |
| Persistence | Synced temporary file followed by atomic replacement |
| Unix permissions | Vault and snapshots created with `0600`; new directories with `0700` |
| Concurrent access | Process-held lock prevents multiple app instances |

Sensitive application-owned buffers are zeroized where practical.
Encryption protects the vault at rest; terminal rendering, clipboard services,
libraries, OS memory, and swap can retain copies. This does not protect against
malware, root access, screen capture, or memory inspection while unlocked.

Copied codes are cleared after 30 seconds, on lock, or on orderly exit, only if
the clipboard still contains the copied code. Clipboard managers may retain
history, and forced termination cannot perform cleanup.

RatOTP is an initial implementation, **not an independently audited security
product**.

## Troubleshooting

| Problem | What to check |
| --- | --- |
| `ratotp: command not found` | Add Cargo's binary directory to `PATH`; see Installation. |
| A service rejects a code | Check the system clock, secret, algorithm, digits, and period. |
| Clipboard unavailable | Use a local desktop session with a supported clipboard service. |
| Cannot lock vault | Close the other RatOTP instance using the same data directory. |
| UI asks for a larger terminal | Resize to at least 38 × 24. |
| Custom theme will not load | Check the file location, required fields, and hex colors; press F5 again. |
| Could not back up current vault | Check free space and permissions for the `.backups` directory; the save was cancelled. |
| Incorrect password or damaged vault | Check the password or restore a known-good backup. |

## Development

```sh
cargo run
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

Tests cover RFC 6238 vectors, encrypted vault round-trips, wrong passwords,
tampering detection, account lifecycle, auto-lock, secret masking, small-terminal
rendering, single-instance locking, snapshot retention, backup failures, and
verified imports, named-theme selection persistence, and custom-theme validation.

### Project structure

```text
src/
├── cli.rs    # Vault selection, backup listing, export, import, and restore
├── main.rs   # Application state, input handling, and terminal UI
├── otp.rs    # Secret parsing and TOTP generation
├── theme.rs  # Built-in palettes and custom-theme loading
└── vault.rs  # Key derivation, encryption, persistence, and file locking
```

## Contributing

Bug reports, accessibility improvements, theme refinements, and focused patches
are welcome.

- For UI issues, include your OS, terminal, dimensions, and reproduction steps.
- Use dummy accounts in screenshots and examples. Never include actual secrets,
  master passwords, or vault files in a public report.
- Keep changes focused and run formatting, Clippy, and tests before submitting.
- Explain changes to the vault format or cryptographic behavior explicitly.

## License

Released under the [MIT License](LICENSE). Copyright © 2026 Constantine.
