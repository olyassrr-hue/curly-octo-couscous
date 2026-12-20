use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::Mutex,
    thread::JoinHandle,
};

use serde::Serialize;
use serde_json::{json, Value};
use tokio::runtime::Runtime;

use crate::{
    client::{AppleSignInRequest, PasswordResetRequest, PasswordUpdateRequest, SignInRequest},
    error::CoreError,
    model::CreateRoomRequest,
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
            .ok_or_else(|| CoreError::invalid("A data directory is required."))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(CoreError::Io)?;
        let core = Core::new(dir.into())?;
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
    const VERSION: &str = "5\0";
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
                    let project_url = string_arg(&args, "projectUrl")?;
                    let anon_key = string_arg(&args, "anonKey")?;
                    to_value(core.configure(&project_url, &anon_key).await?)
                }
                "session" => to_value(core.session().await),
                "signIn" => {
                    let request: SignInRequest = serde_json::from_value(args.clone())?;
                    to_value(core.sign_in(request).await?)
                }
                "signInWithApple" => {
                    let request: AppleSignInRequest = serde_json::from_value(args.clone())?;
                    to_value(core.sign_in_with_apple(request).await?)
                }
                "signOut" => {
                    core.sign_out().await?;
                    Ok(json!(null))
                }
                "requestPasswordReset" => {
                    let request: PasswordResetRequest = serde_json::from_value(args.clone())?;
                    to_value(core.request_password_reset(request).await?)
                }
                "resetPassword" => {
                    let request: PasswordUpdateRequest = serde_json::from_value(args.clone())?;
                    to_value(core.reset_password(request).await?)
                }
                "rooms" => to_value(core.rooms()),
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
                    to_value(core.members(&room_id))
                }
                "sendMessage" => {
                    let room_id = string_arg(&args, "roomId")?;
                    let body = string_arg(&args, "body")?;
                    to_value(core.send_message(&room_id, &body).await?)
                }
                "retryMessage" => {
                    let room_id = string_arg(&args, "roomId")?;
                    let client_msg_id = string_arg(&args, "clientMsgId")?;
                    to_value(core.retry_message(&room_id, &client_msg_id).await?)
                }
                "sendMedia" => {
                    let room_id = string_arg(&args, "roomId")?;
                    let kind = string_arg(&args, "kind")?;
                    let file_path = string_arg(&args, "filePath")?;
                    let content_type = string_arg(&args, "contentType")?;
                    let duration_ms = args
                        .get("durationMs")
                        .and_then(Value::as_i64)
                        .map(|value| value as i32);
                    let media_name = args.get("mediaName").and_then(Value::as_str);
                    to_value(
                        core.send_media(
                            &room_id,
                            &kind,
                            &file_path,
                            &content_type,
                            duration_ms,
                            media_name,
                        )
                        .await?,
                    )
                }
                "mediaUrl" => {
                    let media_path = string_arg(&args, "mediaPath")?;
                    to_value(core.media_url(&media_path).await?)
                }
                "protocolVersion" => Ok(json!(PROTOCOL_VERSION)),
                other => Err(CoreError::invalid(format!("Unknown method: {other}"))),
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
        .ok_or_else(|| CoreError::invalid(format!("Missing argument: {key}")))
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
