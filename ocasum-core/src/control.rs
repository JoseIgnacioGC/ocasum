#![forbid(unsafe_code)]

use crate::config::app_data_dir;
use crate::error::{CoreResult, OcasumError};
use crate::win32::current_user_sid_string;
use interprocess::local_socket::traits::{ListenerExt as _, Stream as _};
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Stream, ToNsName};
use interprocess::os::windows::local_socket::ListenerOptionsExt;
use interprocess::os::windows::security_descriptor::SecurityDescriptor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use widestring::U16CString;

fn pipe_suffix() -> Option<String> {
    let custom = std::env::var_os("OCASUM_DATA_DIR")?;
    if custom.is_empty() {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    app_data_dir().to_string_lossy().to_ascii_lowercase().hash(&mut hasher);
    Some(format!("-{:08x}", hasher.finish() as u32))
}

pub fn daemon_pipe_name() -> String {
    match pipe_suffix() {
        Some(sfx) => format!("ocasum-daemon-ctl{sfx}"),
        None => String::from("ocasum-daemon-ctl"),
    }
}

pub fn ui_pipe_name() -> String {
    match pipe_suffix() {
        Some(sfx) => format!("ocasum-ui-ctl{sfx}"),
        None => String::from("ocasum-ui-ctl"),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlRequest {
    pub id: u64,
    pub op: ControlOp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlOp {
    Ping,
    AgentManifest,
    Status,
    ConfigGet,
    ConfigSchema,
    ConfigValidate {
        patch: Value,
    },
    ConfigPatch {
        patch: Value,
    },
    Action {
        name: String,
        #[serde(default)]
        minutes: Option<u32>,
    },
    ScheduleNext,
    MonitorsList,
    CursorsList,
    #[cfg(feature = "dev-control")]
    DevSnapshot,
    #[cfg(feature = "dev-control")]
    DevSimulateEvent {
        event: String,
        #[serde(default)]
        value: Option<Value>,
    },
    #[cfg(feature = "dev-control")]
    DevUiNav {
        page: String,
    },
    #[cfg(feature = "dev-control")]
    DevUiAction {
        action: String,
        #[serde(default)]
        value: Option<Value>,
    },
    #[cfg(feature = "dev-control")]
    DevSubscribe,
    #[cfg(feature = "dev-control")]
    DevPerfFlush,
}

impl ControlOp {
    pub fn name(&self) -> &'static str {
        match self {
            ControlOp::Ping => "ping",
            ControlOp::AgentManifest => "agent_manifest",
            ControlOp::Status => "status",
            ControlOp::ConfigGet => "config_get",
            ControlOp::ConfigSchema => "config_schema",
            ControlOp::ConfigValidate { .. } => "config_validate",
            ControlOp::ConfigPatch { .. } => "config_patch",
            ControlOp::Action { .. } => "action",
            ControlOp::ScheduleNext => "schedule_next",
            ControlOp::MonitorsList => "monitors_list",
            ControlOp::CursorsList => "cursors_list",
            #[cfg(feature = "dev-control")]
            ControlOp::DevSnapshot => "dev_snapshot",
            #[cfg(feature = "dev-control")]
            ControlOp::DevSimulateEvent { .. } => "dev_simulate_event",
            #[cfg(feature = "dev-control")]
            ControlOp::DevUiNav { .. } => "dev_ui_nav",
            #[cfg(feature = "dev-control")]
            ControlOp::DevUiAction { .. } => "dev_ui_action",
            #[cfg(feature = "dev-control")]
            ControlOp::DevSubscribe => "dev_subscribe",
            #[cfg(feature = "dev-control")]
            ControlOp::DevPerfFlush => "dev_perf_flush",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlResponse {
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ControlResponse {
    pub fn ok(id: u64, data: Value) -> Self {
        Self {
            id,
            ok: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(id: u64, msg: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            data: None,
            error: Some(msg.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlEvent {
    pub ts_epoch: u64,
    pub source: String,
    pub kind: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Clone, Default)]
pub struct EventHub {
    subscribers: Arc<Mutex<Vec<Stream>>>,
}

impl EventHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_subscriber(&self, stream: Stream) {
        if let Ok(mut list) = self.subscribers.lock() {
            list.push(stream);
        }
    }

    pub fn publish(&self, source: &str, kind: &str, data: Value) {
        let Ok(mut list) = self.subscribers.lock() else {
            return;
        };
        if list.is_empty() {
            return;
        }
        let ts_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let evt = ControlEvent {
            ts_epoch,
            source: source.to_string(),
            kind: kind.to_string(),
            data,
        };
        let Ok(mut line) = serde_json::to_string(&evt) else {
            return;
        };
        line.push('\n');
        let bytes = line.as_bytes();
        list.retain_mut(|stream| stream.write_all(bytes).and_then(|_| stream.flush()).is_ok());
    }
}

fn build_user_security_descriptor() -> Option<SecurityDescriptor> {
    let sid = current_user_sid_string()?;
    let sddl = format!("D:(A;;GA;;;{sid})(A;;GA;;;SY)");
    let wide = U16CString::from_str(sddl).ok()?;
    SecurityDescriptor::deserialize(&wide).ok()
}

pub fn spawn_pipe_server<F>(
    pipe_name: String,
    event_hub: EventHub,
    handler: F,
) -> CoreResult<()>
where
    F: Fn(ControlRequest) -> ControlResponse + Send + Sync + 'static,
{
    let ns_name = pipe_name
        .as_str()
        .to_ns_name::<GenericNamespaced>()
        .map_err(|e| OcasumError::Control(e.to_string()))?;
    let mut opts = ListenerOptions::new().name(ns_name);
    if let Some(sd) = build_user_security_descriptor() {
        opts = opts.security_descriptor(sd);
    }
    let listener = opts
        .create_sync()
        .map_err(|e| OcasumError::Control(format!("failed to bind pipe '{pipe_name}': {e}")))?;

    let handler = Arc::new(handler);
    thread::Builder::new()
        .name(format!("ctl-{}", pipe_name))
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(stream) = conn else {
                    continue;
                };
                let handler_c = handler.clone();
                let hub_c = event_hub.clone();
                let _ = thread::Builder::new()
                    .name(String::from("ctl-conn"))
                    .spawn(move || {
                        handle_client_stream(stream, hub_c, handler_c);
                    });
            }
        })
        .map_err(|e| OcasumError::Control(format!("failed to spawn pipe listener: {e}")))?;
    Ok(())
}

fn handle_client_stream<F>(stream: Stream, _event_hub: EventHub, handler: Arc<F>)
where
    F: Fn(ControlRequest) -> ControlResponse + Send + Sync + 'static,
{
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req = match serde_json::from_str::<ControlRequest>(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = ControlResponse::err(0, format!("invalid request JSON: {e}"));
                let _ = write_response(reader.get_mut(), &resp);
                continue;
            }
        };
        #[cfg(feature = "dev-control")]
        if matches!(req.op, ControlOp::DevSubscribe) {
            let ack = ControlResponse::ok(req.id, serde_json::json!({ "subscribed": true }));
            if write_response(reader.get_mut(), &ack).is_ok() {
                let stream = reader.into_inner();
                _event_hub.add_subscriber(stream);
            }
            return;
        }
        let resp = handler(req);
        if write_response(reader.get_mut(), &resp).is_err() {
            break;
        }
    }
}

fn write_response(stream: &mut Stream, resp: &ControlResponse) -> std::io::Result<()> {
    let mut out = serde_json::to_string(resp).map_err(std::io::Error::other)?;
    out.push('\n');
    stream.write_all(out.as_bytes())?;
    stream.flush()
}

pub fn send_request(pipe_name: &str, op: ControlOp) -> CoreResult<ControlResponse> {
    let ns_name = pipe_name
        .to_ns_name::<GenericNamespaced>()
        .map_err(|e| OcasumError::Control(e.to_string()))?;
    let mut stream = Stream::connect(ns_name)
        .map_err(|e| OcasumError::Control(format!("failed to connect pipe '{pipe_name}': {e}")))?;
    let req = ControlRequest { id: 1, op };
    let mut payload = serde_json::to_string(&req)
        .map_err(|e| OcasumError::Control(e.to_string()))?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| OcasumError::Control(format!("failed to write request: {e}")))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| OcasumError::Control(format!("failed to read response: {e}")))?;
    serde_json::from_str::<ControlResponse>(line.trim())
        .map_err(|e| OcasumError::Control(format!("invalid response JSON: {e}")))
}

pub fn subscribe_events<F>(pipe_name: &str, mut on_event: F) -> CoreResult<()>
where
    F: FnMut(ControlEvent) -> bool,
{
    let ns_name = pipe_name
        .to_ns_name::<GenericNamespaced>()
        .map_err(|e| OcasumError::Control(e.to_string()))?;
    let mut stream = Stream::connect(ns_name)
        .map_err(|e| OcasumError::Control(format!("failed to connect pipe '{pipe_name}': {e}")))?;
    let req_json = serde_json::json!({
        "id": 1,
        "op": { "type": "dev_subscribe" }
    });
    let mut payload = serde_json::to_string(&req_json)
        .map_err(|e| OcasumError::Control(e.to_string()))?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| OcasumError::Control(format!("failed to write subscribe: {e}")))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| OcasumError::Control(format!("failed to read ack: {e}")))?;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if let Ok(evt) = serde_json::from_str::<ControlEvent>(line.trim())
                    && !on_event(evt)
                {
                    break;
                }
            }
        }
    }
    Ok(())
}
