use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::Mutex,
    thread::JoinHandle,
};

use serde::Serialize;
use serde_json::{json, Value};
use tokio::runtime::Runtime;

use crate::{
    client::SignInRequest,
    error::CoreError,
    model::{CallAction, CallSignal, CallSignalKind, CreateRoomRequest},
    Core, PROTOCOL_VERSION,
};

/// C callback signature used by the Swift wrapper.
///
/// `ctx` is the pointer given to [`relay_core_set_event_callback`]; the second
/// argument is a UTF-8 JSON `CoreEvent` string that lives only for the call.
pub type RelayEventCallback = unsafe extern "C" fn(ctx: *mut c_void, event_json: *const c_char);

struct CallbackState {
    callback: RelayEventCallback,
    ctx: usize,
}

// The callback is a plain C function pointer; the context is an opaque value
// owned by the host. The host is responsible for passing a thread-safe pointer.
unsafe impl Send for CallbackState {}
unsafe impl Sync for CallbackState {}

/// Opaque handle returned to Swift. Boxed and freed by `relay_core_free`.
pub struct RelayCore {
    core: Core,
    runtime: Runtime,
    listener: Mutex<Option<JoinHandle<()>>>,
}

/// Create the core for a writable data directory.
///
/// Returns null on error and, when `error_out` is not null, stores a message
/// that must be freed with `relay_string_free`.
#[no_mangle]
pub unsafe extern "C" fn relay_core_new(
    data_dir: *const c_char,
    error_out: *mut *mut c_char,
) -> *mut RelayCore {
    let built = (|| -> Result<RelayCore, CoreError> {
        let dir = read_c_string(data_dir)
            .ok_or_else(|| CoreError::InvalidInput("A data directory is required.".to_owned()))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(CoreError::Io)?;
        let core = Core::new(dir)?;
        Ok(RelayCore {
            core,
            runtime,
            listener: Mutex::new(None),
        })
    })();

    match built {
        Ok(core) => Box::into_raw(Box::new(core)),
        Err(error) => {
            if let Some(out) = error_out.as_mut() {
                *out = into_c_string(error.to_string());
            }
            std::ptr::null_mut()
        }
    }
}

/// Release the core and all of its background work.
#[no_mangle]
pub unsafe extern "C" fn relay_core_free(core: *mut RelayCore) {
    if !core.is_null() {
        drop(Box::from_raw(core));
    }
}

/// Free a string returned by this library.
#[no_mangle]
pub unsafe extern "C" fn relay_string_free(value: *mut c_char) {
    if !value.is_null() {
        drop(CString::from_raw(value));
    }
}

/// Protocol version understood by this core.
#[no_mangle]
pub extern "C" fn relay_core_version() -> *const c_char {
    const VERSION: &str = "1\0";
    VERSION.as_ptr() as *const c_char
}

