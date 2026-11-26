use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use hgameinject::config::ClientConfig;
use hgameinject::service::model::{ProcessRecord, SessionView};
use naui::Sender as UiSender;
use serde_json::Value;

use crate::client::ConfiguratorClient;

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(200);

pub enum WorkerCommand {
    Refresh,
    Scan,
    Attach(u32),
    Detach,
    Toggle {
        name: String,
        enabled: bool,
    },
    SetConfig {
        name: String,
        key: String,
        value: Value,
    },
    SaveClient(ClientConfig),
    Shutdown,
}

pub enum WorkerEvent {
    Client(ClientConfig),
    State(SessionView),
    Processes(Vec<ProcessRecord>),
    Error(String),
    Notice(String),
}

pub struct WorkerHandle {
    sender: Sender<WorkerCommand>,
    stop: Arc<AtomicBool>,
}

impl WorkerHandle {
    pub fn start(
        client: ConfiguratorClient,
        sink: UiSender<WorkerEvent>,
        receiver: Receiver<WorkerCommand>,
        sender: Sender<WorkerCommand>,
    ) -> WorkerHandle {
        let stop = Arc::new(AtomicBool::new(false));
        let workerStop = Arc::clone(&stop);
        thread::Builder::new()
            .name("HGameInject-Configurator".to_owned())
            .spawn(move || run(client, receiver, sink, workerStop))
            .ok();
        WorkerHandle { sender, stop }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

fn run(
    client: ConfiguratorClient,
    receiver: Receiver<WorkerCommand>,
    sink: UiSender<WorkerEvent>,
    stop: Arc<AtomicBool>,
) {
    let mut refreshInterval = Duration::from_secs(8);
    let mut nextRefresh = Instant::now();
    let mut lastError = String::new();
    if let Ok(config) = client.client() {
        refreshInterval = Duration::from_secs(config.refreshIntervalSeconds.clamp(1, 600));
        let _ = sink.send(WorkerEvent::Client(config));
    }
    if let Ok(processes) = client.processes(true) {
        let _ = sink.send(WorkerEvent::Processes(processes));
    }
    while !stop.load(Ordering::Acquire) {
        if Instant::now() >= nextRefresh {
            match client.state() {
                Ok(state) => {
                    lastError.clear();
                    let _ = sink.send(WorkerEvent::State(state));
                }
                Err(error) => {
                    if error != lastError {
                        lastError = error.clone();
                        let _ = sink.send(WorkerEvent::Error(error));
                    }
                }
            }
            nextRefresh = Instant::now() + refreshInterval;
        }
        match receiver.recv_timeout(WORKER_POLL_INTERVAL) {
            Ok(WorkerCommand::Refresh) => {
                if let Err(error) = emit_state(&client, &sink) {
                    let _ = sink.send(WorkerEvent::Error(error));
                }
            }
            Ok(WorkerCommand::Scan) => match client.processes(true) {
                Ok(processes) => {
                    let _ = sink.send(WorkerEvent::Processes(processes));
                }
                Err(error) => {
                    let _ = sink.send(WorkerEvent::Error(error));
                }
            },
            Ok(WorkerCommand::Attach(processId)) => {
                if let Err(error) = client.attach(processId) {
                    let _ = sink.send(WorkerEvent::Error(error));
                } else {
                    let _ = sink.send(WorkerEvent::Notice(format!("正在注入 PID {processId}")));
                    let _ = emit_state(&client, &sink);
                }
            }
            Ok(WorkerCommand::Detach) => {
                if let Err(error) = client.detach() {
                    let _ = sink.send(WorkerEvent::Error(error));
                } else {
                    let _ = sink.send(WorkerEvent::Notice("已断开目标进程".to_owned()));
                    let _ = emit_state(&client, &sink);
                }
            }
            Ok(WorkerCommand::Toggle { name, enabled }) => {
                if let Err(error) = client.toggle(&name, enabled) {
                    let _ = sink.send(WorkerEvent::Error(error));
                } else {
                    let _ = emit_state(&client, &sink);
                }
            }
            Ok(WorkerCommand::SetConfig { name, key, value }) => {
                if let Err(error) = client.set_config(&name, &key, value) {
                    let _ = sink.send(WorkerEvent::Error(error));
                } else {
                    let _ = emit_state(&client, &sink);
                }
            }
            Ok(WorkerCommand::SaveClient(config)) => match client.update_client(config) {
                Ok(config) => {
                    refreshInterval =
                        Duration::from_secs(config.refreshIntervalSeconds.clamp(1, 600));
                    let _ = sink.send(WorkerEvent::Client(config));
                    let _ = sink.send(WorkerEvent::Notice("客户端配置已保存".to_owned()));
                    if let Ok(processes) = client.processes(true) {
                        let _ = sink.send(WorkerEvent::Processes(processes));
                    }
                }
                Err(error) => {
                    let _ = sink.send(WorkerEvent::Error(error));
                }
            },
            Ok(WorkerCommand::Shutdown) => break,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = client.shutdown();
}

fn emit_state(client: &ConfiguratorClient, sink: &UiSender<WorkerEvent>) -> Result<(), String> {
    let state = client.state()?;
    let _ = sink.send(WorkerEvent::State(state));
    Ok(())
}
