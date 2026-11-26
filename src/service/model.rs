use serde::{Deserialize, Serialize};

use crate::protocol::ModuleSnapshot;
use crate::utility::windows::ProcessEntry;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRecord {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub title: String,
}

impl From<ProcessEntry> for ProcessRecord {
    fn from(entry: ProcessEntry) -> ProcessRecord {
        ProcessRecord {
            pid: entry.pid,
            name: entry.name,
            path: entry.path,
            title: entry.title,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub attached: bool,
    pub attaching: bool,
    pub processId: u32,
    pub processName: String,
    pub runtime: String,
    pub processPath: String,
    pub message: String,
    pub modules: Vec<ModuleSnapshot>,
}
