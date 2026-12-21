//! System memory, top processes, listening TCP ports, and safe process termination.

use std::collections::HashSet;
use std::process::Command;
use sweep_domain::entities::system::{ListeningPort, MemorySnapshot, ProcessEntry};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, Signal, System};

const DEV_KEYWORDS: &[&str] = &[
    "node",
    "bun",
    "deno",
    "next",
    "vite",
    "webpack",
    "esbuild",
    "cargo",
    "rustc",
    "rust-analyzer",
    "clippy",
    "python",
    "uvicorn",
    "gunicorn",
    "pytest",
    "gopls",
    "java",
    "gradle",
    "kotlin",
    "docker",
    "colima",
    "lima",
    "podman",
    "qemu",
    "ollama",
    "postgres",
    "redis",
    "mysql",
    "mongod",
    "nginx",
    "caddy",
    "tauri",
    "electron",
    "code",
    "cursor",
    "eay-",
];

const PROTECTED_NAMES: &[&str] = &[
    "launchd",
    "kernel_task",
    "windowserver",
    "loginwindow",
    "finder",
    "dock",
    "systemuiserver",
    "controlcenter",
    "systemd",
    "init",
    "kthreadd",
    "gnome-shell",
    "kwin",
    "explorer.exe",
    "wininit.exe",
    "csrss.exe",
    "lsass.exe",
    "services.exe",
    "svchost.exe",
    "dwm.exe",
    "system",
    "eay-sweep",
];

/// Captures RAM, Swap, CPU usage, and the top 40 memory-consuming processes.
pub fn snapshot_system() -> MemorySnapshot {
    let Ok(mut sys) = System::new_with_specifics(
        RefreshKind::nothing()
            .with_memory(sysinfo::MemoryRefreshKind::everything())
            .with_cpu(sysinfo::CpuRefreshKind::everything())
            .with_processes(ProcessRefreshKind::nothing().with_memory().with_cpu()),
    ) else {
        return MemorySnapshot {
            total_bytes: 0,
            used_bytes: 0,
            free_bytes: 0,
            swap_total_bytes: 0,
            swap_used_bytes: 0,
            cpu_usage_pct: 0.0,
            processes: Vec::new(),
        };
    };
    sys.refresh_memory();
    sys.refresh_cpu_usage();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let self_pid = std::process::id();
    let mut processes: Vec<ProcessEntry> = sys
        .processes()
        .iter()
        .map(|(pid, proc_)| {
            let pid_u32 = pid.as_u32();
            let name = proc_.name().to_string_lossy().into_owned();
            let command = proc_
                .cmd()
                .iter()
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            let is_dev = is_dev_process(&name, &command);
            let protected = is_protected_process(pid_u32, self_pid, &name);
            ProcessEntry {
                pid: pid_u32,
                name,
                command,
                memory_bytes: proc_.memory(),
                cpu_pct: proc_.cpu_usage(),
                is_dev,
                protected,
            }
        })
        .collect();

    processes.sort_by_key(|p| std::cmp::Reverse(p.memory_bytes));
    processes.truncate(40);

    let total_bytes = sys.total_memory();
    let used_bytes = sys.used_memory();
    let free_bytes = total_bytes.saturating_sub(used_bytes);
    let swap_total_bytes = sys.total_swap();
    let swap_used_bytes = sys.used_swap();
    let cpu_usage_pct = sys.global_cpu_usage();

    MemorySnapshot {
        total_bytes,
        used_bytes,
        free_bytes,
        swap_total_bytes,
        swap_used_bytes,
        cpu_usage_pct,
        processes,
    }
}

