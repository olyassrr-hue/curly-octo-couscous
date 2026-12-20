# Relay

Relay is a Discord-style chat app for iPhone. It is a native SwiftUI app, and it
talks straight to [Supabase](https://supabase.com). You do not run a server.

- Rooms with a name, a topic and a private switch.
- A room list, a message stream and a member list.
- An invite code for every room, so other people can join.
- Messages show a clock while they send and a Retry button if they fail.
- No webview, no HTML/JS/CSS, no third-party packages.

There is no login screen. The app makes one anonymous user per phone, so you only
type your name. Rooms and messages live in your own Supabase project.

## Set up Supabase (one time, about 5 minutes)

1. Go to [supabase.com](https://supabase.com) and sign in.
2. Tap **New project**. Give it a name and a database password. Wait about 2 minutes.
3. Open **SQL Editor**, tap **New query**, paste the whole of
   [`supabase/schema.sql`](supabase/schema.sql) and tap **Run**. It must say `Success`.
4. Open **Authentication**, then **Sign In / Providers** (or **Providers**), and turn on
   **Anonymous sign-ins**. The app needs this to make your user.
5. Open **Project Settings**, then **API**. Copy two values:
   - **Project URL**, like `https://abcd.supabase.co`
   - **anon public** key (the long key, not the service key)

Keep both values. You paste them into the app one time.

## Put the app on your iPhone

You do not need a Mac. You only need an iPhone with KSign.

1. Open Safari and go to `github.com/olyassrr-hue/curly-octo-couscous`.
2. Open **Actions**, then **iOS unsigned build**.
3. Tap **Run workflow**. Keep branch `main`. Tap the green button. Wait about 15 minutes.
4. Open the finished run and tap **Relay-unsigned-ipa**, then **Download**.
5. Open the zip in Files to get the `.ipa`.
6. Open KSign, load the `.ipa`, sign it with your certificate and install it.

KSign needs your own certificate and provisioning profile. Without them the phone
will not install the app.

## First launch

The app shows one screen. Fill in:

- **Your name**: the name other people see.
- **Project URL**: the value from step 5.
- **Anon public key**: the value from step 5.

Tap **Start chatting**. The app saves all three values, so the next launch goes
straight to your rooms.

Then use the **+** button in the Rooms tab. Give the room a name, choose private or
not, and tap **Create room**. The room code is in the People tab and in the **⋯**
menu of the chat. Send that code to a friend so they can tap **Join with code**.

## How it works

```text
ios/Relay/
├── RelayApp.swift          # @main
├── Theme.swift             # dark Discord-style palette, avatar, icon button
├── Info.plist
├── Core/
│   ├── Models.swift        # RoomSummary, ChatMessage, MemberSummary
│   ├── SupabaseClient.swift# Auth + PostgREST calls over URLSession
│   └── AppState.swift      # screen state, send/retry, room polling
└── Views/
    ├── RootView.swift      # 4 tabs
    ├── ConnectView.swift   # name + URL + anon key
    ├── RoomsView.swift     # room list, create sheet, sign out
    ├── CreateRoomView.swift# create a room, join with a code
    ├── SpacesView.swift    # spaces and all rooms
    ├── ChatView.swift      # header, message stream, composer
    ├── MessageRow.swift    # grouped rows, sending and failed states
    ├── Composer.swift      # pinned above the keyboard
    └── PeopleView.swift    # members and the invite code
```

- **Messages:** a send writes a local bubble with a clock, then posts the row with a
  `client_msg_id`. The saved row replaces the local bubble. If the post fails the
  bubble stays and shows **Retry**.
- **Live updates:** the open room asks Supabase for new rows every 2.5 seconds. This
  keeps the app small and needs no WebSocket code. A slower refresh would save
  battery; change the number in `AppState.open(roomId:)`.
- **Safety:** row level security in `supabase/schema.sql` means every person can only
  read the rooms they belong to and the messages inside them.

## Files you may want to change

| File | What it holds |
| --- | --- |
| `supabase/schema.sql` | tables, views, invite-code functions, security rules |
| `ios/project.yml` | XcodeGen project, bundle id `dev.relay.chat`, iOS 16 |
| `.github/workflows/ios.yml` | the macOS build and the unsigned `.ipa` |

## Old self-hosted build

`core/` (Rust) and `src-tauri/` (desktop shell) are the old build that needed your
own server. The iPhone app no longer uses them. They stay in the repo but nothing in
`ios/` links to them, and the GitHub workflow does not build them.

## Not done yet

- Voice and video calls need a media service such as LiveKit or Agora. They were
  removed with the old server, so the call buttons are gone.
- Push notifications need an Apple developer account and a Supabase edge function.
- Pictures and files in messages.

## Build it yourself on a Mac (optional)

```bash
brew install xcodegen
cd ios
xcodegen generate
open Relay.xcodeproj
```

Pick your Apple team in the **Signing** tab, then press **Run**.
