use crate::protocol::{Request, Response, decode_response, pipe_name};
use crate::utility::host::HostResult;
use crate::utility::pipe;

const CONNECT_TIMEOUT_MILLISECONDS: u32 = 2500;
const RESPONSE_TIMEOUT_MILLISECONDS: u32 = 5000;

pub struct BridgeClient {
    pub pipeName: String,
}

impl BridgeClient {
    pub fn new(process_id: u32) -> BridgeClient {
        BridgeClient {
            pipeName: pipe_name(process_id),
        }
    }

    pub fn call(&self, request: &Request) -> HostResult<Response> {
        let connection =
            pipe::open_client(&self.pipeName, CONNECT_TIMEOUT_MILLISECONDS)?;
        let payload =
            serde_json::to_string(request).unwrap_or_else(|_| "{}".to_owned());
        let line = connection
            .write_line(&payload)
            .and_then(|_| connection.read_line(RESPONSE_TIMEOUT_MILLISECONDS))?;
        decode_response(&line).ok_or_else(|| "malformed response".to_owned())
    }

    pub fn toggle(&self, name: &str, enabled: bool) -> HostResult<Response> {
        self.call(&Request::Toggle {
            name: name.to_owned(),
            enabled,
        })
    }

    pub fn set_config(
        &self,
        name: &str,
        key: &str,
        value: serde_json::Value,
    ) -> HostResult<Response> {
        self.call(&Request::SetConfig {
            name: name.to_owned(),
            key: key.to_owned(),
            value,
        })
    }

    pub fn snapshot(&self) -> HostResult<Response> {
        self.call(&Request::Snapshot)
    }

    pub fn ping(&self) -> HostResult<Response> {
        self.call(&Request::Ping)
    }
}
