use std::cell::RefCell;
use std::sync::mpsc::Sender;

use hgameinject::config::ClientConfig;
use naui::{
    Align, Button, ButtonRole, ComboBox, Label, Length, NumberInput, Orientation, Padding, Result,
    Scroll, Sizing, Stack, TextArea, TextColor, TextInput, TextStyle, Toggle, Ui, Widget,
};

use crate::worker::WorkerCommand;

#[derive(Clone)]
pub struct SettingsPage {
    pub root: Scroll,
    current: RefCell<ClientConfig>,
    logLevel: ComboBox,
    debugOutput: Toggle,
    attachConsole: Toggle,
    notifications: Toggle,
    saveOnExit: Toggle,
    dllPath: TextInput,
    targetDirectories: TextArea,
    windowTitleFilter: TextInput,
    refreshInterval: NumberInput,
    saveStatus: Label,
    saveButton: Button,
    commands: Sender<WorkerCommand>,
}

impl SettingsPage {
    pub fn new(ui: &Ui, commands: Sender<WorkerCommand>) -> Result<SettingsPage> {
        let scroll = ui.scroll()?;
        scroll.set_sizing(Sizing::fill());
        let root = ui.stack(Orientation::Vertical)?;
        root.set_spacing(18.0);
        root.set_padding(Padding::all(20.0));
        root.set_align(Align::Start);
        root.set_sizing(Sizing::fill_width());

        let title = ui.label("客户端设置")?;
        title.set_style(TextStyle::Title);
        let description = ui.label("设置直接写入 ClientConfig.toml。")?;
        description.set_color(TextColor::Secondary);

        let runtimeHeading = section_label(ui, "运行")?;
        let logLevel = ui.combo_box()?;
        logLevel.set_items(&["trace", "debug", "info", "warn", "error"]);
        logLevel.set_sizing(Sizing::new().width(naui::Length::Fixed(220.0)));
        let debugOutput = ui.toggle("调试输出")?;
        let attachConsole = ui.toggle("附加控制台")?;
        let notifications = ui.toggle("通知")?;
        let saveOnExit = ui.toggle("退出时保存")?;

        let injectionHeading = section_label(ui, "注入与扫描")?;
        let dllPath = ui.text_input("")?;
        dllPath.set_placeholder("留空时自动查找程序目录中的 hgameinject.dll");
        dllPath.set_sizing(Sizing::fill_width());
        let targetDirectories = ui.text_area("")?;
        targetDirectories.set_placeholder("每行一个目录，留空表示扫描全部可见窗口进程");
        targetDirectories.set_sizing(
            Sizing::new()
                .width(Length::Fill)
                .height(Length::Fixed(110.0)),
        );
        let windowTitleFilter = ui.text_input("")?;
        windowTitleFilter.set_placeholder("留空不过滤");
        windowTitleFilter.set_sizing(Sizing::fill_width());
        let refreshInterval = ui.number_input(8.0)?;
        refreshInterval.set_range(Some(1.0), Some(600.0));
        refreshInterval.set_step(1.0);
        refreshInterval.set_decimals(0);
        refreshInterval.set_sizing(Sizing::new().width(naui::Length::Fixed(220.0)));

        let saveStatus = ui.label("配置尚未载入")?;
        saveStatus.set_color(TextColor::Secondary);
        let saveButton = ui.button("保存配置")?;
        saveButton.set_role(ButtonRole::Primary);
        let saveRow = ui.stack(Orientation::Horizontal)?;
        saveRow.set_sizing(Sizing::fill_width());
        saveRow.append(&saveStatus);
        saveRow.append(&ui.spacer()?);
        saveRow.append(&saveButton);

        root.append(&title);
        root.append(&description);
        root.append(&runtimeHeading);
        root.append(&field_row(ui, "日志级别", &logLevel)?);
        root.append(&debugOutput);
        root.append(&attachConsole);
        root.append(&notifications);
        root.append(&saveOnExit);
        root.append(&injectionHeading);
        root.append(&stacked_field(ui, "模块 DLL 路径", &dllPath)?);
        root.append(&stacked_field(ui, "目标目录", &targetDirectories)?);
        root.append(&stacked_field(ui, "窗口标题过滤", &windowTitleFilter)?);
        root.append(&field_row(ui, "状态刷新间隔（秒）", &refreshInterval)?);
        root.append(&saveRow);
        scroll.set_child(&root);

        let page = SettingsPage {
            root: scroll,
            current: RefCell::new(ClientConfig::default()),
            logLevel: logLevel.clone(),
            debugOutput,
            attachConsole,
            notifications,
            saveOnExit,
            dllPath,
            targetDirectories,
            windowTitleFilter,
            refreshInterval,
            saveStatus,
            saveButton,
            commands,
        };
        let savePage = page.clone();
        page.saveButton.on_click(move || savePage.save());
        Ok(page)
    }

