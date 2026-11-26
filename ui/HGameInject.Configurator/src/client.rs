use hgameinject::config::ClientConfig;
use hgameinject::service::model::{ProcessRecord, SessionView};
use hgameinject::service::protocol::{
    ConfiguratorRequest, ConfiguratorResponse, decode_response, encode_request,
};
use hgameinject::utility::host::HostResult;
use hgameinject::utility::pipe;
use serde_json::Value;

const CONNECT_TIMEOUT_MILLISECONDS: u32 = 5000;
const RESPONSE_TIMEOUT_MILLISECONDS: u32 = 20000;

#[derive(Clone)]
pub struct ConfiguratorClient {
    pipeName: String,
}

impl ConfiguratorClient {
    pub fn new(pipe_name: String) -> ConfiguratorClient {
        ConfiguratorClient {
            pipeName: pipe_name,
        }
    }

    pub fn state(&self) -> HostResult<SessionView> {
        match self.call(ConfiguratorRequest::State)? {
            ConfiguratorResponse::State(state) => Ok(state),
            ConfiguratorResponse::Error { message } => Err(message),
            _ => Err("配置服务返回了错误的状态响应".to_owned()),
        }
    }

    pub fn client(&self) -> HostResult<ClientConfig> {
        match self.call(ConfiguratorRequest::Client)? {
            ConfiguratorResponse::Client(config) => Ok(config),
            ConfiguratorResponse::Error { message } => Err(message),
            _ => Err("配置服务返回了错误的客户端配置响应".to_owned()),
        }
    }

    pub fn processes(&self, force: bool) -> HostResult<Vec<ProcessRecord>> {
        match self.call(ConfiguratorRequest::Processes { force })? {
            ConfiguratorResponse::Processes(processes) => Ok(processes),
            ConfiguratorResponse::Error { message } => Err(message),
            _ => Err("配置服务返回了错误的进程列表响应".to_owned()),
        }
    }

    pub fn attach(&self, process_id: u32) -> HostResult<()> {
        self.ack(ConfiguratorRequest::Attach {
            processId: process_id,
        })
    }

    pub fn detach(&self) -> HostResult<()> {
        self.ack(ConfiguratorRequest::Detach)
    }

    pub fn toggle(&self, name: &str, enabled: bool) -> HostResult<()> {
        self.ack(ConfiguratorRequest::ToggleModule {
            name: name.to_owned(),
            enabled,
        })
    }

    pub fn set_config(&self, name: &str, key: &str, value: Value) -> HostResult<()> {
        self.ack(ConfiguratorRequest::SetModuleConfig {
            name: name.to_owned(),
            key: key.to_owned(),
            value,
        })
    }

    pub fn update_client(&self, config: ClientConfig) -> HostResult<ClientConfig> {
        match self.call(ConfiguratorRequest::UpdateClient { config })? {
            ConfiguratorResponse::Client(config) => Ok(config),
            ConfiguratorResponse::Error { message } => Err(message),
            _ => Err("配置服务返回了错误的客户端配置响应".to_owned()),
        }
    }

    pub fn shutdown(&self) -> HostResult<()> {
        self.ack(ConfiguratorRequest::Shutdown)
    }

    fn ack(&self, request: ConfiguratorRequest) -> HostResult<()> {
        match self.call(request)? {
            ConfiguratorResponse::Ack => Ok(()),
            ConfiguratorResponse::Error { message } => Err(message),
            _ => Err("配置服务返回了错误的确认响应".to_owned()),
        }
    }

    fn call(&self, request: ConfiguratorRequest) -> HostResult<ConfiguratorResponse> {
        let client = pipe::open_client(&self.pipeName, CONNECT_TIMEOUT_MILLISECONDS)?;
        client.write_line(&encode_request(&request))?;
        let line = client.read_line(RESPONSE_TIMEOUT_MILLISECONDS)?;
        decode_response(&line).ok_or_else(|| "配置服务返回了无效 JSON".to_owned())
    }
}
