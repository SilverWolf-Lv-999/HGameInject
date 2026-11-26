use std::sync::Arc;

use crate::service::protocol::{
    ConfiguratorRequest, ConfiguratorResponse, decode_request, encode_response,
};
use crate::service::session::Session;
use crate::utility::host::HostResult;
use crate::utility::pipe;

const REQUEST_TIMEOUT_MILLISECONDS: u32 = 10000;

pub fn serve(session: Arc<Session>, pipe_name: &str) -> HostResult<()> {
    loop {
        let server = match pipe::create_server(pipe_name) {
            Ok(server) => server,
            Err(error) => {
                eprintln!("configurator pipe create failed: {error}");
                std::thread::sleep(std::time::Duration::from_millis(250));
                continue;
            }
        };
        if !matches!(pipe::wait_for_client(&server), Ok(true)) {
            continue;
        }
        let line = match server.read_line(REQUEST_TIMEOUT_MILLISECONDS) {
            Ok(line) => line,
            Err(_) => continue,
        };
        let request = decode_request(&line).unwrap_or(ConfiguratorRequest::State);
        let (response, shutdown) = handle(&session, request);
        let _ = server.write_line(&encode_response(&response));
        if shutdown {
            break;
        }
    }
    Ok(())
}

fn handle(session: &Arc<Session>, request: ConfiguratorRequest) -> (ConfiguratorResponse, bool) {
    match request {
        ConfiguratorRequest::State => {
            session.refresh();
            (ConfiguratorResponse::State(session.view()), false)
        }
        ConfiguratorRequest::Client => (ConfiguratorResponse::Client(session.client()), false),
        ConfiguratorRequest::Processes { force } => match session.list_processes(force) {
            Ok(processes) => (ConfiguratorResponse::Processes(processes), false),
            Err(message) => (ConfiguratorResponse::Error { message }, false),
        },
        ConfiguratorRequest::Attach { processId } => match session.attach(processId) {
            Ok(()) => (ConfiguratorResponse::Ack, false),
            Err(message) => (ConfiguratorResponse::Error { message }, false),
        },
        ConfiguratorRequest::Detach => {
            session.detach();
            (ConfiguratorResponse::Ack, false)
        }
        ConfiguratorRequest::ToggleModule { name, enabled } => {
            match session.toggle(&name, enabled) {
                Ok(()) => (ConfiguratorResponse::Ack, false),
                Err(message) => (ConfiguratorResponse::Error { message }, false),
            }
        }
        ConfiguratorRequest::SetModuleConfig { name, key, value } => {
            match session.set_config(&name, &key, value) {
                Ok(()) => (ConfiguratorResponse::Ack, false),
                Err(message) => (ConfiguratorResponse::Error { message }, false),
            }
        }
        ConfiguratorRequest::UpdateClient { config } => match session.update_client(config) {
            Ok(config) => (ConfiguratorResponse::Client(config), false),
            Err(message) => (ConfiguratorResponse::Error { message }, false),
        },
        ConfiguratorRequest::Shutdown => (ConfiguratorResponse::Ack, true),
    }
}
