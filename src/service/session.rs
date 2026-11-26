use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};

use crate::config::ClientConfig;
use crate::protocol::{Response, SnapshotPayload};
use crate::service::bridge::BridgeClient;
use crate::service::model::{ProcessRecord, SessionView};
use crate::utility::host::HostResult;
use crate::utility::inject::inject_library;
use crate::utility::windows::{ProcessEntry, query_path, scan_processes};

const ATTACH_ATTEMPTS: usize = 40;
const ATTACH_RETRY_DELAY: Duration = Duration::from_millis(250);
const PROCESS_SCAN_COOLDOWN: Duration = Duration::from_millis(750);

pub struct Session {
    client: RwLock<ClientConfig>,
    directory: PathBuf,
    state: Mutex<SessionState>,
    processCache: Mutex<ProcessCache>,
}

struct SessionState {
    attached: bool,
    attaching: bool,
    processId: u32,
    processName: String,
    runtime: String,
    processPath: String,
    message: String,
    snapshot: Option<SnapshotPayload>,
    bridge: Option<Arc<BridgeClient>>,
}

struct ProcessCache {
    scannedAt: Option<Instant>,
    entries: Vec<ProcessRecord>,
}

impl Session {
    pub fn new(client: ClientConfig, directory: PathBuf) -> Arc<Session> {
        Arc::new(Session {
            client: RwLock::new(client),
            directory,
            state: Mutex::new(SessionState {
                attached: false,
                attaching: false,
                processId: 0,
                processName: String::new(),
                runtime: String::new(),
                processPath: String::new(),
                message: "未选择目标进程".to_owned(),
                snapshot: None,
                bridge: None,
            }),
            processCache: Mutex::new(ProcessCache {
                scannedAt: None,
                entries: Vec::new(),
            }),
        })
    }

    pub fn client(&self) -> ClientConfig {
        self.client.read().clone()
    }

    pub fn update_client(&self, mut config: ClientConfig) -> HostResult<ClientConfig> {
        if config.logLevel.trim().is_empty() {
            return Err("日志级别不能为空".to_owned());
        }
        if !(1..=600).contains(&config.refreshIntervalSeconds) {
            return Err("刷新间隔必须在 1 到 600 秒之间".to_owned());
        }
        config.mark_dirty();
        config
            .save(&self.directory)
            .map_err(|error| error.to_string())?;
        config.clear_dirty();
        *self.client.write() = config.clone();
        self.processCache.lock().scannedAt = None;
        Ok(config)
    }

    pub fn list_processes(&self, force: bool) -> HostResult<Vec<ProcessRecord>> {
        let mut cache = self.processCache.lock();
        let now = Instant::now();
        if !force && !cache.entries.is_empty() {
            return Ok(cache.entries.clone());
        }
        if let Some(scannedAt) = cache.scannedAt {
            if now.duration_since(scannedAt) < PROCESS_SCAN_COOLDOWN {
                return Err("扫描过于频繁，请稍后重试".to_owned());
            }
        }
        let client = self.client.read().clone();
        let entries: Vec<ProcessRecord> =
            scan_processes(&client.targetDirectories, &client.windowTitleFilter)
                .into_iter()
                .map(ProcessRecord::from)
                .collect();
        cache.scannedAt = Some(now);
        cache.entries = entries.clone();
        Ok(entries)
    }

    pub fn process_entry(&self, process_id: u32) -> Option<ProcessEntry> {
        crate::utility::windows::process_entry(process_id)
    }

