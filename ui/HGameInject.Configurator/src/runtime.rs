use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use hgameinject::utility::host::HostResult;

use crate::client::ConfiguratorClient;

const BACKEND_START_TIMEOUT: Duration = Duration::from_secs(10);
const BACKEND_RETRY_DELAY: Duration = Duration::from_millis(200);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct BackendProcess {
    child: Child,
}

impl BackendProcess {
    pub fn stop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Drop for BackendProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn ensure_backend(pipe_name: &str) -> HostResult<Option<BackendProcess>> {
    let client = ConfiguratorClient::new(pipe_name.to_owned());
    if client.state().is_ok() {
        return Ok(None);
    }
    let executable = locate_backend()?;
    let mut command = Command::new(executable);
    command
        .arg("--headless")
        .arg("--pipe")
        .arg(pipe_name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
    let child = command
        .spawn()
        .map_err(|error| format!("无法启动 HGameInject 后端: {error}"))?;
    let backend = BackendProcess { child };
    let deadline = Instant::now() + BACKEND_START_TIMEOUT;
    while Instant::now() < deadline {
        if client.state().is_ok() {
            return Ok(Some(backend));
        }
        std::thread::sleep(BACKEND_RETRY_DELAY);
    }
    Err("HGameInject 后端启动超时".to_owned())
}

fn locate_backend() -> HostResult<PathBuf> {
    let current =
        std::env::current_exe().map_err(|error| format!("无法读取当前程序路径: {error}"))?;
    let mut directories = Vec::new();
    let mut directory = current.parent().map(PathBuf::from);
    while let Some(path) = directory {
        directories.push(path.clone());
        directory = path.parent().map(PathBuf::from);
    }
    if let Ok(currentDirectory) = std::env::current_dir() {
        directories.push(currentDirectory.join("target").join("debug"));
        directories.push(currentDirectory.join("target").join("release"));
    }
    for directory in directories {
        let candidate = directory.join("HGameInject.exe");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err("未找到 HGameInject.exe".to_owned())
}
