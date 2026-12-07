use serde::Serialize;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{DiskKind, Disks, System};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuInfo {
    pub brand: String,
    pub physical_cores: usize,
    pub logical_threads: usize,
    pub usage_percent: f32,
    pub frequency_mhz: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInfo {
    pub total_gb: f64,
    pub used_gb: f64,
    pub usage_percent: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub hostname: String,
    pub os_name: String,
    pub os_version: String,
    pub uptime_seconds: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub id: String,
    pub letter: String,
    pub name: String,
    pub file_system: String,
    pub kind: String,
    pub total_gb: f64,
    pub used_gb: f64,
    pub free_gb: f64,
    pub usage_percent: f64,
    pub is_removable: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemScanResult {
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub system: SystemInfo,
    pub disks: Vec<DiskInfo>,
    pub scanned_at_unix: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveMetrics {
    pub cpu_usage_percent: f32,
    pub cpu_frequency_mhz: u64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_usage_percent: f64,
    pub gpu_temp_celsius: Option<i32>,
    pub gpu_usage_percent: Option<i32>,
}

fn bytes_to_gb(bytes: u64) -> f64 {
    let gb = bytes as f64 / 1_073_741_824.0;
    (gb * 10.0).round() / 10.0
}

fn query_nvidia_live() -> (Option<i32>, Option<i32>) {
    let candidates = [
        "nvidia-smi",
        "C:\\Windows\\System32\\nvidia-smi.exe",
        "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvidia-smi.exe",
    ];
    for exe in candidates {
        let mut cmd = Command::new(exe);
        cmd.args([
            "--query-gpu=temperature.gpu,utilization.gpu",
            "--format=csv,noheader,nounits",
        ]);
        #[cfg(target_os = "windows")]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let first = text.lines().next().unwrap_or("");
                let parts: Vec<&str> = first.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 2 {
                    return (parts[0].parse::<i32>().ok(), parts[1].parse::<i32>().ok());
                }
            }
        }
    }
    (None, None)
}

fn scan_system_sync() -> Result<SystemScanResult, String> {
    let mut sys = System::new_all();
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_usage();
    sys.refresh_memory();

    let cpus = sys.cpus();
    let brand = cpus
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "Processador desconhecido".to_string());

    let frequency_mhz = cpus.first().map(|c| c.frequency()).unwrap_or(0);
    let logical_threads = cpus.len();
    let physical_cores = sys.physical_core_count().unwrap_or(logical_threads);
    let usage_percent = (sys.global_cpu_usage() * 10.0).round() / 10.0;

    let total_mem = sys.total_memory();
    let used_mem = sys.used_memory();
    let total_mem_gb = bytes_to_gb(total_mem);
    let used_mem_gb = bytes_to_gb(used_mem);
    let mem_pct = if total_mem > 0 {
        ((used_mem as f64 / total_mem as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let sys_info = SystemInfo {
        hostname: System::host_name().unwrap_or_else(|| "PC-LOCAL".to_string()),
        os_name: System::name().unwrap_or_else(|| "Windows".to_string()),
        os_version: System::os_version().unwrap_or_else(|| "".to_string()),
        uptime_seconds: System::uptime(),
    };

    let disks_list = Disks::new_with_refreshed_list();
    let mut disks: Vec<DiskInfo> = Vec::new();

    for (idx, disk) in disks_list.iter().enumerate() {
        let total = disk.total_space();
        if total == 0 {
            continue;
        }
        let free = disk.available_space();
        let used = total.saturating_sub(free);

        let mount = disk.mount_point().to_string_lossy().to_string();
        let raw_name = disk.name().to_string_lossy().trim().to_string();
        let name = if raw_name.is_empty() {
            format!("Unidade {}", mount)
        } else {
            raw_name
        };

        let kind = match disk.kind() {
            DiskKind::SSD => "SSD".to_string(),
            DiskKind::HDD => "HDD".to_string(),
            DiskKind::Unknown(_) => "Disco".to_string(),
        };

        let usage_pct = ((used as f64 / total as f64) * 1000.0).round() / 10.0;

        disks.push(DiskInfo {
            id: format!("disk-{}", idx),
            letter: mount,
            name,
            file_system: disk.file_system().to_string_lossy().to_string(),
            kind,
            total_gb: bytes_to_gb(total),
            used_gb: bytes_to_gb(used),
            free_gb: bytes_to_gb(free),
            usage_percent: usage_pct,
            is_removable: disk.is_removable(),
        });
    }

    let scanned_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    Ok(SystemScanResult {
        cpu: CpuInfo {
            brand,
            physical_cores,
            logical_threads,
            usage_percent,
            frequency_mhz,
        },
        memory: MemoryInfo {
            total_gb: total_mem_gb,
            used_gb: used_mem_gb,
            usage_percent: mem_pct,
        },
        system: sys_info,
        disks,
        scanned_at_unix,
    })
}

#[tauri::command]
pub async fn scan_system() -> Result<SystemScanResult, String> {
    tauri::async_runtime::spawn_blocking(scan_system_sync)
        .await
        .map_err(|e| format!("Falha na thread de scan: {}", e))?
}

#[tauri::command]
pub async fn poll_live_metrics() -> Result<LiveMetrics, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        sys.refresh_cpu_usage();
        sys.refresh_memory();

        let cpu_usage_percent = (sys.global_cpu_usage() * 10.0).round() / 10.0;
        let cpu_frequency_mhz = sys.cpus().first().map(|c| c.frequency()).unwrap_or(0);

        let total_mem = sys.total_memory();
        let used_mem = sys.used_memory();
        let ram_total_gb = bytes_to_gb(total_mem);
        let ram_used_gb = bytes_to_gb(used_mem);
        let ram_usage_percent = if total_mem > 0 {
            ((used_mem as f64 / total_mem as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };

        let (gpu_temp_celsius, gpu_usage_percent) = query_nvidia_live();

        LiveMetrics {
            cpu_usage_percent,
            cpu_frequency_mhz,
            ram_used_gb,
            ram_total_gb,
            ram_usage_percent,
            gpu_temp_celsius,
            gpu_usage_percent,
        }
    })
    .await
    .map_err(|e| format!("Falha ao atualizar métricas: {}", e))
}