    pub fn apply_client(&self, config: ClientConfig) {
        self.logLevel
            .set_selected(log_level_index(&config.logLevel));
        self.debugOutput.set_on(config.debugOutput);
        self.attachConsole.set_on(config.attachConsole);
        self.notifications.set_on(config.notifications);
        self.saveOnExit.set_on(config.saveOnExit);
        self.dllPath.set_text(&config.dllPath);
        self.targetDirectories
            .set_text(&config.targetDirectories.join("\n"));
        self.windowTitleFilter.set_text(&config.windowTitleFilter);
        self.refreshInterval
            .set_value(config.refreshIntervalSeconds as f64);
        *self.current.borrow_mut() = config;
        self.saveStatus.set_color(TextColor::Secondary);
        self.saveStatus.set_text("配置已载入");
    }

    fn save(&self) {
        let mut config = self.current.borrow().clone();
        config.logLevel = log_level_value(self.logLevel.selected().unwrap_or(2)).to_owned();
        config.debugOutput = self.debugOutput.is_on();
        config.attachConsole = self.attachConsole.is_on();
        config.notifications = self.notifications.is_on();
        config.saveOnExit = self.saveOnExit.is_on();
        config.dllPath = self.dllPath.text().trim().to_owned();
        config.targetDirectories = self
            .targetDirectories
            .text()
            .split(['\r', '\n', ';'])
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_owned)
            .collect();
        config.windowTitleFilter = self.windowTitleFilter.text().trim().to_owned();
        config.refreshIntervalSeconds =
            self.refreshInterval.value().round().clamp(1.0, 600.0) as u64;
        self.saveStatus.set_color(TextColor::Secondary);
        self.saveStatus.set_text("正在保存");
        self.saveButton.set_enabled(false);
        let _ = self.commands.send(WorkerCommand::SaveClient(config));
    }

    pub fn save_finished(&self) {
        self.saveButton.set_enabled(true);
        self.saveStatus.set_color(TextColor::Success);
        self.saveStatus.set_text("配置已保存");
    }
}

fn section_label(ui: &Ui, text: &str) -> Result<Label> {
    let label = ui.label(text)?;
    label.set_style(TextStyle::Heading);
    Ok(label)
}

fn field_row(ui: &Ui, label: &str, control: &dyn Widget) -> Result<Stack> {
    let row = ui.stack(Orientation::Horizontal)?;
    row.set_spacing(12.0);
    row.set_sizing(Sizing::fill_width());
    row.set_align(Align::Center);
    let text = ui.label(label)?;
    text.set_sizing(Sizing::new().width(naui::Length::Fixed(220.0)));
    row.append(&text);
    row.append(control);
    Ok(row)
}

fn stacked_field(ui: &Ui, label: &str, control: &dyn Widget) -> Result<Stack> {
    let stack = ui.stack(Orientation::Vertical)?;
    stack.set_spacing(6.0);
    stack.set_align(Align::Start);
    stack.set_sizing(Sizing::fill_width());
    let text = ui.label(label)?;
    text.set_color(TextColor::Secondary);
    stack.append(&text);
    stack.append(control);
    Ok(stack)
}

fn log_level_index(level: &str) -> usize {
    match level.to_ascii_lowercase().as_str() {
        "trace" => 0,
        "debug" => 1,
        "warn" => 3,
        "error" => 4,
        _ => 2,
    }
}

fn log_level_value(index: usize) -> &'static str {
    ["trace", "debug", "info", "warn", "error"]
        .get(index)
        .copied()
        .unwrap_or("info")
}
