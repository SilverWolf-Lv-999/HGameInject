#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)]

mod client;
mod pages;
mod runtime;
mod ui;
mod worker;

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let pipeName = argument_value(&arguments, "--pipe")
        .unwrap_or_else(|| hgameinject::service::protocol::ui_pipe_name(std::process::id()));
    if let Err(error) = ui::run_ui(pipeName) {
        eprintln!("HGameInject Configurator failed: {error}");
        std::process::exit(1);
    }
}

fn argument_value(arguments: &[String], name: &str) -> Option<String> {
    let position = arguments.iter().position(|argument| argument == name)?;
    arguments.get(position + 1).cloned()
}
