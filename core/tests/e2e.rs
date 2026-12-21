//! End-to-end test of `RelayCore` against a running `relay-server`.
//!
//! Skipped unless `RELAY_TEST_SERVER` is set:
//!   RELAY_TEST_SERVER=http://127.0.0.1:8080 RELAY_TEST_INVITE=code cargo test -p relay-core --test e2e -- --nocapture

use relay_core::*;
use std::time::Duration;
use tokio::{sync::broadcast::Receiver, time::timeout};

async fn wait_for<F: FnMut(&CoreEvent) -> bool>(
    rx: &mut Receiver<CoreEvent>,
    what: &str,
    mut pred: F,
) -> CoreEvent {
    let fut = async {
        loop {
            match rx.recv().await {
                Ok(event) if pred(&event) => return event,
                Ok(_) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event channel closed while waiting for {what}: {e}"),
            }
        }
    };
    timeout(Duration::from_secs(10), fut)
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("relay-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[tokio::test(flavor = "multi_thread")]
async fn two_clients_chat() {
    let Ok(server) = std::env::var("RELAY_TEST_SERVER") else {
        eprintln!("RELAY_TEST_SERVER not set; skipping");
        return;
    };
    let invite = std::env::var("RELAY_TEST_INVITE").ok();
    let suffix = std::process::id();
    let (ua, ub) = (format!("ann{suffix}"), format!("ben{suffix}"));

    // --- server summary + bad addresses
    let dir_a = tmp("a");
    let a = RelayCore::new(&dir_a).unwrap();
    let summary = a.server_summary(&server).await.expect("server summary");
    assert!(!summary.name.is_empty());
    assert!(
        a.server_summary("http://127.0.0.1:1").await.is_err(),
        "unreachable server must error"
    );

    // --- sign up both
    let mut rx_a = a.subscribe();
    let info_a = a
        .sign_up(SignUpRequest {
            server: server.clone(),
            username: ua.clone(),
            password: "hunter2hunter2".into(),
            display_name: Some("Ann".into()),
            invite_code: invite.clone(),
        })
        .await
        .expect("sign up a");
    assert_eq!(info_a.user_id, ua);
    let b = RelayCore::new(tmp("b")).unwrap();
    let mut rx_b = b.subscribe();
    b.sign_up(SignUpRequest {
        server: server.clone(),
        username: ub.clone(),
        password: "hunter2hunter2".into(),
        display_name: Some("Ben".into()),
        invite_code: invite.clone(),
    })
    .await
    .expect("sign up b");
    assert!(
        a.login(LoginRequest {
            server: server.clone(),
            username: ua.clone(),
            password: "x".into()
        })
        .await
        .is_err(),
        "double login"
    );

    // --- rooms arrive through the live stream
    let rooms = match wait_for(
        &mut rx_a,
        "rooms for a",
        |e| matches!(e, CoreEvent::RoomsUpdated { rooms } if rooms.iter().any(|r| !r.is_space)),
    )
    .await
    {
        CoreEvent::RoomsUpdated { rooms } => rooms,
        _ => unreachable!(),
    };
    let general = rooms
        .iter()
        .find(|r| r.name == "general")
        .expect("general room")
        .id
        .clone();
    wait_for(&mut rx_b, "syncing state for b", |e| {
        matches!(
            e,
            CoreEvent::SyncState {
                state: SyncPhase::Syncing,
                ..
            }
        )
    })
    .await;

    // --- both open the room; a sends; b sees it live
    let view_a = a.open_room(&general).await.unwrap();
    let view_b = b.open_room(&general).await.unwrap();
    assert!(view_a.members.iter().any(|m| m.is_own && m.user_id == ua));
    assert!(view_b.members.len() >= 2);
    a.send_message(&general, "hello from ann", None)
        .await
        .unwrap();
    let live = match wait_for(&mut rx_b, "b sees ann's message", |e| matches!(e, CoreEvent::TimelineUpdated { messages, .. } if messages.iter().any(|m| m.body == "hello from ann"))).await {
        CoreEvent::TimelineUpdated { messages, .. } => messages,
        _ => unreachable!(),
    };
    let ann_msg = live
        .iter()
        .find(|m| m.body == "hello from ann")
        .unwrap()
        .clone();
    assert!(!ann_msg.is_own && ann_msg.sender_name == "Ann");

    // --- local echo is replaced, not duplicated
    let tl = a.open_room(&general).await.unwrap().messages;
    assert_eq!(
        tl.iter().filter(|m| m.body == "hello from ann").count(),
        1,
        "no duplicate after echo"
    );
    assert!(
        tl.iter().all(|m| m.send_state == SendState::Sent),
        "nothing stuck in sending"
    );

    // --- reply + edit
    b.send_message(&general, "hi ann", ann_msg.event_id.as_deref())
        .await
        .unwrap();
    let reply = match wait_for(&mut rx_a, "a sees ben's reply", |e| matches!(e, CoreEvent::TimelineUpdated { messages, .. } if messages.iter().any(|m| m.body == "hi ann"))).await {
        CoreEvent::TimelineUpdated { messages, .. } => messages.into_iter().find(|m| m.body == "hi ann").unwrap(),
        _ => unreachable!(),
    };
    assert_eq!(reply.reply_to.as_ref().unwrap().body, "hello from ann");
    a.edit_message(
        &general,
        ann_msg.event_id.as_deref().unwrap(),
        "hello (edited)",
    )
    .await
    .unwrap();
    wait_for(&mut rx_b, "b sees the edit", |e| matches!(e, CoreEvent::TimelineUpdated { messages, .. } if messages.iter().any(|m| m.body == "hello (edited)" && m.is_edited))).await;
    assert!(
        b.edit_message(&general, ann_msg.event_id.as_deref().unwrap(), "hax")
            .await
            .is_err(),
        "cannot edit others' messages"
    );

    // --- typing
    a.send_typing(&general, true).await.unwrap();
    wait_for(
        &mut rx_b,
        "b sees ann typing",
        |e| matches!(e, CoreEvent::Typing { users, .. } if users.iter().any(|u| u.user_id == ua)),
    )
    .await;
    a.send_typing(&general, false).await.unwrap();
    wait_for(
        &mut rx_b,
        "typing stops",
        |e| matches!(e, CoreEvent::Typing { users, .. } if users.is_empty()),
    )
    .await;

    // --- unread counters + read marker
    let unread_rooms = match wait_for(&mut rx_a, "unread for a", |e| matches!(e, CoreEvent::RoomsUpdated { rooms } if rooms.iter().any(|r| r.id == general && r.unread > 0))).await {
        CoreEvent::RoomsUpdated { rooms } => rooms,
        _ => unreachable!(),
    };
    assert!(
        unread_rooms
            .iter()
            .find(|r| r.id == general)
            .unwrap()
            .unread
            >= 1
    );
    a.mark_room_read(&general).await.unwrap();
    wait_for(&mut rx_a, "unread cleared", |e| matches!(e, CoreEvent::RoomsUpdated { rooms } if rooms.iter().any(|r| r.id == general && r.unread == 0))).await;

    // --- attachment round trip
    let png = vec![137u8, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4];
    a.send_attachment(&general, "tiny.png", "image/png", png.clone())
        .await
        .unwrap();
    let att_msg = match wait_for(&mut rx_b, "b sees the upload", |e| matches!(e, CoreEvent::TimelineUpdated { messages, .. } if messages.iter().any(|m| m.attachment.as_ref().is_some_and(|a| a.filename == "tiny.png")))).await {
        CoreEvent::TimelineUpdated { messages, .. } => messages.into_iter().find(|m| m.attachment.as_ref().is_some_and(|a| a.filename == "tiny.png")).unwrap(),
        _ => unreachable!(),
    };
    assert_eq!(
        att_msg.attachment.as_ref().unwrap().kind,
        AttachmentKind::Image
    );
    let url = b
        .get_media(&general, att_msg.event_id.as_deref().unwrap())
        .await
        .unwrap();
    assert!(url.starts_with("data:image/png;base64,"));
    let (raw, mime) = b
        .get_media_bytes(&general, att_msg.event_id.as_deref().unwrap())
        .await
        .unwrap();
    assert_eq!(raw, png, "raw bytes round trip");
    assert_eq!(mime, "image/png");
    assert!(a
        .send_attachment(
            &general,
            "big.bin",
            "application/octet-stream",
            vec![0; MAX_UPLOAD_BYTES + 1]
        )
        .await
        .is_err());

    // --- history paging
    for i in 0..45 {
        a.send_message(&general, &format!("bulk {i}"), None)
            .await
            .unwrap();
    }
    let fresh = RelayCore::new(tmp("a2")).unwrap();
    fresh
        .login(LoginRequest {
            server: server.clone(),
            username: ua.clone(),
            password: "hunter2hunter2".into(),
        })
        .await
        .unwrap();
    let first = fresh.open_room(&general).await.unwrap();
    assert_eq!(first.messages.len(), 40, "first page has 40 messages");
    let reached = fresh.load_older(&general).await.unwrap();
    let all = fresh.open_room(&general).await.unwrap().messages;
    assert!(all.len() > 40, "older page loaded");
    assert!(!reached || all.len() >= 48);
    fresh.logout().await.unwrap();

    // --- spaces, rooms, DMs, discovery, invites
    let space = a.create_space("Ann's place", true).await.unwrap();
    let room = a
        .create_room("lounge", Some("chill"), Some(&space), true)
        .await
        .unwrap();
    let found = b.discover().await.unwrap();
    assert!(
        found.iter().any(|r| r.id == space && r.is_space),
        "public space is discoverable"
    );
    b.join_room(&space).await.unwrap();
    let rooms_b = match wait_for(
        &mut rx_b,
        "b joined the space",
        |e| matches!(e, CoreEvent::RoomsUpdated { rooms } if rooms.iter().any(|r| r.id == room)),
    )
    .await
    {
        CoreEvent::RoomsUpdated { rooms } => rooms,
        _ => unreachable!(),
    };
    assert!(rooms_b
        .iter()
        .find(|r| r.id == room)
        .unwrap()
        .parent_space_ids
        .contains(&space));
    let dm = b.start_direct(&ua).await.unwrap();
    assert_eq!(
        a.start_direct(&ub).await.unwrap(),
        dm,
        "same DM from both sides"
    );
    assert!(b.start_direct("nobody-here").await.is_err());
    assert!(matches!(
        a.open_room("room_doesnotexist").await,
        Err(CoreError::RoomNotFound(_))
    ));

    // --- the session survives a restart; logout really signs out
    drop(a);
    let a_again = RelayCore::new(&dir_a).unwrap();
    let boot = a_again.bootstrap().await;
    assert!(boot.authenticated && boot.session.as_ref().unwrap().user_id == ua);
    assert_eq!(
        a_again
            .open_room(&general)
            .await
            .unwrap()
            .messages
            .last()
            .map(|m| m.body.clone()),
        Some("bulk 44".to_owned())
    );
    a_again.logout().await.unwrap();
    assert!(!a_again.bootstrap().await.authenticated);
    assert!(matches!(
        a_again.open_room(&general).await,
        Err(CoreError::NotAuthenticated)
    ));

    // --- a wrong password is a clear error, not a crash
    let c = RelayCore::new(tmp("c")).unwrap();
    let err = c
        .login(LoginRequest {
            server,
            username: ua,
            password: "wrong-password".into(),
        })
        .await
        .unwrap_err();
    assert!(err.to_string().to_lowercase().contains("wrong"), "{err}");
}
