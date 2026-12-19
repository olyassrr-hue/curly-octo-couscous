# Relay

Relay is a Discord-style Matrix chat client for **Linux, Windows and iPhone**.
It uses [`matrix-sdk`](https://github.com/matrix-org/matrix-rust-sdk) for login, encrypted sync, storage, media and room timelines, and Tauri 2 for the desktop and iOS shells. You do not need a custom server, auth service or E2EE stack.

> **Status:** MVP. Text rooms, direct messages, spaces, sending, replies, edits, typing, read receipts, basic file uploads and inline media previews work through the shared core. Voice/video, screenshare, sticker packs, role builders, push notifications and store signing are out of scope for v1.

## Architecture

```text
.
├── Cargo.toml                 # Workspace: core + src-tauri
├── core/                      # relay-core: platform-neutral Matrix engine
│   └── src/
│       ├── lib.rs             # Public exports, size limits
│       ├── client.rs          # MatrixCore, login, restore, sync loop, events
│       ├── rooms.rs           # Room list, spaces, timeline opening, members
│       ├── actions.rs         # Send, edit, upload, typing, read receipts, media
│       ├── convert.rs         # matrix-sdk timeline items -> UI messages
│       ├── model.rs           # Serializable snapshots (rooms, messages, ...)
│       ├── events.rs          # Typed CoreEvent channel payloads
│       └── error.rs           # CoreError
├── src-tauri/                 # Tauri 2 shell (desktop + iOS WKWebView)
│   ├── src/lib.rs             # Tauri setup, event forwarding, mobile entry
│   ├── src/commands.rs        # Thin invoke handlers around relay-core
│   ├── tauri.conf.json        # Window, CSP, bundle and iOS settings
│   └── capabilities/          # Tauri v2 permissions (core events only)
├── src/                       # React + TypeScript responsive UI
│   └── components/            # Login, space rail, room list, chat, composer...
├── .github/workflows/
│   ├── desktop.yml            # ubuntu-latest + windows-latest checks
│   └── ios.yml                # macos-latest unsigned .xcarchive
├── app-icon.svg               # Source for generated app icons
└── README.md
```

### Separation that keeps iOS compiling

- `relay-core` contains **no OS path logic, no Tauri, no UI and no desktop-only crates**. The host passes a writable data directory to `MatrixCore::new(data_dir)`.
- The core depends on `matrix-sdk` 0.21 (persistent encrypted SQLite store, E2EE, sync) and `matrix-sdk-ui` 0.21 (the timeline API that moved out of `matrix-sdk` in 0.21). It uses `rustls` through the default feature set, so it does not need OpenSSL headers on iOS.
- `src-tauri` is compiled as `staticlib`, `cdylib` and `rlib`. `#[cfg_attr(mobile, tauri::mobile_entry_point)]` exposes the iOS entry point from the same `run()` used by desktop.
- Platform differences stay in Tauri config and CSS breakpoints. The iPhone UI is the same web app, shown through `WKWebView`.
- `matrix-sdk` and `matrix-sdk-ui` need Rust **1.96 or newer**.

### Core API and events

The Tauri commands in `src-tauri/src/commands.rs` are thin wrappers:

| Command | Purpose |
| --- | --- |
| `bootstrap` | Restore a saved session at startup, if present |
| `login` / `logout` | Password login, encrypted store + session file, sign out and cleanup |
| `open_room` | Return timeline + members, start timeline and typing subscriptions |
| `load_older` | Paginate older history (40 events per call) |
| `send_message` | Send markdown text; optional reply event id |
| `edit_message` | Edit one of your own messages with `m.replace` |
| `send_typing` | Send typing notice `true` / `false` |
| `send_attachment` | Upload a file (base64 IPC; 10 MB limit) |
| `mark_room_read` | Send a read receipt for the latest event |
| `get_media` | Download/decrypt an attachment and return a data URL |

The core pushes typed events on the `core://event` Tauri channel:

- `sessionChanged`, `syncState`, `roomsUpdated`
- `timelineUpdated { roomId, messages }`
- `typing { roomId, users }`
- `error { message }`

`Path`/database setup is in `client.rs`; rooms and timelines are in `rooms.rs`; all write actions are in `actions.rs`. The UI never holds an access token.

### UI layout

- **Desktop (821 px and wider):** four panes — space rail, collapsible room list, grouped message stream with composer, and collapsible member sidebar. The room list and member sidebar can each be toggled from the header. At 821–1180 px the side panes get narrower to keep the chat readable.
- **iPhone (820 px and narrower):** the chat fills the screen. A bottom tab bar switches the chat, spaces, rooms and people. Spaces, rooms and members open as off-canvas drawers with a backdrop. The composer sits above the bottom safe area; inputs use 16 px text to stop iOS zoom.
- **Messages:** date dividers, consecutive-message grouping, hover actions on desktop (always visible on touch), replies, in-place edits, `(edited)` tags, send states for local echoes, reactions to edits via the timeline, safe markdown (bold, italic, strike, inline/fenced code, quotes, http links), emoji picker and formatting buttons.
- **Attachments:** images auto-load inline and open in a lightbox; audio/video load on demand; files show a download card. Encrypted media is decrypted by the core before it reaches the UI.
- **Login:** homeserver URL (default `https://matrix.org`), username and password; session restore on next launch.

## Requirements

- Rust 1.96+ with `cargo` (install from <https://rustup.rs>)
- Node.js 20+ and npm
- **Linux:** WebKitGTK 4.1 and GTK 3 development packages, plus the usual Tauri tools. On Ubuntu 24.04:
  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
    librsvg2-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev libxdo-dev \
    libssl-dev build-essential curl wget file pkg-config
  ```
- **Windows:** Microsoft C++ Build Tools with "Desktop development with C++" and Microsoft Edge WebView2 Evergreen Runtime. WebView2 ships with Windows 10 (1803+) and Windows 11; older systems need the Evergreen Bootstrapper from Microsoft. MSI installers also need the optional VBSCRIPT Windows feature (not needed for `--no-bundle` or NSIS).
- **iOS:** macOS with Xcode, `xcodegen`, CocoaPods (only needed if pods are added), and the `aarch64-apple-ios` Rust target. CI installs the target for you.

## Run and build

```bash
npm install
npm run tauri -- dev          # desktop dev server + Tauri window
npm run tauri -- build        # desktop bundles for the current OS
npm run typecheck             # TypeScript check
npm run build                 # frontend production build
cargo test -p relay-core      # core unit tests
cargo check -p relay-app      # compile the Tauri shell without linking bundles
```

For a quick CI-style desktop compile without installers:

```bash
npm run build
npm run tauri -- build --no-bundle
```

The default data directory is Tauri's app-data directory (`app.path().app_data_dir()`) with identifier `dev.relay.chat`:

- **Linux:** `~/.local/share/dev.relay.chat/`
- **Windows:** `%APPDATA%\dev.relay.chat\`
- **iOS:** the app's sandbox `Library/Application Support/dev.relay.chat/`

It contains `session.json` (access token, device id, homeserver), `stores/<id>/` (SQLite state, crypto and media cache) and no password. On Unix `session.json` is written with mode `0600`. The SQLite store uses a passphrase compiled into the app, which protects the file at rest but is **not** a hardware-backed secret; move the token/key to the platform keychain before a production release.

## GitHub Actions

| Workflow | Runner | Trigger | What it does |
| --- | --- | --- | --- |
| `desktop.yml` | `ubuntu-latest`, `windows-latest` | Push/PR touching app files, or manual dispatch | Installs Linux Tauri deps, Node 22, Rust stable; runs `npm ci`, typecheck, frontend build, `cargo fmt --check`, `cargo test -p relay-core`, then `tauri build --no-bundle` |
| `ios.yml` | `macos-latest` | Manual dispatch, or push to `main` touching iOS inputs (no PR trigger by default) | Installs Node 22, Rust stable + `aarch64-apple-ios`, ensures `xcodegen`, runs `npm ci`, `npm run build`, `tauri ios init --ci --skip-targets-install`, then `xcodebuild archive` with signing disabled and uploads the `.xcarchive` and `Relay-unsigned.ipa` artifacts |

The iOS job deliberately avoids `tauri ios build` and `-exportArchive`, because both expect signing identities. It runs `xcodebuild archive` directly:

```bash
xcodebuild archive \
  -project src-tauri/gen/apple/Relay.xcodeproj \
  -scheme Relay_iOS \
  -configuration Release \
  -sdk iphoneos \
  -destination 'generic/platform=iOS' \
  -archivePath "$RUNNER_TEMP/Relay.xcarchive" \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGNING_ALLOWED=NO \
  CODE_SIGN_IDENTITY="" \
  DEVELOPMENT_TEAM=""
```

The generated Xcode project's **Build Rust Code** phase compiles `relay-app` for `aarch64-apple-ios`, links the Rust core and embeds the frontend. `ios.yml` then wraps `Relay.app` in `Payload/` and uploads two artifacts for 7 days: `Relay-ios-unsigned-ipa` (a ready-to-sign `.ipa`) and `Relay-ios-unsigned-xcarchive` (the raw archive). It also uploads the Xcode log if archiving fails.

### Notes on the iOS workflow

- `tauri ios init --ci` needs `xcodegen`; the workflow installs it with Homebrew only when missing.
- `--skip-targets-install` prevents the Tauri CLI from installing simulator targets; the workflow already installed `aarch64-apple-ios` with `dtolnay/rust-toolchain`.
- The workflow prepends `$HOME/.cargo/bin`, `/opt/homebrew/bin` and `/usr/local/bin` to `PATH` before calling `xcodebuild`, because the nested build phase invokes `npm` and `cargo`.
- A push that changes only docs does not trigger the macOS job. Pull-request runs are intentionally disabled to save minutes; uncomment the `pull_request` block in `ios.yml` if you want them.
- The archive is **unsigned**. It is not installable as-is and is not suitable for the App Store or TestFlight.

## Post-build: get the `.ipa` and install it with KSign

The workflow already makes the unsigned `.ipa`. Download the `Relay-ios-unsigned-ipa` artifact from the workflow run, unzip it, and go to step 4. If you downloaded only `Relay-ios-unsigned-xcarchive`, make the `.ipa` yourself with steps 1–3.

1. Download `Relay-ios-unsigned-xcarchive` from the workflow run and unzip it. On macOS you can also use `ditto -x -k Relay-ios-unsigned-xcarchive.zip .`.
2. Confirm the app exists:

   ```bash
   APP="Relay.xcarchive/Products/Applications/Relay.app"
   test -d "$APP" && test -f "$APP/Relay"
   ```

   If the archive was saved under another name, use that `.xcarchive` path. The app bundle is always `Relay.app`.
3. Wrap it in an `.ipa` (an `.ipa` is just a zip with a top-level `Payload/` folder):

   ```bash
   rm -rf Payload Relay-unsigned.ipa
   mkdir Payload
   cp -R "$APP" Payload/
   zip -qry Relay-unsigned.ipa Payload
   unzip -l Relay-unsigned.ipa | head
   ```

   The first entries should be `Payload/Relay.app/...`.
4. Move `Relay-unsigned.ipa` to the iPhone (AirDrop, Files/iCloud Drive, or a local file server). The build is arm64 only, so it runs on physical iPhones, not in the Simulator.
5. Open **KSign** on the iPhone, import `Relay-unsigned.ipa`, and sign it with your Apple ID or a certificate + `.mobileprovision` profile. The bundle identifier is `dev.relay.chat`. If KSign reports a bundle-id conflict with your free Apple ID, let KSign change the bundle id while signing.
6. Install the signed app from KSign. If iOS blocks launch, trust the developer profile under **Settings → General → VPN & Device Management**.
7. Free Apple ID signatures expire after 7 days and must be re-signed. Use a paid developer certificate for longer-lived local installs.

Do **not** use `xcodebuild -exportArchive` on this artifact: export requires a signing identity and provisioning profile. KSign signs the app on-device instead.

## MVP limits and behavior notes

- **One account per install.** `session.json` and one store are kept; signing out removes both and returns to login.
- **Initial sync timeout is 12 seconds.** If the homeserver is slow or offline, login/restore still succeeds when possible and the background loop retries every few seconds. The header shows "Reconnecting…" and the room list can come from the local cache.
- **Timeline history:** opening a room loads the recent timeline from the SDK; "Load older messages" paginates 40 events at a time. Very large rooms may take a moment on first open.
- **Spaces:** Matrix spaces (`m.space`) appear in the rail. A space lists rooms whose `m.space.parent` / `m.space.child` relationship the SDK can verify. Rooms not listed under a space remain available under **Home**. Relay does not create, join or manage spaces yet.
- **Uploads:** one file per message, maximum 10 MB, sent with the SDK's attachment API so encrypted rooms encrypt the file. Captions and replies on attachments are not exposed in v1.
- **Media previews:** the core decrypts/downloads media and returns a data URL. `get_media` refuses files above 25 MB. Files with no MIME information fall back to a generic data type and may not preview inline, but still download.
- **Edits and replies** need a server event id. Messages that are still sending or failed do not show edit/reply actions.
- **Typing and read receipts:** typing is sent at most once per 4 seconds of activity and cleared on send/room change. A room is marked read 300 ms after it opens or receives a new message while active.
- **No push notifications, voice, video, screenshare, stickers, role editors or custom themes.** Those are intentionally outside the MVP.
- **No avatar downloads:** avatars are colored initials generated locally. The room list still records avatar URLs for a future release.

## Troubleshooting

- **`cargo check -p relay-app` fails with missing `webkit2gtk-4.1` or `gtk+-3.0`:** install the Linux packages above. Do not substitute `libwebkit2gtk-4.0-dev`; Tauri 2 uses WebKitGTK 4.1.
- **Login fails with a URL error:** enter a full homeserver URL including `https://`, for example `https://matrix.org`. A bare server name is not accepted by the login form.
- **Encrypted history does not decrypt after a fresh install:** Matrix device keys live in the local SQLite store. If the store or `session.json` is deleted, a new device is created and old encrypted history needs key backup or verification from another session. Key backup UI is not part of v1.
- **iOS archive fails in "Build Rust Code":** confirm `aarch64-apple-ios` is installed, `xcodegen` is available, and the archive command exports the Rust/Homebrew paths as shown in `ios.yml`.
- **KSign rejects the `.ipa`:** check that the zip has `Payload/Relay.app/...` paths and no extra top-level folder. Rebuild the zip from inside the folder that contains `Payload`.