    pub fn view(&self) -> SessionView {
        let state = self.state.lock();
        let modules = state
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.modules.clone())
            .unwrap_or_default();
        SessionView {
            attached: state.attached,
            attaching: state.attaching,
            processId: state.processId,
            processName: state.processName.clone(),
            runtime: state.runtime.clone(),
            processPath: state.processPath.clone(),
            message: state.message.clone(),
            modules,
        }
    }

    pub fn attach(self: &Arc<Session>, process_id: u32) -> HostResult<()> {
        {
            let mut state = self.state.lock();
            if state.attaching {
                return Err("已有正在进行的注入任务".to_owned());
            }
            if state.attached && state.processId == process_id {
                return Ok(());
            }
            state.attaching = true;
            state.message = format!("正在注入 PID {process_id}");
        }
        let session = Arc::clone(self);
        thread::Builder::new()
            .name("HGameInject-Attach".to_owned())
            .spawn(move || session.run_attach(process_id))
            .map_err(|error| {
                let mut state = self.state.lock();
                state.attaching = false;
                state.message = format!("注入线程启动失败: {error}");
                error.to_string()
            })?;
        Ok(())
    }

    fn run_attach(&self, process_id: u32) {
        let result = self.perform_attach(process_id);
        let mut state = self.state.lock();
        state.attaching = false;
        match result {
            Ok(snapshot) => {
                state.attached = true;
                state.processId = snapshot.processId;
                state.processName = snapshot.processName.clone();
                state.runtime = snapshot.runtime.clone();
                state.processPath = query_path(process_id).unwrap_or_default();
                state.message = format!(
                    "已注入 {} ({})",
                    snapshot.processName, snapshot.processId
                );
                state.snapshot = Some(snapshot);
            }
            Err(error) => {
                state.attached = false;
                state.message = error;
                state.runtime.clear();
                state.snapshot = None;
                state.bridge = None;
            }
        }
    }

    fn perform_attach(&self, process_id: u32) -> HostResult<SnapshotPayload> {
        let bridge = Arc::new(BridgeClient::new(process_id));
        let mut injected = false;
        if !matches!(bridge.ping(), Ok(Response::Pong { .. })) {
            let library = self.resolve_library()?;
            inject_library(process_id, &library.to_string_lossy())?;
            injected = true;
        }
        let mut lastError = String::new();
        for _ in 0..ATTACH_ATTEMPTS {
            match bridge.snapshot() {
                Ok(Response::Snapshot(snapshot)) => {
                    self.state.lock().bridge = Some(Arc::clone(&bridge));
                    return Ok(snapshot);
                }
                Ok(Response::Error { message }) => lastError = message,
                Ok(_) => lastError = "模块通道返回了意外响应".to_owned(),
                Err(error) => lastError = error,
            }
            thread::sleep(ATTACH_RETRY_DELAY);
        }
        if injected {
            Err(format!("模块已加载，但控制通道不可达: {lastError}"))
        } else {
            Err(format!("控制通道不可达: {lastError}"))
        }
    }

    fn resolve_library(&self) -> HostResult<PathBuf> {
        let client = self.client.read();
        if !client.dllPath.trim().is_empty() {
            let configured = PathBuf::from(client.dllPath.trim());
            if configured.is_file() {
                return Ok(configured);
            }
            return Err(format!("dllPath 不存在: {}", configured.display()));
        }
        let directory = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(|parent| parent.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        crate::utility::windows::resolve_library(&directory)
    }

    pub fn toggle(&self, name: &str, enabled: bool) -> HostResult<()> {
        let bridge = self.bridge()?;
        match bridge.toggle(name, enabled)? {
            Response::Error { message } => Err(message),
            _ => {
                self.refresh();
                Ok(())
            }
        }
    }

    pub fn set_config(
        &self,
        name: &str,
        key: &str,
        value: serde_json::Value,
    ) -> HostResult<()> {
        let bridge = self.bridge()?;
        match bridge.set_config(name, key, value)? {
            Response::Error { message } => Err(message),
            _ => {
                self.refresh();
                Ok(())
            }
        }
    }

    pub fn refresh(&self) {
        let bridge = match self.state.lock().bridge.clone() {
            Some(bridge) => bridge,
            None => return,
        };
        match bridge.snapshot() {
            Ok(Response::Snapshot(snapshot)) => {
                let mut state = self.state.lock();
                state.attached = true;
                state.processId = snapshot.processId;
                state.runtime = snapshot.runtime.clone();
                state.snapshot = Some(snapshot);
                state.message.clear();
            }
            Ok(Response::Error { message }) => {
                self.state.lock().message = message;
            }
            Ok(_) => {}
            Err(error) => {
                let mut state = self.state.lock();
                state.attached = false;
                state.message = format!("连接已断开: {error}");
                state.snapshot = None;
                state.bridge = None;
            }
        }
    }

    pub fn detach(&self) {
        let mut state = self.state.lock();
        state.attached = false;
        state.attaching = false;
        state.processId = 0;
        state.processName.clear();
        state.runtime.clear();
        state.processPath.clear();
        state.snapshot = None;
        state.bridge = None;
        state.message = "未选择目标进程".to_owned();
    }

    fn bridge(&self) -> HostResult<Arc<BridgeClient>> {
        self.state
            .lock()
            .bridge
            .clone()
            .ok_or_else(|| "当前没有已注入的进程".to_owned())
    }
}