/// Register the JSON event callback. The listener thread stops when the core
/// is freed or when the callback is set to null.
#[no_mangle]
pub unsafe extern "C" fn relay_core_set_event_callback(
    core: *mut RelayCore,
    callback: Option<RelayEventCallback>,
    ctx: *mut c_void,
) {
    let Some(core) = core.as_ref() else {
        return;
    };
    let mut guard = match core.listener.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    *guard = None;

    let Some(callback) = callback else {
        return;
    };

    let mut receiver = core.core.subscribe();
    let state = CallbackState {
        callback,
        ctx: ctx as usize,
    };

    *guard = std::thread::Builder::new()
        .name("relay-events".to_owned())
        .spawn(move || loop {
            match receiver.blocking_recv() {
                Ok(event) => {
                    let Ok(text) = serde_json::to_string(&event) else {
                        continue;
                    };
                    let Ok(text) = CString::new(text) else {
                        continue;
                    };
                    unsafe { (state.callback)(state.ctx as *mut c_void, text.as_ptr()) };
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        })
        .ok();
}

/// Run one core method. `args_json` is a JSON object; `null` is allowed.
///
/// Returns a JSON envelope: `{"ok":true,"data":...}` or
/// `{"ok":false,"error":"..."}`. Free the result with `relay_string_free`.
/// This call blocks, so call it from a background queue in Swift.
#[no_mangle]
pub unsafe extern "C" fn relay_core_call(
    core: *mut RelayCore,
    method: *const c_char,
    args_json: *const c_char,
) -> *mut c_char {
    let Some(core) = core.as_ref() else {
        return into_c_string(envelope_error("The core is not open."));
    };
    let method = read_c_string(method).unwrap_or_default();
    let args = read_c_string(args_json).unwrap_or_else(|| "{}".to_owned());
    let envelope = match core.dispatch(&method, &args) {
        Ok(data) => json!({ "ok": true, "data": data }).to_string(),
        Err(error) => envelope_error(&error.to_string()),
    };
    into_c_string(envelope)
}

impl RelayCore {
    fn dispatch(&self, method: &str, args: &str) -> Result<Value, CoreError> {
        let args: Value = if args.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(args)?
        };
        let core = self.core.clone();

        self.runtime.block_on(async move {
            match method {
                "bootstrap" => to_value(core.bootstrap().await),
                "configure" => {
                    let server_url = string_arg(&args, "serverUrl")?;
                    to_value(core.configure(&server_url).await?)
                }
                "session" => to_value(core.session().await),
                "signIn" => {
                    let request: SignInRequest = serde_json::from_value(args.clone())?;
                    to_value(core.sign_in(request).await?)
                }
                "signOut" => {
                    core.sign_out().await?;
                    Ok(json!(null))
                }
                "connect" => {
                    core.connect();
                    Ok(json!(true))
                }
                "rooms" => to_value(core.rooms().await),
                "refreshRooms" => to_value(core.refresh_rooms().await?),
                "createRoom" => {
                    let request: CreateRoomRequest = serde_json::from_value(args.clone())?;
                    to_value(core.create_room(request).await?)
                }
                "joinRoom" => {
                    let code = string_arg(&args, "code")?;
                    to_value(core.join_room(&code).await?)
                }
                "openRoom" => {
                    let room_id = string_arg(&args, "roomId")?;
                    to_value(core.open_room(&room_id).await?)
                }
                "loadOlder" => {
                    let room_id = string_arg(&args, "roomId")?;
                    to_value(core.load_older(&room_id).await?)
                }
                "members" => {
                    let room_id = string_arg(&args, "roomId")?;
                    to_value(core.members(&room_id).await)
                }
                "sendMessage" => {
                    let room_id = string_arg(&args, "roomId")?;
                    let body = string_arg(&args, "body")?;
                    let reply_to = optional_string(&args, "replyTo");
                    to_value(
                        core.send_message(&room_id, &body, reply_to.as_deref())
                            .await?,
                    )
                }
                "retryMessage" => {
                    let room_id = string_arg(&args, "roomId")?;
                    let client_msg_id = string_arg(&args, "clientMsgId")?;
                    to_value(core.retry_message(&room_id, &client_msg_id).await?)
                }
                "sendTyping" => {
                    let room_id = string_arg(&args, "roomId")?;
                    let typing = bool_arg(&args, "typing", true);
                    core.send_typing(&room_id, typing).await;
                    Ok(json!(true))
                }
                "callState" => to_value(core.call_state().await),
                "startCall" => {
                    let room_id = string_arg(&args, "roomId")?;
                    let video = bool_arg(&args, "video", false);
                    to_value(core.start_call(&room_id, video).await?)
                }
                "callAction" => {
                    let call_id = optional_string(&args, "callId").unwrap_or_default();
                    let action: CallAction =
                        serde_json::from_value(args.get("action").cloned().unwrap_or(Value::Null))?;
                    to_value(core.apply_call_action(&call_id, action).await?)
                }
                "sendCallSignal" => {
                    let signal: CallSignal =
                        serde_json::from_value(args.get("signal").cloned().unwrap_or(Value::Null))?;
                    core.send_call_signal(signal).await?;
                    Ok(json!(true))
                }
                "sendWebrtcSignal" => {
                    let kind: CallSignalKind =
                        serde_json::from_value(args.get("kind").cloned().unwrap_or(Value::Null))?;
                    let payload = string_arg(&args, "payload")?;
                    core.send_webrtc_signal(kind, &payload).await?;
                    Ok(json!(true))
                }
                "protocolVersion" => Ok(json!(PROTOCOL_VERSION)),
                other => Err(CoreError::InvalidInput(format!("Unknown method: {other}"))),
            }
        })
    }
}

fn to_value<T: Serialize>(value: T) -> Result<Value, CoreError> {
    Ok(serde_json::to_value(value)?)
}

fn envelope_error(message: &str) -> String {
    json!({ "ok": false, "error": message }).to_string()
}

fn string_arg(args: &Value, key: &str) -> Result<String, CoreError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(|value| value.to_owned())
        .ok_or_else(|| CoreError::InvalidInput(format!("Missing argument: {key}")))
}

fn optional_string(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
}

fn bool_arg(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

unsafe fn read_c_string(value: *const c_char) -> Option<String> {
    if value.is_null() {
        return None;
    }
    CStr::from_ptr(value).to_str().ok().map(str::to_owned)
}

fn into_c_string(value: String) -> *mut c_char {
    let cleaned = value.replace('\0', "");
    CString::new(cleaned)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}