/// Lists TCP ports currently in `LISTEN` state using OS tools (`lsof` on unix, `netstat` on Windows).
pub fn list_listening_ports() -> Vec<ListeningPort> {
    #[cfg(unix)]
    {
        let Ok(out) = Command::new("lsof")
            .args(["-nP", "-iTCP", "-sTCP:LISTEN"])
            .output()
        else {
            return Vec::new();
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        parse_lsof_ports(&stdout)
    }
    #[cfg(windows)]
    {
        let Ok(out) = Command::new("netstat").args(["-ano", "-p", "tcp"]).output() else {
            return Vec::new();
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        parse_netstat_ports(&stdout)
    }
}

/// Gracefully terminates a non-protected user process (`SIGTERM`, falling back to `kill`).
pub fn terminate_process(pid: u32) -> Result<(), String> {
    let self_pid = std::process::id();
    if pid <= 100 || pid == self_pid {
        return Err(format!("Refusing to terminate protected PID {pid}"));
    }

    let mut sys = System::new_with_specifics(
        RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
    )
    .map_err(|e| format!("Could not inspect processes: {e}"))?;
    let target = Pid::from_u32(pid);
    sys.refresh_processes(ProcessesToUpdate::Some(&[target]), false);
    let Some(proc_) = sys.process(target) else {
        return Err(format!("Process {pid} is no longer running"));
    };
    let name = proc_.name().to_string_lossy().into_owned();
    if is_protected_process(pid, self_pid, &name) {
        return Err(format!(
            "Refusing to terminate protected process '{name}' ({pid})"
        ));
    }

    let sent = proc_.kill_with(Signal::Term).unwrap_or(false) || proc_.kill();
    if sent {
        Ok(())
    } else {
        Err(format!("Failed to send quit signal to '{name}' ({pid})"))
    }
}

pub fn is_dev_process(name: &str, command: &str) -> bool {
    let lower_name = name.to_ascii_lowercase();
    let lower_cmd = command.to_ascii_lowercase();
    DEV_KEYWORDS
        .iter()
        .any(|kw| lower_name.contains(kw) || lower_cmd.contains(kw))
}

pub fn is_protected_process(pid: u32, self_pid: u32, name: &str) -> bool {
    if pid <= 100 || pid == self_pid {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    PROTECTED_NAMES
        .iter()
        .any(|p| lower == *p || lower.starts_with(p))
}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn parse_lsof_ports(output: &str) -> Vec<ListeningPort> {
    let mut seen = HashSet::new();
    let mut ports = Vec::new();
    for line in output.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let process_name = cols[0].to_string();
        let Ok(pid) = cols[1].parse::<u32>() else {
            continue;
        };
        let addr_col = cols[8];
        let Some((addr, port_str)) = addr_col.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };
        if seen.insert((port, pid)) {
            ports.push(ListeningPort {
                port,
                pid,
                process_name,
                address: addr.to_string(),
            });
        }
    }
    ports.sort_by_key(|p| (p.port, p.pid));
    ports
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn parse_netstat_ports(output: &str) -> Vec<ListeningPort> {
    let mut seen = HashSet::new();
    let mut ports = Vec::new();
    for line in output.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 || !cols[0].eq_ignore_ascii_case("TCP") {
            continue;
        }
        if !cols[3].eq_ignore_ascii_case("LISTENING") {
            continue;
        }
        let Ok(pid) = cols[4].parse::<u32>() else {
            continue;
        };
        let Some((addr, port_str)) = cols[1].rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };
        if seen.insert((port, pid)) {
            ports.push(ListeningPort {
                port,
                pid,
                process_name: format!("PID {pid}"),
                address: addr.to_string(),
            });
        }
    }
    ports.sort_by_key(|p| (p.port, p.pid));
    ports
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lsof_and_dedupes_by_port_and_pid() {
        let sample = "\
COMMAND   PID USER   FD   TYPE DEVICE SIZE/OFF NODE NAME
node    12345 dev    22u  IPv4 0xabc      0t0  TCP 127.0.0.1:3000 (LISTEN)
node    12345 dev    23u  IPv6 0xdef      0t0  TCP [::1]:3000 (LISTEN)
cargo    9999 dev    10u  IPv4 0x111      0t0  TCP *:8080 (LISTEN)
eay-core 4321 dev     7u  IPv4 0x222      0t0  TCP 127.0.0.1:20129 (LISTEN)
";
        let ports = parse_lsof_ports(sample);
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0].port, 3000);
        assert_eq!(ports[0].pid, 12345);
        assert_eq!(ports[1].port, 8080);
        assert_eq!(ports[2].port, 20129);
        assert_eq!(ports[2].process_name, "eay-core");
    }

    #[test]
    fn parses_windows_netstat_listening_ports() {
        let sample = "\
  Proto  Local Address          Foreign Address        State           PID
  TCP    0.0.0.0:5173           0.0.0.0:0              LISTENING       4100
  TCP    127.0.0.1:5173         127.0.0.1:0            LISTENING       4100
  TCP    127.0.0.1:5432         127.0.0.1:0            ESTABLISHED     4200
";
        let ports = parse_netstat_ports(sample);
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].port, 5173);
        assert_eq!(ports[0].pid, 4100);
    }

    #[test]
    fn refuses_protected_pids_and_names() {
        let self_pid = std::process::id();
        assert!(terminate_process(1).is_err());
        assert!(terminate_process(50).is_err());
        assert!(terminate_process(self_pid).is_err());
        assert!(is_protected_process(500, self_pid, "WindowServer"));
        assert!(is_protected_process(501, self_pid, "launchd"));
        assert!(is_protected_process(502, self_pid, "eay-sweep"));
        assert!(!is_protected_process(503, self_pid, "node"));
    }
}
