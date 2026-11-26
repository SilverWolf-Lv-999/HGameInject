use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use hgameinject::protocol::{ConfigSchema, ModuleSnapshot};
use hgameinject::service::model::SessionView;
use naui::{
    Align, Label, Orientation, Padding, Result, Scroll, Sizing, Stack, TextColor, TextStyle, Ui,
};
use serde_json::Value;

use crate::worker::WorkerCommand;

#[derive(Clone)]
pub struct ModulesPage {
    pub root: Stack,
    content: Stack,
    scroll: Scroll,
    summary: Label,
    empty: Label,
    signature: RefCell<String>,
    commands: Sender<WorkerCommand>,
}

impl ModulesPage {
    pub fn new(ui: &Ui, commands: Sender<WorkerCommand>) -> Result<ModulesPage> {
        let root = ui.stack(Orientation::Vertical)?;
        root.set_spacing(12.0);
        root.set_padding(Padding::all(20.0));
        root.set_sizing(Sizing::fill());
        root.set_align(Align::Start);

        let title = ui.label("模块配置")?;
        title.set_style(TextStyle::Title);
        let summary = ui.label("尚未载入模块")?;
        summary.set_color(TextColor::Secondary);
        let scroll = ui.scroll()?;
        scroll.set_sizing(Sizing::fill());
        let content = ui.stack(Orientation::Vertical)?;
        content.set_spacing(12.0);
        content.set_sizing(Sizing::fill_width());
        content.set_align(Align::Start);
        scroll.set_child(&content);
        let empty = ui.label("先在目标进程页注入游戏进程。")?;
        empty.set_color(TextColor::Secondary);

        root.append(&title);
        root.append(&summary);
        root.append(&scroll);
        root.append(&empty);
        Ok(ModulesPage {
            root,
            content,
            scroll,
            summary,
            empty,
            signature: RefCell::new(String::new()),
            commands,
        })
    }

    pub fn apply_state(&self, ui: &Ui, state: &SessionView) -> Result<()> {
        let signature = serde_json::to_string(&state.modules).unwrap_or_default();
        self.summary.set_text(&if state.modules.is_empty() {
            "当前没有载入模块".to_owned()
        } else {
            format!("{} 个模块", state.modules.len())
        });
        self.empty.set_visible(state.modules.is_empty());
        self.scroll.set_visible(!state.modules.is_empty());
        if *self.signature.borrow() == signature {
            return Ok(());
        }
        *self.signature.borrow_mut() = signature;
        self.content.clear();
        let mut groups: BTreeMap<String, Vec<&ModuleSnapshot>> = BTreeMap::new();
        for module in &state.modules {
            let category = if module.category.is_empty() {
                "Misc"
            } else {
                module.category.as_str()
            };
            groups.entry(category.to_owned()).or_default().push(module);
        }
        for (category, modules) in groups {
            let heading = ui.label(&category.to_uppercase())?;
            heading.set_style(TextStyle::Heading);
            heading.set_color(TextColor::Secondary);
            self.content.append(&heading);
            for module in modules {
                let card = build_module_card(ui, module, self.commands.clone())?;
                self.content.append(&card);
            }
        }
        Ok(())
    }
}

fn build_module_card(
    ui: &Ui,
    module: &ModuleSnapshot,
    commands: Sender<WorkerCommand>,
) -> Result<naui::Group> {
    let group = ui.group(&format!("{}  ·  {}", module.name, module.category))?;
    group.set_padding(Padding::all(14.0));
    group.set_sizing(Sizing::fill_width());
    let body = ui.stack(Orientation::Vertical)?;
    body.set_spacing(12.0);
    body.set_sizing(Sizing::fill_width());
    body.set_align(Align::Start);

    let header = ui.stack(Orientation::Horizontal)?;
    header.set_spacing(12.0);
    header.set_sizing(Sizing::fill_width());
    header.set_align(Align::Start);
    let description = ui.label(&module.description)?;
    description.set_color(TextColor::Secondary);
    description.set_wrap(true);
    description.set_sizing(Sizing::fill_width());
    let enabled = ui.toggle("启用")?;
    enabled.set_on(module.enabled);
    let toggleCommands = commands.clone();
    let moduleName = module.name.clone();
    enabled.on_toggle(move |on| {
        let _ = toggleCommands.send(WorkerCommand::Toggle {
            name: moduleName.clone(),
            enabled: on,
        });
    });
    header.append(&description);
    header.append(&enabled);
    body.append(&header);

    let keyRow = ui.stack(Orientation::Horizontal)?;
    keyRow.set_spacing(8.0);
    keyRow.set_align(Align::Start);
    let keyLabel = ui.label("快捷键")?;
    keyLabel.set_color(TextColor::Secondary);
    keyLabel.set_sizing(Sizing::new().width(naui::Length::Fixed(180.0)));
    let keyInput = ui.text_input(&format_keybind(module.keybind))?;
    keyInput.set_sizing(Sizing::new().width(naui::Length::Fixed(120.0)));
    let keyApply = ui.button("应用")?;
    let keyCommands = commands.clone();
    let keyName = module.name.clone();
    let keyValue = keyInput.clone();
    keyApply.on_click(move || {
        let value = serde_json::json!(parse_keybind(&keyValue.text()));
        let _ = keyCommands.send(WorkerCommand::SetConfig {
            name: keyName.clone(),
            key: "keybind".to_owned(),
            value,
        });
    });
    keyRow.append(&keyLabel);
    keyRow.append(&keyInput);
    keyRow.append(&keyApply);
    body.append(&keyRow);

    for schema in &module.schema {
        let value = module
            .values
            .get(&schema.key)
            .cloned()
            .unwrap_or_else(|| schema.default.clone());
        append_field(ui, &body, &module.name, schema, &value, commands.clone())?;
    }
    group.set_child(&body);
    Ok(group)
}

