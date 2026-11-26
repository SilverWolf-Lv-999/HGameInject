use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Sender;

use hgameinject::service::model::{ProcessRecord, SessionView};
use naui::{
    Align, Button, ButtonRole, Label, Length, List, ListItem, Orientation, Padding, Result, Sizing,
    Stack, TextColor, TextInput, TextStyle, Ui,
};

use crate::worker::WorkerCommand;

#[derive(Clone)]
pub struct TargetsPage {
    pub root: Stack,
    list: List,
    attach: Button,
    detach: Button,
    status: Label,
    filter: TextInput,
    selected: Rc<Cell<Option<u32>>>,
    visible: Rc<RefCell<Vec<u32>>>,
    processes: Rc<RefCell<Vec<ProcessRecord>>>,
}

impl TargetsPage {
    pub fn new(ui: &Ui, commands: Sender<WorkerCommand>) -> Result<TargetsPage> {
        let root = ui.stack(Orientation::Vertical)?;
        root.set_spacing(14.0);
        root.set_padding(Padding::all(20.0));
        root.set_sizing(Sizing::fill());
        root.set_align(Align::Start);

        let title = ui.label("目标进程")?;
        title.set_style(TextStyle::Title);
        let description = ui.label("只扫描带可见窗口的进程，目录和标题条件由客户端设置控制。")?;
        description.set_color(TextColor::Secondary);
        description.set_wrap(true);

        let toolbar = ui.stack(Orientation::Horizontal)?;
        toolbar.set_spacing(8.0);
        toolbar.set_sizing(Sizing::fill_width());
        toolbar.set_align(Align::Start);
        let filter = ui.text_input("")?;
        filter.set_placeholder("按进程名或窗口标题过滤");
        filter.set_sizing(Sizing::new().width(Length::Fixed(420.0)));
        let scan = ui.button("扫描")?;
        let attach = ui.button("注入所选进程")?;
        attach.set_role(ButtonRole::Primary);
        attach.set_enabled(false);
        let detach = ui.button("断开")?;
        detach.set_enabled(false);
        toolbar.append(&filter);
        toolbar.append(&scan);
        toolbar.append(&attach);
        toolbar.append(&detach);

        let list = ui.list()?;
        list.set_sizing(Sizing::fill());

        let status = ui.label("尚未扫描目标进程")?;
        status.set_color(TextColor::Secondary);
        status.set_wrap(true);

        let selected = Rc::new(Cell::new(None));
        let visible = Rc::new(RefCell::new(Vec::new()));
        let processes = Rc::new(RefCell::new(Vec::new()));

        let page = TargetsPage {
            root: root.clone(),
            list: list.clone(),
            attach: attach.clone(),
            detach: detach.clone(),
            status: status.clone(),
            filter: filter.clone(),
            selected: Rc::clone(&selected),
            visible: Rc::clone(&visible),
            processes: Rc::clone(&processes),
        };

        let scanCommands = commands.clone();
        scan.on_click(move || {
            let _ = scanCommands.send(WorkerCommand::Scan);
        });
        let attachCommands = commands.clone();
        let attachStatus = status.clone();
        let attachSelected = Rc::clone(&selected);
        attach.on_click(move || {
            let Some(processId) = attachSelected.get() else {
                attachStatus.set_text("请先选择一个目标进程");
                attachStatus.set_color(TextColor::Warning);
                return;
            };
            let _ = attachCommands.send(WorkerCommand::Attach(processId));
        });
        let detachCommands = commands.clone();
        detach.on_click(move || {
            let _ = detachCommands.send(WorkerCommand::Detach);
        });
        let filterList = list.clone();
        let filterProcesses = Rc::clone(&processes);
        let filterVisible = Rc::clone(&visible);
        let filterSelected = Rc::clone(&selected);
        filter.on_change(move |text| {
            render_processes(
                &filterList,
                &filterProcesses.borrow(),
                &text,
                &filterVisible,
                &filterSelected,
            );
        });
        let selectVisible = Rc::clone(&visible);
        let selectCell = Rc::clone(&selected);
        let selectAttach = attach.clone();
        list.on_select(move |indices| {
            let processId = indices
                .first()
                .and_then(|index| selectVisible.borrow().get(*index).copied());
            selectCell.set(processId);
            selectAttach.set_enabled(processId.is_some());
        });
        let activateVisible = Rc::clone(&visible);
        let activateCommands = commands;
        list.on_row_activate(move |index| {
            if let Some(processId) = activateVisible.borrow().get(index).copied() {
                let _ = activateCommands.send(WorkerCommand::Attach(processId));
            }
        });

        root.append(&title);
        root.append(&description);
        root.append(&toolbar);
        root.append(&list);
        root.append(&status);
        Ok(page)
    }

    pub fn apply_processes(&self, processes: Vec<ProcessRecord>) {
        *self.processes.borrow_mut() = processes;
        render_processes(
            &self.list,
            &self.processes.borrow(),
            &self.filter.text(),
            &self.visible,
            &self.selected,
        );
        let count = self.visible.borrow().len();
        self.status.set_color(if count == 0 {
            TextColor::Warning
        } else {
            TextColor::Secondary
        });
        let status = if count == 0 {
            "未发现符合目录和标题条件的目标".to_owned()
        } else {
            format!("发现 {count} 个目标")
        };
        self.status.set_text(&status);
    }

    pub fn apply_state(&self, state: &SessionView) {
        self.detach.set_enabled(state.attached);
        self.attach
            .set_enabled(!state.attaching && self.selected.get().is_some());
        if state.attached {
            self.status.set_color(TextColor::Success);
            self.status.set_text(&format!(
                "已注入 {}  PID {}  {}",
                state.processName, state.processId, state.runtime
            ));
        } else if state.attaching {
            self.status.set_color(TextColor::Warning);
            self.status.set_text(&state.message);
        } else {
            self.status.set_color(TextColor::Secondary);
            self.status.set_text(&state.message);
        }
    }
}

fn render_processes(
    list: &List,
    processes: &[ProcessRecord],
    filter: &str,
    visible: &Rc<RefCell<Vec<u32>>>,
    selected: &Rc<Cell<Option<u32>>>,
) {
    let query = filter.trim().to_lowercase();
    let entries: Vec<&ProcessRecord> = processes
        .iter()
        .filter(|process| {
            query.is_empty()
                || process.name.to_lowercase().contains(&query)
                || process.title.to_lowercase().contains(&query)
        })
        .collect();
    let items: Vec<ListItem> = entries
        .iter()
        .map(|process| {
            ListItem::new(format!("{}  ·  PID {}", process.name, process.pid)).detail(format!(
                "{}    {}",
                if process.title.is_empty() {
                    "无窗口标题"
                } else {
                    &process.title
                },
                process.path
            ))
        })
        .collect();
    let processIds: Vec<u32> = entries.iter().map(|process| process.pid).collect();
    list.set_items(&items);
    list.clear_selection();
    if let Some(processId) = selected.get() {
        if let Some(index) = processIds.iter().position(|pid| *pid == processId) {
            list.set_selected(index);
        }
    }
    *visible.borrow_mut() = processIds;
}
