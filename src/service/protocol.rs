use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::ClientConfig;
use crate::service::model::{ProcessRecord, SessionView};

pub const UI_PIPE_PREFIX: &str = "HGameInject.Configurator";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", content = "payload", rename_all = "camelCase")]
pub enum ConfiguratorRequest {
    State,
    Client,
    Processes {
        force: bool,
    },
    Attach {
        processId: u32,
    },
    Detach,
    ToggleModule {
        name: String,
        enabled: bool,
    },
    SetModuleConfig {
        name: String,
        key: String,
        value: Value,
    },
    UpdateClient {
        config: ClientConfig,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "camelCase")]
pub enum ConfiguratorResponse {
    State(SessionView),
    Client(ClientConfig),
    Processes(Vec<ProcessRecord>),
    Ack,
    Error {
        message: String,
    },
}

pub fn ui_pipe_name(process_id: u32) -> String {
    format!(r"\\.\pipe\{UI_PIPE_PREFIX}-{process_id}")
}

pub fn decode_request(line: &str) -> Option<ConfiguratorRequest> {
    serde_json::from_str(line.trim()).ok()
}

pub fn encode_request(request: &ConfiguratorRequest) -> String {
    serde_json::to_string(request).unwrap_or_else(|_| "{}".to_owned())
}

pub fn encode_response(response: &ConfiguratorResponse) -> String {
    serde_json::to_string(response).unwrap_or_else(|_| {
        r#"{"kind":"error","payload":{"message":"serialization failed"}}"#.to_owned()
    })
}

pub fn decode_response(line: &str) -> Option<ConfiguratorResponse> {
    serde_json::from_str(line.trim()).ok()
}
