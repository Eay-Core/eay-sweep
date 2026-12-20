use serde::{Deserialize, Serialize};

/// Snapshot of system memory, swap, CPU, and top memory-consuming processes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorySnapshot {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub cpu_usage_pct: f32,
    pub processes: Vec<ProcessEntry>,
}

/// One running OS process inspected for memory usage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub command: String,
    pub memory_bytes: u64,
    pub cpu_pct: f32,
    pub is_dev: bool,
    pub protected: bool,
}

/// One TCP port currently in LISTEN state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListeningPort {
    pub port: u16,
    pub pid: u32,
    pub process_name: String,
    pub address: String,
}
