# Relay

Relay is a Discord-style chat app for **Linux, Windows, iPhone and Android** that
talks to a server **you host yourself**. There is no Matrix, no third-party
account and no cloud: the apps connect to [`relay-server`](server/README.md), a
single small program with one SQLite file.

> **Status:** MVP. Spaces, rooms, direct messages, replies, edits, deletes,
> typing indicators, unread counters, **voice memos, photos, videos and files**
> work. Voice/video calls, push notifications and end-to-end encryption do not
> exist yet. Messages are protected by HTTPS in transit but stored unencrypted
> on your server.

## Quick start

1. **Run a server** (needs a domain name for HTTPS): see [`server/README.md`](server/README.md).
   ```sh
   cd server && cp .env.example .env   # set RELAY_DOMAIN
   docker compose up -d && docker compose logs relay   # prints the invite code
   ```
2. **Install the app** from a build below.
3. Type your server address (`chat.example.com`), choose **Create an account**, enter the invite code.

## What is in this repository

```text
.
├── proto/        # relay-proto: JSON wire types shared by server and apps
├── server/       # relay-server: axum + SQLite chat server (own Cargo workspace)
├── core/         # relay-core: the client engine (HTTP + live event stream)
├── src-tauri/    # Tauri 2 shell for desktop, iOS and Android
├── src/          # React + TypeScript UI (one codebase for every platform)
└── .github/workflows/   # builds: server, desktop, ios, android
```

- `relay-core` has no UI, no OS-path logic and no desktop-only crates; the host
  passes a data directory. It exposes the same commands the UI calls
  (`login`, `sign_up`, `open_room`, `send_message`, `send_attachment`, `create_room`, …)
  and pushes events (`roomsUpdated`, `timelineUpdated`, `typing`, `syncState`,
  `sessionChanged`) on the `core://event` channel.
- Live updates use server-sent events over the same HTTPS client as everything
  else, so TLS behaves identically on every platform. On Android the app trusts
  a bundled copy of the public CA roots (the OS store needs Java glue that a
  Tauri app does not set up).
- The session token lives in `session.json` in the app data directory
  (mode `0600` on Unix); the password is never stored.

### Using the app

- **Voice memo:** tap the microphone, speak (up to 5 minutes), tap **Send**
  (or **Cancel**). It arrives as an audio message that plays inline.
- **Photos and videos:** tap the picture button and pick one or several. Images
  show inline and open full screen; videos load when you tap them. Limit: 25 MB
  per file (change it on the server with `RELAY_MAX_UPLOAD_MB`).
- **Files:** the paperclip sends any file.
- **New room / space / message / browse public rooms:** the **+** buttons.

## Build

```bash
npm install
npm run tauri -- dev                  # desktop development window
npm run tauri -- build                # desktop installers for this OS
npm run typecheck && npm run build    # frontend only
cargo test -p relay-core              # unit tests (the end-to-end test needs a server, see server/README.md)
```

Requirements: Rust (stable), Node.js 20+. Linux also needs the WebKitGTK 4.1
and GTK 3 development packages (`libwebkit2gtk-4.1-dev libgtk-3-dev
libayatana-appindicator3-dev librsvg2-dev libsoup-3.0-dev
libjavascriptcoregtk-4.1-dev libxdo-dev libssl-dev build-essential`).

## GitHub Actions

| Workflow | Runner | What you get |
| --- | --- | --- |
| `server.yml` | ubuntu, windows | Tests the server and the client core against it; `relay-server` binaries for Linux and Windows |
| `desktop.yml` | ubuntu, windows | Typecheck, format check, unit tests, no-installer build (runs on push) |
| `desktop-bundle.yml` | ubuntu, windows | Windows setup `.exe`, Linux AppImage and `.deb` |
| `android.yml` | ubuntu | `Relay-android-arm64.apk`, signed and installable |
| `ios.yml` | macos | Unsigned `Relay-unsigned.ipa` and `.xcarchive` |

All of them are started from the **Actions** tab (**Run workflow**), and the
files appear under **Artifacts** on the finished run.

### Android

Download `Relay-android` from the run, unzip, copy `Relay-android-arm64.apk` to
the phone and open it (allow "install unknown apps" for your browser or file
manager when asked). Android asks for microphone access the first time you
record a voice memo.

By default the APK is signed with a throw-away key made during the build, so
you must uninstall the previous Relay before installing a newer build. To make
builds install as updates, create a keystore once and add two repository
secrets: `ANDROID_KEYSTORE_BASE64` (`base64 -w0 relay.jks`) and
`ANDROID_KEYSTORE_PASSWORD`.

### iPhone

`ios.yml` produces an **unsigned** `Relay-unsigned.ipa` (arm64, real iPhones
only). Sign and install it on the device with KSign, Sideloadly or AltStore
using your Apple ID or a certificate and provisioning profile. The bundle id is
`dev.relay.chat`; if your free Apple ID reports a conflict, let the signing
tool change it. Free Apple ID signatures last 7 days. Do not run
`xcodebuild -exportArchive` on this build; it needs a signing identity.

## Limits

- One account per install; signing out removes the saved session.
- 25 MB per file by default. Files travel through the app as base64, so very
  large videos are slow on older phones.
- No push notifications: messages arrive while the app is open and are loaded
  when you return to it.
- Linux builds may not be able to use the microphone until the desktop webview
  grants it; voice memos are the best-tested on Android and Windows.
- `server/` is meant for friends, family or a small community on one machine.

## Troubleshooting

- **"That address does not look like a Relay server":** the address must be the
  server itself (for example `chat.example.com`), reachable over HTTPS, not a
  web page or a Matrix server.
- **"Could not reach the server":** check DNS, the certificate, and that ports
  80 and 443 are open. For testing on a LAN you can type `http://192.168.1.20:8080`.
- **Signed out unexpectedly:** the server revoked or lost the session (for
  example its database was reset). Sign in again.
- **Microphone blocked:** allow the microphone for Relay in the system settings.
