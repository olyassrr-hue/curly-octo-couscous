use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::{header::HeaderName, HeaderValue},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
};
use futures_util::{stream, SinkExt, Stream, StreamExt};
use relay_proto::{WsClientFrame, WsEvent};
use std::{convert::Infallible, time::Duration};
use tokio::sync::broadcast::error::RecvError;

use crate::state::{authenticate, Auth, Shared};

/// Server-sent events: the same stream as the WebSocket, for clients that
/// prefer plain HTTP. Authenticates with the normal `Authorization` header.
pub async fn sse(State(state): State<Shared>, auth: Auth) -> Response {
    let user_id = auth.user_id;
    let rx = state.events.subscribe();
    let json = |event: &WsEvent| serde_json::to_string(event).unwrap_or_default();
    let first = stream::once(futures_util::future::ready(Ok::<Event, Infallible>(
        Event::default().data(json(&WsEvent::Ready {
            user_id: user_id.clone(),
        })),
    )));
    let rest = stream::unfold((rx, user_id), move |(mut rx, uid)| async move {
        loop {
            match rx.recv().await {
                Ok(out) if out.users.iter().any(|u| *u == uid) => {
                    let data = serde_json::to_string(&out.event).unwrap_or_default();
                    return Some((
                        Ok::<Event, Infallible>(Event::default().data(data)),
                        (rx, uid),
                    ));
                }
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => {
                    let data = serde_json::to_string(&WsEvent::RoomsChanged).unwrap_or_default();
                    return Some((Ok(Event::default().data(data)), (rx, uid)));
                }
                Err(RecvError::Closed) => return None,
            }
        }
    });
    let body: std::pin::Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> =
        Box::pin(first.chain(rest));
    let mut response = Sse::new(body)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
        .into_response();
    // Tell nginx-style proxies not to buffer the stream.
    response.headers_mut().insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    response
}

pub async fn upgrade(State(state): State<Shared>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(16 * 1024)
        .on_upgrade(move |socket| handle(state, socket))
}

fn frame(event: &WsEvent) -> Message {
    Message::Text(serde_json::to_string(event).unwrap_or_default().into())
}

async fn handle(state: Shared, socket: WebSocket) {
    let (mut tx, mut rx) = socket.split();

    // The token travels in the first frame, never in the URL, so it cannot end
    // up in proxy or access logs.
    let user_id = match tokio::time::timeout(Duration::from_secs(10), rx.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => match serde_json::from_str::<WsClientFrame>(&text) {
            Ok(WsClientFrame::Auth { token }) => match authenticate(&state, token.trim()) {
                Ok(auth) => auth.user_id,
                Err(_) => {
                    let _ = tx.send(frame(&WsEvent::SignedOut)).await;
                    return;
                }
            },
            Err(_) => return,
        },
        _ => return,
    };

    // Subscribe before announcing readiness so no event slips through.
    let mut events = state.events.subscribe();
    if tx
        .send(frame(&WsEvent::Ready {
            user_id: user_id.clone(),
        }))
        .await
        .is_err()
    {
        return;
    }

    let mut ping = tokio::time::interval(Duration::from_secs(25));
    ping.tick().await;
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(out) => {
                    if out.users.iter().any(|u| *u == user_id)
                        && tx.send(frame(&out.event)).await.is_err()
                    {
                        break;
                    }
                }
                Err(RecvError::Lagged(_)) => {
                    // We dropped events: tell the client to resync everything.
                    if tx.send(frame(&WsEvent::RoomsChanged)).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Closed) => break,
            },
            incoming = rx.next() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {} // pings, pongs and stray frames
            },
            _ = ping.tick() => {
                if tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }
}
