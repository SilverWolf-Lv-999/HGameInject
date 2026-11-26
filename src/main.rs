#![allow(non_snake_case)]

use std::path::PathBuf;
use std::process::Command;

use hgameinject::config::client::{ClientConfig, config_directory};
use hgameinject::service::protocol::ui_pipe_name;
use hgameinject::service::server;
use hgameinject::service::Session;

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let directory = argument_value(&arguments, "--config-dir")
        .map(PathBuf::from)
        .unwrap_or_else(config_directory);
    if let Err(error) = std::fs::create_dir_all(&directory) {
        eprintln!("cannot create config directory {}: {error}", directory.display());
        std::process::exit(1);
    }
    let mut config = ClientConfig::load(&directory);
    if arguments.iter().any(|argument| argument == "--scan-all") {
        config.targetDirectories.clear();
    }
    println!("HGameInject {}", env!("CARGO_PKG_VERSION"));
    println!("config directory: {}", directory.display());
    if config.targetDirectories.is_empty() {
        println!("target directories: (all processes with a visible window)");
    } else {
        println!("target directories:");
        for entry in &config.targetDirectories {
            println!("  {entry}");
        }
    }
    let pipeName = argument_value(&arguments, "--pipe")
        .unwrap_or_else(|| ui_pipe_name(std::process::id()));
    let session = Session::new(config, directory);
    if !arguments.iter().any(|argument| argument == "--headless") {
        match ui_executable(&arguments) {
            Some(executable) => {
                if let Err(error) = Command::new(&executable)
                    .arg("--pipe")
                    .arg(&pipeName)
                    .spawn()
                {
                    eprintln!(
                        "cannot start configurator {}: {error}",
                        executable.display()
                    );
                }
            }
            None => {
                eprintln!(
                    "configurator executable not found; use --ui <path> or launch the WinUI app manually"
                );
            }
        }
    }
    println!("configurator endpoint: {pipeName}");
    if let Err(error) = server::serve(session, &pipeName) {
        eprintln!("configurator service failed: {error}");
        std::process::exit(1);
    }
}

fn argument_value(arguments: &[String], name: &str) -> Option<String> {
    let position = arguments.iter().position(|argument| argument == name)?;
    arguments.get(position + 1).cloned()
}

fn ui_executable(arguments: &[String]) -> Option<PathBuf> {
    if let Some(path) = argument_value(arguments, "--ui") {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    let directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|parent| parent.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    for name in ["HGameInjectConfigurator.exe", "HGameInject.Configurator.exe"] {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
