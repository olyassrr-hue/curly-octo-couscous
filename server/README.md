# Relay server

The server behind the Relay apps. One small program, one SQLite file, no Matrix.
It stores accounts, spaces, rooms, direct messages, files and voice memos, and
pushes new messages to the apps live.

> **Be aware:** messages are protected in transit by HTTPS (use the proxy setup
> below) but are stored **unencrypted on your server**. There is no end-to-end
> encryption. Anyone with access to the machine can read the database.

## Run it

**With Docker (HTTPS included):**

```sh
cd server
cp .env.example .env        # set RELAY_DOMAIN to a name pointing at this machine
docker compose up -d
docker compose logs relay   # shows the invite code
```

Open ports 80 and 443. Caddy fetches and renews the certificate by itself.

**Without Docker:**

```sh
cargo build --release       # in this directory; binary: target/release/relay-server
RELAY_BIND=127.0.0.1:8080 RELAY_DATA_DIR=/var/lib/relay ./target/release/relay-server
```

Put a TLS reverse proxy in front (see `Caddyfile`; `relay-server.service` is a
ready systemd unit). Turn proxy buffering off for `/api/v1/events` if you use
nginx (`proxy_buffering off;`); the server already sends `X-Accel-Buffering: no`.

Then, in the app, type your server address (`chat.example.com`) and create an
account with the invite code.

## Settings (environment variables)

| Variable | Default | Meaning |
| --- | --- | --- |
| `RELAY_BIND` | `0.0.0.0:8080` | Listen address |
| `RELAY_DATA_DIR` | `./data` | Database (`relay.db`) and uploads (`media/`) |
| `RELAY_SERVER_NAME` | `Relay` | Name shown in the apps |
| `RELAY_REGISTRATION` | `invite` | `open`, `invite` or `closed` |
| `RELAY_INVITE_CODE` | generated once | Code needed to sign up in `invite` mode |
| `RELAY_MAX_UPLOAD_MB` | `25` | Largest file (photo, video, voice memo), 1 to 512 |
| `RELAY_DEFAULT_SPACE` | `Home` | Space every new account joins automatically |

## Commands

```sh
relay-server create-user alice 'a long password' "Alice"   # works in any mode
relay-server invite-code                                   # print the code
```

## Backups

Stop the server (or use `sqlite3 relay.db ".backup backup.db"`) and copy the
data directory: `relay.db` plus the `media/` folder.

## How it works

- `POST /api/v1/register`, `/login` return a long random token. Only a hash of
  it is stored. Passwords use Argon2id. Ten failed logins in a few minutes
  lock a username out for a while.
- Rooms live in spaces. Public spaces and rooms can be browsed and joined;
  private ones need an invite from a member. Direct messages are private rooms
  of two.
- Messages: text, replies, edits, deletes, files. Files are limited by
  `RELAY_MAX_UPLOAD_MB` and only members of the room can download them.
- Live updates: `GET /api/v1/events` (server-sent events, used by the apps) or
  `GET /api/v1/ws` (WebSocket). Both need the same bearer token.
- The wire types are in [`../proto`](../proto/src/lib.rs).

## Tests

```sh
cargo build
RELAY_DATA_DIR=/tmp/relay-test RELAY_BIND=127.0.0.1:18080 RELAY_INVITE_CODE=testcode ./target/debug/relay-server &
pip install websockets
python3 tests/smoke.py http://127.0.0.1:18080 testcode
# client core against the same server:
RELAY_TEST_SERVER=http://127.0.0.1:18080 RELAY_TEST_INVITE=testcode cargo test -p relay-core --manifest-path ../Cargo.toml
```

## Limits

One server process and one SQLite file: comfortable for friends, a family or a
small community, not for thousands of simultaneous users. No push
notifications when the app is closed, no voice or video calls, no federation.
