#!/usr/bin/env python3
"""End-to-end smoke test for relay-server.

Usage:  python3 tests/smoke.py http://127.0.0.1:8080 <invite-code>
Needs:  pip install websockets
"""
import asyncio, json, sys, urllib.request, urllib.error

BASE = sys.argv[1].rstrip("/") if len(sys.argv) > 1 else "http://127.0.0.1:8080"
INVITE = sys.argv[2] if len(sys.argv) > 2 else ""
API = BASE + "/api/v1"

def call(method, path, body=None, token=None, raw=None, headers=None):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    h = {"Content-Type": "application/json"} if raw is None else {"Content-Type": "application/octet-stream"}
    if token: h["Authorization"] = "Bearer " + token
    if headers: h.update(headers)
    req = urllib.request.Request(API + path, data=data, method=method, headers=h)
    try:
        with urllib.request.urlopen(req) as r:
            payload = r.read()
            ctype = r.headers.get("Content-Type", "")
            return r.status, (json.loads(payload) if payload and "json" in ctype else payload)
    except urllib.error.HTTPError as e:
        payload = e.read()
        try: return e.code, json.loads(payload)
        except Exception: return e.code, payload

passed = 0
def check(name, cond, extra=""):
    global passed
    print(("PASS " if cond else "FAIL ") + name + (" " + str(extra) if not cond else ""))
    if not cond: sys.exit(1)
    passed += 1

