use crate::platform::ProcRow;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct ProcSample {
    pub pid: u32,
    pub comm: String,
    pub args: String,
    pub mem_mb: u64,
}

impl ProcSample {
    pub fn mock(pid: u32, comm: &str, args: &str, mem_mb: u64) -> Self {
        Self {
            pid,
            comm: comm.to_owned(),
            args: args.to_owned(),
            mem_mb,
        }
    }

    pub fn from_proc_row(row: &ProcRow) -> Self {
        Self {
            pid: row.pid,
            comm: row.comm.clone(),
            args: row.args.clone(),
            mem_mb: row.mem / (1024 * 1024),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdeFootprint {
    pub id: String,
    pub label: String,
    #[serde(rename = "windows")]
    pub window_count: usize,
    #[serde(rename = "helpers")]
    pub helper_count: usize,
    #[serde(rename = "memMb")]
    pub mem_mb: u64,
    pub pids: Vec<u32>,
}

struct IdeSpec {
    id: &'static str,
    label: &'static str,
}

const IDE_SPECS: [IdeSpec; 9] = [
    IdeSpec { id: "antigravity-ide", label: "Antigravity IDE" },
    IdeSpec { id: "antigravity", label: "Antigravity" },
    IdeSpec { id: "vscode-insiders", label: "VS Code Insiders" },
    IdeSpec { id: "vscode", label: "VS Code" },
    IdeSpec { id: "cursor", label: "Cursor" },
    IdeSpec { id: "windsurf", label: "Windsurf" },
    IdeSpec { id: "kiro", label: "Kiro" },
    IdeSpec { id: "trae", label: "Trae" },
    IdeSpec { id: "positron", label: "Positron" },
];

fn match_ide_index(comm: &str, args: &str) -> Option<usize> {
    let exe = comm
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(comm)
        .to_ascii_lowercase();
    let full = format!("{comm} {args}").to_ascii_lowercase();

    if exe.contains("antigravity-ide") || full.contains("antigravity ide") {
        Some(0)
    } else if exe.contains("antigravity") || full.contains("antigravity.app") {
        Some(1)
    } else if exe.contains("code - insiders")
        || exe.contains("code-insiders")
        || full.contains("visual studio code - insiders")
    {
        Some(2)
    } else if exe == "code.exe"
        || exe == "code"
        || full.contains("visual studio code")
        || full.contains("microsoft vs code")
    {
        Some(3)
    } else if exe.starts_with("cursor") || full.contains("cursor.app") {
        Some(4)
    } else if exe.starts_with("windsurf") || full.contains("windsurf.app") {
        Some(5)
    } else if exe.starts_with("kiro") || full.contains("kiro.app") {
        Some(6)
    } else if exe.starts_with("trae") || full.contains("trae.app") {
        Some(7)
    } else if exe.starts_with("positron") || full.contains("positron.app") {
        Some(8)
    } else {
        None
    }
}

pub fn group_ide_processes(procs: &[ProcSample]) -> Vec<IdeFootprint> {
    let mut by_idx: HashMap<usize, IdeFootprint> = HashMap::new();
    for p in procs {
        let Some(idx) = match_ide_index(&p.comm, &p.args) else {
            continue;
        };
        let spec = &IDE_SPECS[idx];
        let entry = by_idx.entry(idx).or_insert_with(|| IdeFootprint {
            id: spec.id.to_owned(),
            label: spec.label.to_owned(),
            window_count: 0,
            helper_count: 0,
            mem_mb: 0,
            pids: Vec::new(),
        });
        entry.mem_mb = entry.mem_mb.saturating_add(p.mem_mb);
        entry.pids.push(p.pid);
        if p.args.contains("--type=renderer") {
            entry.window_count += 1;
        } else if p.args.contains("--type=") {
            entry.helper_count += 1;
        }
    }
    let mut out: Vec<IdeFootprint> = by_idx
        .into_values()
        .map(|mut f| {
            if f.window_count == 0 && !f.pids.is_empty() {
                f.window_count = 1;
            }
            f
        })
        .collect();
    out.sort_by(|a, b| b.mem_mb.cmp(&a.mem_mb).then_with(|| a.id.cmp(&b.id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_all_nine_supported_ides_by_executable_and_cmdline() {
        let sample = vec![
            ProcSample::mock(101, "Antigravity.exe", "--type=renderer", 420),
            ProcSample::mock(102, "Code - Insiders.exe", "", 310),
            ProcSample::mock(103, "Cursor.exe", "", 512),
            ProcSample::mock(104, "Antigravity IDE.exe", "--type=utility", 100),
            ProcSample::mock(105, "Code.exe", "--type=renderer", 200),
            ProcSample::mock(106, "Windsurf.exe", "", 150),
            ProcSample::mock(107, "Kiro.exe", "", 90),
            ProcSample::mock(108, "Trae.exe", "", 80),
            ProcSample::mock(109, "Positron.exe", "", 70),
        ];
        let grouped = group_ide_processes(&sample);
        assert_eq!(grouped[0].id, "cursor");
        assert_eq!(grouped.len(), 9);
    }
}
