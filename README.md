# Relay

Relay is a Discord-style chat app. On iPhone it is a **native SwiftUI app** that calls a
standalone Rust core through a small C ABI. There is no webview, no HTML/JS/CSS on iOS, no
`matrix-sdk` and no Matrix dependency.

> **Status:** the iOS UI, core protocol, local cache and call state model are in place.
> Audio/video media transport (WebRTC) and CallKit are prepared but not wired yet.

## Layout

```text
.
├── core/                        # relay-core: standalone engine (Rust)
│   ├── Cargo.toml               # staticlib + rlib, no Tauri, no matrix-sdk
│   └── src/
│       ├── lib.rs               # Public types, limits, protocol version
│       ├── client.rs            # Core, session, socket loop, rooms, optimistic sends
│       ├── protocol.rs          # REST/JSON client + WebSocket frames
│       ├── store.rs             # SQLite cache (rooms, messages, members, calls)
│       ├── calls.rs             # Call state machine + signaling
│       ├── model.rs             # Serialized snapshots (rooms, messages, calls)
│       ├── events.rs            # Typed CoreEvent payloads
│       ├── error.rs             # CoreError
│       └── ffi.rs               # C ABI used by Swift
├── ios/                         # Native SwiftUI app
│   ├── project.yml              # XcodeGen project definition (scheme: Relay)
│   ├── Relay/
│   │   ├── RelayApp.swift       # @main
│   │   ├── Theme.swift          # Dark palette, avatar, icon button
│   │   ├── Relay-Bridging-Header.h
│   │   ├── Info.plist           # Mic/camera usage strings, dark UI
│   │   ├── Core/                # Models, C bridge, AppState
│   │   ├── FFI/                 # relay_core.h + module.modulemap
│   │   └── Views/               # Root tabs, rooms, chat, composer, call bar, ...
│   └── Frameworks/              # Built librelay_core.a / RelayCore.xcframework (git-ignored)
├── src-tauri/                   # Optional desktop shell (Tauri), same core
├── src/                         # Desktop web UI (not used on iOS)
└── .github/workflows/ios.yml    # Unsigned arm64 archive for KSign
```

## Core

`relay_core::Core` is the only stateful type. It is cheap to clone and does all work off the
UI thread.

- **Session store:** `session.json` (mode 0600 on unix) holds the server address, token,
  user id and device id. There is no password login and no auth service: the app collects a
  server URL and an access token.
- **Local cache:** `relay-cache.sqlite` (bundled SQLite) stores rooms, members, messages and
  the active call, so the room list and the last open room render before the network.
- **Transport:** REST for actions (`POST /v1/rooms`, `POST /v1/rooms/{id}/messages`, ...) and
  a WebSocket at `GET /v1/stream` for pushes. The socket reconnects with backoff.
- **Optimistic echo:** `send_message` writes a local row with `id = local:<clientMsgId>` and
  `sendState = sending`, emits it, then posts. On success the row is reconciled in place by
  `clientMsgId` and becomes `sent`. On failure it becomes `failed`; `retry_message` resends.
- **Calls:** `CallState` covers direction (incoming/outgoing), phase
  (ringing/connecting/active/ended), mute and video. `CallSignal` frames
  (`invite`, `accept`, `reject`, `hangup`, `offer`, `answer`, `ice_candidate`, `renegotiate`)
  are ready for WebRTC/CallKit.