async def main():
    import websockets
    s, info = call("GET", "/info"); check("info", s == 200 and info["registration"] in ("open", "invite", "closed"), info)

    if info["registration"] == "invite":
        s, r = call("POST", "/register", {"username": "alice", "password": "password123", "inviteCode": "nope"})
        check("register rejects a bad invite code", s == 403, (s, r))
    s, a = call("POST", "/register", {"username": "alice", "password": "password123", "displayName": "Alice", "inviteCode": INVITE})
    check("register alice", s == 200 and a["user"]["userId"] == "alice", (s, a))
    s, r = call("POST", "/register", {"username": "alice", "password": "password123", "inviteCode": INVITE})
    check("duplicate username rejected", s == 409, (s, r))
    s, r = call("POST", "/register", {"username": "x", "password": "password123", "inviteCode": INVITE})
    check("short username rejected", s == 400, (s, r))
    s, r = call("POST", "/register", {"username": "bobby", "password": "short", "inviteCode": INVITE})
    check("short password rejected", s == 400, (s, r))
    s, b = call("POST", "/register", {"username": "bob", "password": "password456", "inviteCode": INVITE})
    check("register bob", s == 200, (s, b))
    ta, tb = a["token"], b["token"]

    s, r = call("POST", "/login", {"username": "alice", "password": "wrong-password"})
    check("wrong password rejected", s == 401, (s, r))
    s, a2 = call("POST", "/login", {"username": "Alice", "password": "password123", "deviceName": "test"})
    check("login (case-insensitive name)", s == 200 and a2["token"] != ta, (s, a2))
    s, r = call("GET", "/rooms")
    check("rooms need a token", s == 401, (s, r))

    s, rooms = call("GET", "/rooms", token=ta)
    names = sorted(x["name"] for x in rooms)
    check("new users auto-join Home + general", names == ["Home", "general"], names)
    space = next(x for x in rooms if x["isSpace"]); room = next(x for x in rooms if not x["isSpace"])
    check("room is inside the space", room["parentSpaceIds"] == [space["id"]], room)
    check("member count is 2", room["members"] == 2, room)

    async with websockets.connect(BASE.replace("http", "ws", 1) + "/api/v1/ws") as wb:
        await wb.send(json.dumps({"type": "auth", "token": tb}))
        ready = json.loads(await asyncio.wait_for(wb.recv(), 5))
        check("ws ready", ready["type"] == "ready" and ready["userId"] == "bob", ready)

        async def next_event(kind, timeout=5):
            while True:
                ev = json.loads(await asyncio.wait_for(wb.recv(), timeout))
                if ev["type"] == kind: return ev

        s, m = call("POST", f"/rooms/{room['id']}/messages", {"body": "hello @bob", "clientTxn": "t1"}, token=ta)
        check("alice sends", s == 200 and m["clientTxn"] == "t1" and m["senderName"] == "Alice", (s, m))
        ev = await next_event("message")
        check("bob receives the message live", ev["message"]["body"] == "hello @bob", ev)

        s, rooms_b = call("GET", "/rooms", token=tb)
        rb = next(x for x in rooms_b if x["id"] == room["id"])
        check("unread + mention counted for bob", rb["unread"] == 1 and rb["mentions"] == 1, rb)
        check("last message preview", rb["lastMessage"] == "hello @bob", rb)
        s, _ = call("POST", f"/rooms/{room['id']}/read", token=tb)
        s, rooms_b = call("GET", "/rooms", token=tb)
        check("mark read clears unread", next(x for x in rooms_b if x["id"] == room["id"])["unread"] == 0)

        s, r = call("POST", f"/rooms/{room['id']}/messages", {"body": "reply!", "replyTo": m["id"]}, token=tb)
        check("reply carries a preview", r["replyTo"]["body"] == "hello @bob" and r["replyTo"]["senderName"] == "Alice", r)

        s, e = call("PATCH", f"/rooms/{room['id']}/messages/{m['id']}", {"body": "hello (edited)"}, token=ta)
        check("edit own message", s == 200 and e["isEdited"], (s, e))
        ev = await next_event("messageUpdated")
        check("edit is pushed live", ev["message"]["body"] == "hello (edited)", ev)
        s, r = call("PATCH", f"/rooms/{room['id']}/messages/{m['id']}", {"body": "hax"}, token=tb)
        check("cannot edit someone else's message", s == 403, (s, r))

        s, _ = call("POST", f"/rooms/{room['id']}/typing", {"typing": True}, token=ta)
        ev = await next_event("typing")
        check("typing indicator is live", [u["userId"] for u in ev["users"]] == ["alice"], ev)
        s, _ = call("POST", f"/rooms/{room['id']}/typing", {"typing": False}, token=ta)
        ev = await next_event("typing")
        check("typing stops", ev["users"] == [], ev)

    s, page = call("GET", f"/rooms/{room['id']}/messages?limit=1", token=ta)
    check("pagination: newest page", len(page["messages"]) == 1 and page["hasMore"], page)
    s, older = call("GET", f"/rooms/{room['id']}/messages?before={page['messages'][0]['seq']}", token=ta)
    check("pagination: older page", len(older["messages"]) == 1 and not older["hasMore"], older)

    data = bytes(range(256)) * 10
    s, att = call("POST", f"/rooms/{room['id']}/attachments?filename=a%2F..%2Fpic.png&mime=image/png", token=ta, raw=data)
    check("upload", s == 200 and att["attachment"]["filename"] == "pic.png" and att["attachment"]["kind"] == "image", (s, att))
    s, got = call("GET", f"/media/{att['attachment']['id']}", token=tb)
    check("member downloads the file intact", s == 200 and got == data)

    s, c = call("POST", "/register", {"username": "carol", "password": "password789", "inviteCode": INVITE})
    tc = c["token"]
    s, memo = call("POST", f"/rooms/{room['id']}/attachments?filename=voice-memo-1.webm&mime=audio%2Fwebm%3Bcodecs%3Dopus", token=ta, raw=b"RIFFvoice")
    check("voice memo with codec parameters is an audio attachment", s == 200 and memo["attachment"]["kind"] == "audio" and memo["attachment"]["mime"] == "audio/webm", (s, memo))
    s, vid = call("POST", f"/rooms/{room['id']}/attachments?filename=clip.mp4&mime=video/mp4", token=ta, raw=b"\x00\x00\x00\x18ftypmp42" + bytes(2000))
    check("video upload is a video attachment", s == 200 and vid["attachment"]["kind"] == "video", (s, vid))

    s, sp0 = call("POST", "/spaces", {"name": "Private", "public": False}, token=ta)
    s, priv = call("POST", "/rooms", {"name": "secret", "spaceId": sp0["id"], "public": False}, token=ta)
    s, pa = call("POST", f"/rooms/{priv['id']}/attachments?filename=s.png&mime=image/png", token=ta, raw=b"\x89PNGsecret")
    check("owner uploads in a private room", s == 200, (s, pa))
    s, got = call("GET", f"/media/{pa['attachment']['id']}", token=tc)
    check("non-member gets 404 for a file in a private room", s == 404, (s, got))
    s, dm = call("POST", "/dm", {"userId": "bob"}, token=ta)
    check("start DM", s == 200, (s, dm))
    s, dm2 = call("POST", "/dm", {"userId": "@bob"}, token=ta)
    check("DM is reused", dm2["id"] == dm["id"], dm2)
    s, rooms_b = call("GET", "/rooms", token=tb)
    check("DM is named after the other person for bob", any(x["isDirect"] and x["name"] == "Alice" for x in rooms_b), rooms_b)
    s, r = call("GET", f"/rooms/{dm['id']}/messages", token=tc)
    check("carol cannot read alice and bob's DM", s == 404, (s, r))

    s, sp = call("POST", "/spaces", {"name": "Gamers", "public": False}, token=ta)
    check("create private space", s == 200, (s, sp))
    s, rm = call("POST", "/rooms", {"name": "loot", "spaceId": sp["id"], "public": False}, token=ta)
    check("create room in space", s == 200, (s, rm))
    s, r = call("POST", "/rooms", {"name": "nope", "spaceId": sp["id"]}, token=tb)
    check("non-owner cannot add rooms", s == 404, (s, r))
    s, disc = call("GET", "/discover", token=tb)
    check("private space is not discoverable", all(x["id"] != sp["id"] for x in disc), disc)
    s, _ = call("POST", f"/rooms/{rm['id']}/members", {"userId": "bob"}, token=ta)
    check("invite bob to the room", s == 204, s)
    s, rooms_b = call("GET", "/rooms", token=tb)
    check("bob now sees the space and room", {sp["id"], rm["id"]} <= {x["id"] for x in rooms_b})

    s, sp2 = call("POST", "/spaces", {"name": "Open house", "public": True}, token=ta)
    s, disc = call("GET", "/discover", token=tc)
    check("public space is discoverable", any(x["id"] == sp2["id"] for x in disc), disc)
    s, _ = call("POST", f"/rooms/{sp2['id']}/join", token=tc)
    s, rooms_c = call("GET", "/rooms", token=tc)
    check("joining a public space also joins its public rooms", sum(1 for x in rooms_c if sp2["id"] in x["parentSpaceIds"]) == 1, rooms_c)

    s, _ = call("DELETE", f"/rooms/{room['id']}/messages/{m['id']}", token=ta)
    s, msgs = call("GET", f"/rooms/{room['id']}/messages", token=ta)
    deleted = next(x for x in msgs["messages"] if x["id"] == m["id"])
    check("delete redacts the message", deleted["isRedacted"] and deleted["body"] == "", deleted)

    s, _ = call("POST", "/logout", token=a2["token"])
    s, r = call("GET", "/me", token=a2["token"])
    check("logout revokes only that session", s == 401 and call("GET", "/me", token=ta)[0] == 200)
    print(f"\nAll {passed} checks passed.")

asyncio.run(main())
