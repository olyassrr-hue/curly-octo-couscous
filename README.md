# Relay

Relay is a Discord-style chat app for iPhone. The screens are native SwiftUI. The
engine is Rust (`core/`). The engine talks to [Supabase](https://supabase.com), so
you do not run a server of your own.

- Rooms with a name, a topic and a private switch.
- A room list, a message stream and a member list.
- An invite code for every room, so other people can join.
- Pictures from the library, the camera, and voice notes.
- A message shows a clock while it sends and a Retry button if it fails.
- No webview, no HTML/JS/CSS, no Matrix code, no third-party iOS packages.

People sign in with an **email address and a password**, or with **Sign in with
Apple**. Supabase holds the account, so the same email reaches the same account
on a new phone. Rooms and messages live in your own Supabase project.

## Set up Supabase (one time, about 5 minutes)

1. Go to [supabase.com](https://supabase.com) and sign in.
2. Tap **New project**. Give it a name and a database password. Wait about 2 minutes.
3. Open **SQL Editor**, tap **New query**, paste all of
   [`supabase/migrations/20261220000000_init.sql`](supabase/migrations/20261220000000_init.sql) and tap **Run**. It must say `Success`.
   Then do the same with
   [`supabase/migrations/20261220100000_media.sql`](supabase/migrations/20261220100000_media.sql).
   That one makes the private bucket for pictures and voice notes.
4. Open **Authentication**, then **Sign In / Providers**. Keep **Email** on. You
   can leave **Confirm email** on: Supabase then mails a link, and the person
   signs in after they open it.
5. For Apple, stay on **Sign In / Providers**, turn on **Apple**, and paste the
   Service ID, the Team ID, the Key ID and the `.p8` key from your Apple
   developer account. Add `https://ivdibqyywabamypkhgox.supabase.co/auth/v1/callback`
   as a return URL in Apple.
6. Open **Project Settings**, then **API keys**. Copy two values:
   - **Project URL**, like `https://abcd.supabase.co`
   - **anon public** key (the long key, not the service key)

## Put the app on your iPhone

You do not need a Mac. You only need an iPhone with KSign.

1. Open Safari and go to `github.com/olyassrr-hue/curly-octo-couscous`.
2. Open **Actions**, then **iOS unsigned build**.
3. Tap **Run workflow**. Keep branch `main`. Tap the green button. Wait about 20 minutes.
4. Open the finished run and tap **Relay-unsigned-ipa**, then **Download**.
5. Open the zip in Files to get the `.ipa`.
6. Open KSign, load the `.ipa`, sign it with your certificate and install it.

KSign needs your own certificate and provisioning profile. Without them the phone
will not install the app.

## First launch

Type two things, or use Apple:

- **Email**: your address. A new address makes a new account. Open the link
  Supabase mails before you sign in the first time.
- **Password**: at least 6 characters.

The project URL and the publishable key are already filled in. Tap **Continue
with email**, or tap **Sign in with Apple**. The app saves the project, the email
and the tokens, so the next launch goes straight to your rooms.

On a new phone, type the same email and password to get the same account back.

Sign in with Apple needs the Apple provider in Supabase and the Apple capability
in the app. A free Apple ID cannot sign it, so use email while you test.

Then use the **+** button in the Rooms tab. Give the room a name, choose private or
not, and tap **Create room**. The invite code is in the People tab and in the **⋯**
menu of the chat. Send that code to a friend so they can tap **Join with code**.

In the chat, the **+** button sends a picture from the library or the camera. The
microphone button records a voice note when the message box is empty.

## How it is built

```text
core/                          # relay-core: the Rust engine
├── Cargo.toml                 # staticlib for iOS + rlib for desktop
└── src/
    ├── lib.rs                 # public types, limits, protocol version
    ├── client.rs               # Core: session file, rooms, optimistic sends
    ├── protocol.rs             # Supabase auth + PostgREST over HTTPS
    ├── model.rs                # snapshots sent to the app (camelCase JSON)
    ├── events.rs                # typed CoreEvent pushed to the UI
    ├── error.rs                 # CoreError
    └── ffi.rs                   # C ABI used by Swift

ios/                           # native SwiftUI app
├── project.yml                # XcodeGen project (scheme: Relay)
├── Relay/
│   ├── RelayApp.swift         # @main
│   ├── Theme.swift            # dark Discord-style palette
│   ├── Info.plist
│   ├── Relay-Bridging-Header.h
│   ├── FFI/                   # relay_core.h + module.modulemap
│   ├── Core/                  # Models, C bridge, AppState
│   └── Views/                 # tabs, rooms, chat, composer, people
└── Frameworks/                # built librelay_core.a (git-ignored)

supabase/migrations/         # the database, as SQL files the CLI can push
.github/workflows/ios.yml      # macOS build: Rust lib, archive, unsigned .ipa
src-tauri/                     # optional desktop shell on the same core
```

- **Session:** the engine writes `session.json` (mode 0600 on unix) with the project
  URL, the anon key, the access and refresh tokens, the user id and a device id.
- **Sending:** `send_message` writes a local row (`id = local:<clientMsgId>`,
  `sendState = sending`) and emits it, then posts to Supabase. The saved row
  replaces the local one by `client_msg_id`. On failure the row becomes `failed` and
  `retry_message` resends it.
- **Live updates:** the open room asks the engine for new rows every 3 seconds.
  That keeps the app small and needs no WebSocket code. Change the interval in
  `AppState.open(roomId:)`.
- **Safety:** row level security in the first migration means every person can
  read only the rooms they belong to and the messages inside them.

### Engine methods (C ABI)

`core/src/ffi.rs` exports:

```c
RelayCore *relay_core_new(const char *data_dir, char **error_out);
void relay_core_free(RelayCore *core);
void relay_core_set_event_callback(RelayCore *core, RelayEventCallback cb, void *ctx);
char *relay_core_call(RelayCore *core, const char *method, const char *args_json);
void relay_string_free(char *value);
const char *relay_core_version(void);
```

`relay_core_call` blocks and returns `{"ok":true,"data":...}` or
`{"ok":false,"error":"..."}`. Methods: `bootstrap`, `configure`, `session`,
`signIn`, `signOut`, `rooms`, `refreshRooms`, `createRoom`, `joinRoom`, `openRoom`,
`loadOlder`, `members`, `sendMessage`, `sendMedia`, `mediaUrl`, `retryMessage`,
`protocolVersion`.

`sendMedia` takes `{roomId, kind, filePath, contentType, durationMs}` where `kind`
is `image` or `audio` and `filePath` is a local temporary file. The core uploads
the file to the private bucket and posts the row in one call. `mediaUrl` turns the
stored path into a link that lives one hour.

Events (`type` field): `sessionChanged`, `syncState`, `roomsUpdated`,
`timelineUpdated`, `membersUpdated`, `error`.

## Desktop installers

The desktop app is the Tauri shell in `src-tauri/` with the React screens in
`src/`. It talks to the same Supabase project as the iPhone app, so a room made
on either one shows on both.

1. Open **Actions**, then **Desktop installers**.
2. Tap **Run workflow**, keep branch `main`, tap the green button. Wait about 15 minutes.
3. Open the finished run. Download the artifact for your computer:
   - **relay-desktop-ubuntu-22.04**: `.deb` (Debian, Ubuntu) and `.AppImage` (any Linux)
   - **relay-desktop-windows-latest**: `.exe` installer
   - **relay-desktop-macos-latest**: `.dmg` (Apple Silicon)
4. Install it, then open Relay. Type a name and a password.

The installers are not signed with a paid certificate, so Windows and macOS may
ask for an extra yes. Use **More info**, then **Run anyway** on Windows, or
Control-click the app and choose **Open** on macOS.

## Build it yourself on a Mac (optional)

```bash
rustup target add aarch64-apple-ios
cargo build --release -p relay-core --target aarch64-apple-ios
mkdir -p ios/Frameworks
cp target/aarch64-apple-ios/release/librelay_core.a ios/Frameworks/

brew install xcodegen
cd ios && xcodegen generate && open Relay.xcodeproj
```

Pick your Apple team in the **Signing** tab, then press **Run**.

## Not done yet

- Voice and video calls need a media service such as LiveKit or Agora.
- Push notifications need an Apple developer account and a Supabase edge function.
- A password reset screen. For now, use the reset mail from the Supabase
  dashboard (Authentication, then Users).
- Sign in with Apple on the desktop app. Windows and Linux have no Apple
  sign-in, so the desktop app uses email and password.
