use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

use hgameinject::service::model::SessionView;
use hgameinject::utility::host::HostResult;
use naui::{
    Align, CloseResponse, Label, Orientation, Padding, Result as NauiResult, Settings, Sizing,
    TextColor, TextStyle, Ui,
};

use crate::client::ConfiguratorClient;
use crate::pages::modules::ModulesPage;
use crate::pages::settings::SettingsPage;
use crate::pages::targets::TargetsPage;
use crate::runtime;
use crate::worker::{WorkerCommand, WorkerEvent, WorkerHandle};

pub fn run_ui(pipe_name: String) -> HostResult<()> {
    let mut backend = runtime::ensure_backend(&pipe_name)?;
    let client = ConfiguratorClient::new(pipe_name);
    let result = naui::run(Settings::new("HGameInject"), move |ui| {
        build_window(ui, client)
            .map_err(|error| naui::Error::new("build HGameInject", error.to_string()))
    });
    if let Some(backend) = backend.as_mut() {
        backend.stop();
    }
    result.map_err(|error| error.to_string())
}

#[derive(Clone)]
struct ConfiguratorApp(Rc<AppInner>);

struct AppInner {
    status: Label,
    detail: Label,
    notice: Label,
    targets: TargetsPage,
    modules: ModulesPage,
    settings: SettingsPage,
    worker: RefCell<Option<WorkerHandle>>,
}

fn build_window(ui: &Ui, client: ConfiguratorClient) -> NauiResult<()> {
    let window = ui.window("HGameInject", 1180.0, 800.0)?;
    window.set_min_size(980.0, 680.0);

    let root = ui.stack(Orientation::Vertical)?;
    root.set_spacing(10.0);
    root.set_padding(Padding::all(18.0));
    root.set_sizing(Sizing::fill());
    root.set_align(Align::Start);

    let title = ui.label("HGameInject")?;
    title.set_style(TextStyle::Title);
    let subtitle = ui.label("目标注入、模块调整和客户端配置")?;
    subtitle.set_color(TextColor::Secondary);

    let status = ui.label("等待配置服务")?;
    status.set_style(TextStyle::Heading);
    let detail = ui.label("")?;
    detail.set_color(TextColor::Secondary);
    let refresh = ui.button("刷新状态")?;
    let toolbar = ui.stack(Orientation::Horizontal)?;
    toolbar.set_spacing(10.0);
    toolbar.set_sizing(Sizing::fill_width());
    toolbar.set_align(Align::Start);
    toolbar.append(&status);
    toolbar.append(&detail);
    toolbar.append(&ui.spacer()?);
    toolbar.append(&refresh);

    let (commands, workerCommands) = mpsc::channel();
    let targets = TargetsPage::new(ui, commands.clone())?;
    let modules = ModulesPage::new(ui, commands.clone())?;
    let settings = SettingsPage::new(ui, commands.clone())?;
    let tabs = ui.tabs()?;
    tabs.set_sizing(Sizing::fill());
    tabs.add_tab("目标进程", &targets.root);
    tabs.add_tab("模块配置", &modules.root);
    tabs.add_tab("客户端设置", &settings.root);

    let notice = ui.label("")?;
    notice.set_color(TextColor::Secondary);
    notice.set_wrap(true);

    root.append(&title);
    root.append(&subtitle);
    root.append(&toolbar);
    root.append(&tabs);
    root.append(&notice);
    window.set_child(&root);

    let app = ConfiguratorApp(Rc::new(AppInner {
        status,
        detail,
        notice,
        targets,
        modules,
        settings,
        worker: RefCell::new(None),
    }));
    let refreshCommands = commands.clone();
    refresh.on_click(move || {
        let _ = refreshCommands.send(WorkerCommand::Refresh);
    });
    let closeCommands = commands.clone();
    window.on_close_request(move || {
        let _ = closeCommands.send(WorkerCommand::Shutdown);
        CloseResponse::Close
    });

    let tasks = ui.tasks();
    let eventApp = app.clone();
    let eventUi = ui.clone();
    let sink = tasks.channel(move |event| eventApp.apply_event(&eventUi, event));
    let worker = WorkerHandle::start(client, sink, workerCommands, commands);
    *app.0.worker.borrow_mut() = Some(worker);
    window.show();
    Ok(())
}

impl ConfiguratorApp {
    fn apply_event(&self, ui: &Ui, event: WorkerEvent) {
        match event {
            WorkerEvent::Client(config) => {
                self.0.settings.apply_client(config);
                self.0.settings.save_finished();
            }
            WorkerEvent::State(state) => self.apply_state(ui, state),
            WorkerEvent::Processes(processes) => {
                self.0.targets.apply_processes(processes);
            }
            WorkerEvent::Error(message) => {
                self.0.notice.set_color(TextColor::Danger);
                self.0.notice.set_text(&message);
                self.0.settings.save_finished();
            }
            WorkerEvent::Notice(message) => {
                self.0.notice.set_color(TextColor::Secondary);
                self.0.notice.set_text(&message);
            }
        }
    }

    fn apply_state(&self, ui: &Ui, state: SessionView) {
        self.0.targets.apply_state(&state);
        if let Err(error) = self.0.modules.apply_state(ui, &state) {
            self.0.notice.set_color(TextColor::Danger);
            self.0.notice.set_text(&error.to_string());
        }
        if state.attached {
            self.0.status.set_color(TextColor::Success);
            self.0
                .status
                .set_text(&format!("已注入 {}", state.processName));
            self.0
                .detail
                .set_text(&format!("{}  ·  PID {}", state.runtime, state.processId));
            self.0.notice.set_color(TextColor::Secondary);
            self.0.notice.set_text(&state.processPath);
        } else if state.attaching {
            self.0.status.set_color(TextColor::Warning);
            self.0.status.set_text("正在注入");
            self.0.detail.set_text(&state.message);
        } else {
            self.0.status.set_color(TextColor::Secondary);
            self.0.status.set_text("未注入");
            self.0.detail.set_text(&state.message);
        }
    }
}