### Server protocol (v1)

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/v1/me` | Profile for the token (`userId`, `displayName`) |
| GET | `/v1/rooms` | Joined rooms |
| POST | `/v1/rooms` | Create (name, topic, visibility, inviteCode, isSpace) |
| POST | `/v1/rooms/join` | Join with a code |
| GET | `/v1/rooms/{id}/messages?limit=&before=` | History, newest first |
| POST | `/v1/rooms/{id}/messages` | Send (`clientMsgId`, `body`, `replyTo`, `timestamp`) |
| POST | `/v1/rooms/{id}/typing` | Typing notice |
| GET | `/v1/rooms/{id}/members` | Members |
| WS | `/v1/stream?token=` | Frames below |

Responses may be the bare payload or wrapped in `{ "data": ... }`. Errors use
`{ "error": "..." }`.

Incoming WebSocket frames (tagged by `type`): `ready`, `message_new`, `message_ack`,
`room_updated`, `typing`, `call_signal`, `call_state`, `error`, `pong`.

### C ABI

`core/src/ffi.rs` exports:

```c
RelayCore *relay_core_new(const char *data_dir, char **error_out);
void relay_core_free(RelayCore *core);
void relay_core_set_event_callback(RelayCore *core, RelayEventCallback cb, void *ctx);
char *relay_core_call(RelayCore *core, const char *method, const char *args_json);
void relay_string_free(char *value);
const char *relay_core_version(void);
```

`relay_core_call` blocks and returns `{"ok":true,"data":...}` or `{"ok":false,"error":"..."}`.
Methods: `bootstrap`, `configure`, `session`, `signIn`, `signOut`, `connect`, `rooms`,
`refreshRooms`, `createRoom`, `joinRoom`, `openRoom`, `loadOlder`, `members`, `sendMessage`,
`retryMessage`, `sendTyping`, `callState`, `startCall`, `callAction`, `sendCallSignal`,
`sendWebrtcSignal`, `protocolVersion`.

## iOS app

- **Tabs:** Spaces, Rooms, Chat, People.
- **Rooms:** cached room list, private lock badge, unread badge, pull to refresh, avatar menu
  (refresh / sign out), Create Room sheet with visibility, invite code and a join-code field.
- **Chat:** grouped message stream (5-minute / sender grouping), header with live status and
  call buttons, optimistic `sending` clock and a `Retry` action on failure, composer pinned
  above the keyboard and bottom safe area.
- **Calls:** `CallBar` under the chat header with accept/decline, mute and hang-up.

### Manual setup (simple)

You need a Mac with Xcode and Rust.

**Step 1. Build the Rust part**

Run this in the repo folder:

```bash
rustup target add aarch64-apple-ios
cargo build --release -p relay-core --target aarch64-apple-ios
mkdir -p ios/Frameworks
cp target/aarch64-apple-ios/release/librelay_core.a ios/Frameworks/
```

**Step 2. Make the Xcode project**

```bash
brew install xcodegen
cd ios
xcodegen generate
open Relay.xcodeproj
```

**Step 3. Run it**

1. In Xcode, pick the **Relay** scheme and your iPhone.
2. Open the **Signing** tab. Choose your Apple team.
3. Change the bundle id if Xcode asks for a different one. The default is `dev.relay.chat`.
4. Press **Run**.

**Step 4. Sign in**

The app opens a Connect screen. Type two things:

- the **server address**, for example `https://chat.example.com`
- an **access token**

Press **Connect**. The app saves both. Next time it opens by itself.

**Step 5 (later). App from GitHub**

You do not need a Mac. You only need an iPhone.

1. Open GitHub in Safari and go to **Actions** → **iOS unsigned archive**.
2. Tap **Run workflow** on branch `main`. Wait about 20 minutes.
3. Open the finished run. Tap **Relay-unsigned-ipa**. Tap **Download**.
4. Open KSign and load the `.ipa` file.
5. Sign it with your certificate and install it.

The microphone and camera texts are already in `Info.plist`. Nothing asks for those
permissions yet.

**If something fails**

- `cargo: command not found`: install Rust from https://rustup.rs.
- `xcodegen: command not found`: run `brew install xcodegen`.
- `librelay_core.a` not found: run Step 1 again from the repo root, not from `ios/`.
- Signing error: pick your team in Xcode, or use the unsigned GitHub build.

## CI

`.github/workflows/ios.yml` runs on `macos-latest` for `workflow_dispatch` and for pushes to
`main` that touch `core/**`, `ios/**` or the workspace manifest. It:

1. installs `aarch64-apple-ios` and caches Cargo;
2. regenerates the C header with cbindgen and reports drift;
3. builds `librelay_core.a`;
4. copies it to `ios/Frameworks/` and assembles `RelayCore.xcframework`;
5. generates the project with XcodeGen and runs an unsigned
   `xcodebuild archive` (`CODE_SIGNING_REQUIRED=NO CODE_SIGNING_ALLOWED=NO`);
6. uploads `Relay-ios-unsigned-xcarchive`, `Relay-unsigned-ipa`, the XCFramework and
   (on failure) the build log.

Download `Relay-unsigned-ipa` and sign it on the iPhone with KSign. You do not need a Mac
and you do not need to unzip or rebuild anything.

Download the `.xcarchive`, take `Products/Applications/Relay.app`, wrap it in
`Payload/Relay.app` as a `.ipa`, and sign it locally with KSign.

## Desktop

`src-tauri/` keeps the desktop shell on the same core. Its React UI (`src/`) still targets the
old command names, so the desktop screens need a small update to the token flow
(`configure` / `signIn` / `createRoom`). iOS does not use that shell.

## Requirements

- Rust 1.85 or newer.
- Xcode 15 or newer, XcodeGen, and the iOS 16 SDK for the app.
- A Relay protocol server (see the table above).