fn append_field(
    ui: &Ui,
    body: &Stack,
    moduleName: &str,
    schema: &ConfigSchema,
    value: &Value,
    commands: Sender<WorkerCommand>,
) -> Result<()> {
    let row = ui.stack(Orientation::Horizontal)?;
    row.set_spacing(10.0);
    row.set_sizing(Sizing::fill_width());
    row.set_align(Align::Start);
    let label = ui.label(&schema.label)?;
    label.set_color(TextColor::Secondary);
    label.set_sizing(Sizing::new().width(naui::Length::Fixed(180.0)));
    row.append(&label);
    match schema.kind.as_str() {
        "toggle" => {
            let toggle = ui.toggle("")?;
            toggle.set_on(value.as_bool().unwrap_or(false));
            let module = moduleName.to_owned();
            let key = schema.key.clone();
            toggle.on_toggle(move |on| {
                let _ = commands.send(WorkerCommand::SetConfig {
                    name: module.clone(),
                    key: key.clone(),
                    value: Value::Bool(on),
                });
            });
            row.append(&toggle);
        }
        "range" => {
            let minimum = schema.min.unwrap_or(0.0);
            let maximum = schema.max.unwrap_or(100.0);
            let number = value
                .as_f64()
                .or_else(|| schema.default.as_f64())
                .unwrap_or(minimum);
            let slider = ui.slider(minimum, maximum)?;
            slider.set_value(number);
            slider.set_sizing(Sizing::fill_width());
            let numberInput = ui.number_input(number)?;
            numberInput.set_range(Some(minimum), Some(maximum));
            let step = schema.step.filter(|step| *step > 0.0).unwrap_or(1.0);
            numberInput.set_step(step);
            numberInput.set_decimals(decimals_for_step(step));
            numberInput.set_sizing(Sizing::new().width(naui::Length::Fixed(130.0)));
            let syncing = Rc::new(Cell::new(false));
            let sliderCommands = commands.clone();
            let sliderModule = moduleName.to_owned();
            let sliderKey = schema.key.clone();
            let sliderNumber = numberInput.clone();
            let sliderSync = Rc::clone(&syncing);
            slider.on_change(move |next| {
                if sliderSync.replace(true) {
                    return;
                }
                sliderNumber.set_value(next);
                sliderSync.set(false);
                let _ = sliderCommands.send(WorkerCommand::SetConfig {
                    name: sliderModule.clone(),
                    key: sliderKey.clone(),
                    value: serde_json::json!(next),
                });
            });
            let numberCommands = commands.clone();
            let numberModule = moduleName.to_owned();
            let numberKey = schema.key.clone();
            let numberSlider = slider.clone();
            let numberSync = Rc::clone(&syncing);
            numberInput.on_change(move |next| {
                if numberSync.replace(true) {
                    return;
                }
                numberSlider.set_value(next);
                numberSync.set(false);
                let _ = numberCommands.send(WorkerCommand::SetConfig {
                    name: numberModule.clone(),
                    key: numberKey.clone(),
                    value: serde_json::json!(next),
                });
            });
            row.append(&slider);
            row.append(&numberInput);
        }
        "select" => {
            let combo = ui.combo_box()?;
            combo.set_items(&schema.choices);
            let selected = value
                .as_str()
                .and_then(|current| schema.choices.iter().position(|choice| choice == current));
            if let Some(index) = selected {
                combo.set_selected(index);
            }
            let module = moduleName.to_owned();
            let key = schema.key.clone();
            let choices = schema.choices.clone();
            combo.on_select(move |index| {
                if let Some(choice) = choices.get(index) {
                    let _ = commands.send(WorkerCommand::SetConfig {
                        name: module.clone(),
                        key: key.clone(),
                        value: Value::String(choice.clone()),
                    });
                }
            });
            row.append(&combo);
        }
        _ => {
            let input = ui.text_input(value.as_str().unwrap_or_default())?;
            input.set_sizing(Sizing::fill_width());
            let apply = ui.button("应用")?;
            let module = moduleName.to_owned();
            let key = schema.key.clone();
            let inputValue = input.clone();
            apply.on_click(move || {
                let _ = commands.send(WorkerCommand::SetConfig {
                    name: module.clone(),
                    key: key.clone(),
                    value: Value::String(inputValue.text()),
                });
            });
            row.append(&input);
            row.append(&apply);
        }
    }
    body.append(&row);
    Ok(())
}

fn format_keybind(keybind: u32) -> String {
    if keybind == 0 {
        "0".to_owned()
    } else {
        format!("0x{keybind:X}")
    }
}

fn parse_keybind(text: &str) -> u32 {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        text.parse().unwrap_or(0)
    }
}

fn decimals_for_step(step: f64) -> u32 {
    let text = format!("{step:.6}");
    text.trim_end_matches('0')
        .rsplit_once('.')
        .map(|(_, decimals)| decimals.len() as u32)
        .unwrap_or(0)
}
