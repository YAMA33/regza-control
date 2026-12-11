# regza_control

**English** | [日本語](README.ja.md)

![regza-control - Smart TV Control](docs/images/top_image.jpeg)

A single-binary Rust tool with both a CLI and a built-in Web GUI for pairing with REGZA TVs (HTTPS / port 4430 with HTTP Digest authentication), sending remote control keys, and querying device APIs. Ideal for remotely controlling your REGZA TV from a PC—such as when using a REGZA TV as a PC monitor.

## Prerequisites

- **Network**: To use this tool reliably, it is recommended to operate your REGZA TV with a **static IP address** (e.g., via DHCP reservation on your router) or in an environment where **hostname resolution** (such as mDNS `.local` or local DNS) is available, because the target host is saved in `regza_creds.yaml` during pairing.
- **Only required when building from source**:
  - **Rust** (`cargo` / `rustc`): [rustup.rs](https://rustup.rs/)
  - **Windows**: Visual Studio Build Tools (C++ build tools)
  - **Linux**: `pkg-config` and OpenSSL development headers
    ```bash
    # Ubuntu / Debian
    sudo apt install pkg-config libssl-dev
    ```

> **Note**: This tool has only been tested on Windows; operation on non-Windows environments (such as Linux and macOS) has not been verified.

## Install & Build

### Using Prebuilt Binaries (No Build Required)

Prebuilt binaries for each OS are available on [GitHub Releases (Latest)](https://github.com/YAMA33/regza-control/releases/latest). Using a prebuilt binary lets you skip setting up Rust and building from source.

- **Available platforms**: Windows (`x86_64`), macOS (`Apple Silicon / arm64`, `Intel / x86_64`), Linux (`x86_64`, `ARM64`)

Each archive bundles the executable (`regza_control` / `regza_control.exe`) together with `regza_config.yaml`, so you can simply extract it to any folder and run it right away.

### Building from Source

Use `cargo` on Windows, Linux, and macOS.

```bash
# Release build (target/release/regza_control or target/release/regza_control.exe)
cargo build --release

# Run unit tests
cargo test

# Install to ~/.cargo/bin
cargo install --path .
```

> **Note**: `cargo install --path .` installs only the binary. When running from another directory, place `regza_config.yaml` in your working directory or next to the executable, or specify its path with `--config <PATH>`.

## Usage

### 1. Pair with Your TV

Specify the TV's IP address or hostname with `--host`.

```bash
# Using an IP address
regza_control pair --host 192.168.1.10

# Using a hostname
regza_control pair --host regza.local
```

Enter the 4-digit PIN displayed on the TV screen. Once paired, credentials are saved to `regza_creds.yaml`.

> If `--host` is omitted, it is read from the `REGZA_HOST` / `REGZA_IP` environment variable or prompted interactively.

#### `pair` Command Options

| Option | Description | Default |
| :--- | :--- | :--- |
| `-t, --target <NAME>` | Target name to register (e.g. `living`, `bedroom`) | `REGZA_TARGET` env var, or interactive prompt (blank for `default`) |
| `--default` | Set the newly paired target as the default target | Automatically set on first target |
| `--host <HOST>` | TV IP address or hostname | `REGZA_HOST` / `REGZA_IP` env var, or interactive prompt |
| `--port <PORT>` | TV HTTPS API port number | `4430` (or `REGZA_PORT` env var) |
| `--user-id <USER_ID>` | Pairing user ID (**hyphen-separated MAC address format**, e.g. `AA-BB-CC-DD-EE-01`) | `REGZA_USER_ID` env var, or interactive prompt (blank to generate randomly) |
| `-c, --creds <PATH>` | Output path for credentials | `regza_creds.yaml` |
| `-h, --help` | Show help for the `pair` subcommand | — |

Example with all options:

```bash
regza_control pair -t living --default --host 192.168.1.10 --port 4430 --user-id AA-BB-CC-DD-EE-01 -c regza_creds.yaml
```

### 2. Remote Control & API Queries

```bash
# Send a key by name (defined in key_map in regza_config.yaml)
regza_control power
regza_control vol_up
regza_control mute
regza_control display

# Switch HDMI input (1-4)
regza_control hdmi 1

# Send a raw IR key code
regza_control raw 40BF0F

# Fetch supported APIs and playback status
regza_control support
regza_control status

# Send a GET request to an arbitrary v2 API path
regza_control get /v2/remote/support

# Show help and available keys (no arguments)
regza_control
```

### 3. Managing & Switching Between Multiple REGZA TVs

Credentials for multiple REGZA TVs are stored together in a single `regza_creds.yaml` file under named targets. Assign a target name with `-t` (or `--target`) during pairing, and switch targets with `-t` (or the `REGZA_TARGET` environment variable).

```bash
# Pair multiple TVs into regza_creds.yaml under target names
regza_control pair -t living --host 192.168.1.10
regza_control pair -t bedroom --host 192.168.1.11

# Switch target TVs using -t (uses default target when omitted)
regza_control power
regza_control -t living power
regza_control -t bedroom vol_up

# List registered targets (* marks the default)
regza_control target list

# Show or switch the default target
regza_control target default
regza_control target default bedroom

# Remove a target
regza_control target remove bedroom
```

#### `target` Subcommands

| Command | Aliases | Description |
| :--- | :--- | :--- |
| `regza_control target list` | `ls` (or omit) | List registered targets |
| `regza_control target default [<NAME>]` | `use` | Show or switch the default target |
| `regza_control target remove <NAME>` | `rm`, `delete` | Remove a target from the credentials file |

### 4. Built-in Web GUI Remote

HTML/CSS/JS assets are embedded directly into the binary, providing a physical-remote-inspired browser UI with multi-TV switching, GUI pairing, and Japanese/English language switching (saved in the browser's `localStorage`) without external files. Keys added to or removed from `regza_config.yaml` are dynamically reflected in the UI (click **↻ Reload** to refresh without restarting).

![REGZA Web Remote (English UI)](docs/images/webui_en.png)

```bash
# Start the Web GUI locally and open it in the default browser
regza_control webui --open

# Specify a custom port
regza_control webui --port 8080

# Allow access from smartphones/tablets on the same LAN
regza_control webui --bind 0.0.0.0 --port 8080

# Set the default Web UI language (auto / ja / en)
regza_control webui --lang en
```

#### `webui` Options

| Option | Description | Default |
| :--- | :--- | :--- |
| `--bind <ADDR>` | Bind address (use `0.0.0.0` for LAN access) | `127.0.0.1` |
| `-p, --port <PORT>` | Listen port | `8080` |
| `--open` | Automatically open the Web UI in the default browser | Disabled |
| `--lang <LANG>` | Default Web UI language (`auto`, `ja`, `en`). Overridden by browser selector (saved in `localStorage`) or `?lang=` query parameter | `auto` |
| `--web-dir <DIR>` | Serve custom HTML/CSS/JS assets from an external directory | Embedded assets |

### Common Options

| Option | Description | Default |
| :--- | :--- | :--- |
| `-t, --target <NAME>` | Target TV name in the credentials file (or `REGZA_TARGET` env var) | `default` in `regza_creds.yaml` |
| `-c, --creds <PATH>` | Path to the credentials file | `regza_creds.yaml` |
| `--config <PATH>` | Path to the key map configuration file | `regza_config.yaml` |
| `-h, --help` | Show help | — |
| `-V, --version` | Show version | — |

> When `-c` / `--config` is omitted, the tool searches in order: current working directory → directory containing the executable.

## Remote Control Key Codes

Mapping of command names and remote control codes defined in `regza_config.yaml`. Send them via `regza_control <command>` or `regza_control raw <code>` (some codes may not be supported depending on the TV model). Verified on a 2025 REGZA model.

### Power & Timer

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `power` | `40BF12` | Power (Toggle) | Toggle power ON / OFF |
| `power_on` | `40BF7E` | Power ON (Discrete) | Power ON only (requires standby setting) |
| `power_off` | `40BF7F` | Power OFF (Discrete) | Power OFF only |

### Input & Broadcast

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `input` | `40BF0F` | Input | Open input menu / switch input |
| `hdmi1` | `40BE37` | HDMI 1 (Direct) | Also available via `regza_control hdmi 1` |
| `hdmi2` | `40BE38` | HDMI 2 (Direct) | Also available via `regza_control hdmi 2` |
| `hdmi3` | `40BE39` | HDMI 3 (Direct) | Also available via `regza_control hdmi 3` |
| `hdmi4` | `40BE3A` | HDMI 4 (Direct) | Also available via `regza_control hdmi 4` |
| `dttv` | `40BF7A` | Terrestrial Digital | Ground digital broadcast (地デジ) |
| `bs` | `40BF7C` | BS | BS digital broadcast |
| `cs` | `40BF7D` | CS | CS digital broadcast |
| `bs4k` | `40BE7C` | BS 4K | BS 4K broadcast |
| `bscs` | `40BE7D` | BS/CS | BS/CS broadcast |
| `ch_no` | `40BF60` | Channel Number | Direct channel number entry |
| `ch_switch` | `40BF33` | Channel Switch | |

### Basic Controls, Volume & Channels

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `vol_up` | `40BF1A` | Volume Up | Increase volume |
| `vol_up_alt` | `40BF22` | Volume Up (Alt) | Increase volume (alternate code) |
| `vol_down` | `40BF1E` | Volume Down | Decrease volume |
| `mute` | `40BF10` | Mute | Mute audio |
| `audio` | `40BF13` | Audio Switch | Bilingual / stereo audio switch |
| `clear_audio` | `40BE46` | Clear Audio | Clear voice / audio mode |
| `ch_up` | `40BF1B` | Channel Up | Next channel |
| `ch_down` | `40BF1F` | Channel Down | Previous channel |

### Navigation

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `up` | `40BF3E` | Up | Cursor up |
| `down` | `40BF3F` | Down | Cursor down |
| `left` | `40BF5F` | Left | Cursor left |
| `right` | `40BF5B` | Right | Cursor right |
| `ok` | `40BF3D` | OK / Enter | Confirm / select |
| `back` | `40BF3B` | Back | Return to previous screen |
| `exit` | `40BF3C` | Exit | Close menu / overlay |

### Number Keys (1–12)

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `1` | `40BF01` | 1 | Channel / number 1 |
| `2` | `40BF02` | 2 | Channel / number 2 |
| `3` | `40BF03` | 3 | Channel / number 3 |
| `4` | `40BF04` | 4 | Channel / number 4 |
| `5` | `40BF05` | 5 | Channel / number 5 |
| `6` | `40BF06` | 6 | Channel / number 6 |
| `7` | `40BF07` | 7 | Channel / number 7 |
| `8` | `40BF08` | 8 | Channel / number 8 |
| `9` | `40BF09` | 9 | Channel / number 9 |
| `10` | `40BF0A` | 10 | Channel / number 10 |
| `11` | `40BF0B` | 11 | Channel / number 11 |
| `12` | `40BF0C` | 12 | Channel / number 12 |

### Menu, Display, Program Guide & Color Buttons

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `display` | `40BF1C` | Display | Show program info / OSD |
| `guide` | `40BF6E` | Program Guide | Electronic Program Guide (EPG) |
| `timeshift` | `40BE35` | Time-Shift Guide | Past program guide (過去番組表) |
| `marugoto_ch` | `40BF26` | Marugoto ch | Whole-channel recording (まるごとch) |
| `program_guide` | `40BE64` | Program Guide (Alt) | |
| `prg_desc` | `40BF71` | Program Description | Show detailed program info |
| `settings` | `40BFD0` | Settings Menu | Open settings menu |
| `home` | `40BFC4` | Home | Home screen |
| `home_alt` | `40BFC5` | Home (Alt) | Home screen (alternate code) |
| `config` | `40BF27` | Quick Settings | Operation / settings menu |
| `multi_screen` | `40BF29` | Multi-Screen | Split / 2-screen display |
| `voice` | `40BE45` | Voice | Open REGZA AI Voice settings |
| `d_data` | `43BC14` | Data Broadcast | d-data broadcast (dデータ) |
| `subtitle` | `43BC52` | Subtitles | Toggle subtitles |
| `my_choice` | `40BE71` | My.Choice | |
| `blue` | `40BF73` | Blue | Color button (Blue) |
| `red` | `40BF74` | Red | Color button (Red) |
| `green` | `40BF75` | Green | Color button (Green) |
| `yellow` | `40BF76` | Yellow | Color button (Yellow) |

### Recording & Playback

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `rec` | `40BF86` | Record | Start recording |
| `rec_list` | `40BE28` | Recording List | Show recorded programs |
| `play` | `40BE2D` | Play | Start playback |
| `pause` | `40BF50` | Pause / Still | Pause / still image |
| `stop` | `40BE2B` | Stop | Stop playback / recording |
| `rew` | `40BE2C` | Rewind | Fast rewind |
| `ff` | `40BE2E` | Fast Forward | Fast forward |
| `right2` | `40BE22` | Skip Forward (30s) | Skip forward 30 seconds |
| `left2` | `40BE23` | Skip Back (10s) | Skip back 10 seconds |
| `next_chapter` | `40BE26` | Next Chapter | Chapter forward / skip |
| `prev_chapter` | `40BE27` | Previous Chapter | Chapter back / skip |
| `up2` | `40BE20` | Page Up | Page up / fast cursor up |
| `down2` | `40BE21` | Page Down | Page down / fast cursor down |
| `jump_start` | `40BE47` | Jump to Start | |
| `zanmai` | `40BE4C` | Zanmai | Zanmai Smart Access (ざんまいスマートアクセス) |
| `zanmai_alt` | `40BE34` | Zanmai (Alt) | Zanmai Smart Access (alternate code) |
| `scene_list` | `40BE4D` | Scene List / Cast | Scene search |

### Streaming Services & Apps

| Command | Code | Function | Notes |
| :--- | :--- | :--- | :--- |
| `wowow` | `40BF93` | WOWOW On Demand | |
| `nhk_one` | `40BF94` | NHK ONE | |
| `tver` | `40BF95` | TVer | |
| `disney_plus` | `40BF96` | Disney+ | |
| `net_vision` | `40BF97` | Net-VISION | |
| `hulu` | `40BF98` | hulu | |
| `u_next` | `40BF99` | U-NEXT | |
| `dazn` | `40BF9A` | DAZN | |
| `netflix` | `40BF9D` | Netflix | |
| `fod` | `40BF9E` | FOD | |
| `youtube` | `40BF2F` | YouTube | |
| `abema` | `40BFD7` | ABEMA | |
| `amazon_video` | `40BFDE` | Amazon Video | |

## Communication Protocol

For details on the HTTPS transport (port `4430`), pairing cryptography (PBKDF2-HMAC-SHA1 / AES-128-CBC), HTTP Digest authentication flow, and API endpoints, see [Communication Protocol Specification (docs/protocol.md)](docs/protocol.md).

## Project Structure

- `src/` — Rust source code
- `web/` — Built-in Web GUI assets (`index.html`, `style.css`, `app.js`, `locales/`)
- `docs/` — Communication protocol documentation (`protocol.md` / `protocol.ja.md`) and README images (`images/`)
- `regza_config.yaml` — Remote control key name and code mappings
- `regza_creds.yaml` — Credentials generated during pairing (ignored by `.gitignore`)

## License

MIT License — see [LICENSE](LICENSE) for details.
