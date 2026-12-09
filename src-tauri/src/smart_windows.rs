use serde::Serialize;
use serde_json::Value;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub vram_gb: f64,
    pub driver_version: String,
    pub temp_celsius: Option<i32>,
    pub usage_percent: Option<i32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MotherboardInfo {
    pub manufacturer: String,
    pub product: String,
    pub bios_version: String,
    pub cpu_temp_celsius: Option<i32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartAttributeRow {
    pub id: String,
    pub name: String,
    pub raw: String,
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartDriveReport {
    pub device_id: String,
    pub friendly_name: String,
    pub bus_type: String,
    pub media_type: String,
    pub health_percent: u8,
    pub status: String,
    pub status_label: String,
    pub temp_celsius: Option<i32>,
    pub power_on_hours: Option<u64>,
    pub wear_percent: Option<u64>,
    pub read_errors: u64,
    pub write_errors: u64,
    pub source: String,
    pub attributes: Vec<SmartAttributeRow>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveDiskMapping {
    pub letter: String,
    pub device_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtendedTelemetry {
    pub is_admin: bool,
    pub gpu: GpuInfo,
    pub motherboard: MotherboardInfo,
    pub smart_drives: Vec<SmartDriveReport>,
    pub drive_letter_map: Vec<DriveDiskMapping>,
}

fn run_hidden_command(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(target_os = "windows")]
fn run_powershell_json(script: &str) -> Option<Value> {
    let wrapped = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; {}",
        script
    );
    let out = run_hidden_command(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", &wrapped],
    )?;
    serde_json::from_str::<Value>(&out).ok()
}

#[cfg(target_os = "windows")]
fn check_is_admin() -> bool {
    let script = "([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)";
    run_hidden_command("powershell", &["-NoProfile", "-NonInteractive", "-Command", script])
        .map(|s| s.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn check_is_admin() -> bool {
    run_hidden_command("id", &["-u"])
        .map(|u| u.trim() == "0")
        .unwrap_or(false)
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn check_is_admin() -> bool {
    false
}

fn query_nvidia_smi() -> (Option<i32>, Option<i32>) {
    let candidates = [
        "nvidia-smi",
        "C:\\Windows\\System32\\nvidia-smi.exe",
        "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvidia-smi.exe",
    ];
    for exe in candidates {
        if let Some(line) = run_hidden_command(
            exe,
            &[
                "--query-gpu=temperature.gpu,utilization.gpu",
                "--format=csv,noheader,nounits",
            ],
        ) {
            let first_line = line.lines().next().unwrap_or("");
            let parts: Vec<&str> = first_line.split(',').map(|s| s.trim()).collect();
            if parts.len() >= 2 {
                let mut temp = parts[0]
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .map(|v| v.round() as i32);
                if temp.is_none() {
                    if let Some(q_out) = run_hidden_command(exe, &["-q", "-d", "TEMPERATURE"]) {
                        for ql in q_out.lines() {
                            if ql.contains("GPU Current Temp") {
                                if let Some(vp) = ql.split(':').nth(1) {
                                    let digits: String = vp.chars().take_while(|c| !c.is_alphabetic()).collect();
                                    if let Ok(t_f) = digits.trim().replace(',', ".").parse::<f64>() {
                                        let t = t_f.round() as i32;
                                        if t > 0 && t < 120 {
                                            temp = Some(t);
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let usage = parts[1]
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .map(|v| v.round() as i32);
                if temp.is_some() || usage.is_some() {
                    return (temp, usage);
                }
            }
        }
    }
    (None, None)
}

#[cfg(target_os = "windows")]
fn query_gpu_platform() -> GpuInfo {
    let (nv_temp, nv_usage) = query_nvidia_smi();
    let script = r#"
        $g = Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Parsec|Microsoft Basic|Virtual|Remote' } | Sort-Object AdapterRAM -Descending | Select-Object -First 1 Name, AdapterRAM, DriverVersion
        if (-not $g) { $g = Get-CimInstance Win32_VideoController | Select-Object -First 1 Name, AdapterRAM, DriverVersion }
        $g | ConvertTo-Json -Compress
    "#;
    if let Some(val) = run_powershell_json(script) {
        let name = val
            .get("Name")
            .and_then(|v| v.as_str())
            .unwrap_or("GPU Integrada / Padrão")
            .to_string();
        let ram_bytes = val.get("AdapterRAM").and_then(|v| v.as_u64()).unwrap_or(0);
        let vram_gb = ((ram_bytes as f64 / 1_073_741_824.0) * 10.0).round() / 10.0;
        let driver = val
            .get("DriverVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("—")
            .to_string();
        return GpuInfo {
            name,
            vram_gb,
            driver_version: driver,
            temp_celsius: nv_temp,
            usage_percent: nv_usage,
        };
    }

    GpuInfo {
        name: "GPU não identificada".to_string(),
        vram_gb: 0.0,
        driver_version: "—".to_string(),
        temp_celsius: nv_temp,
        usage_percent: nv_usage,
    }
}

#[cfg(target_os = "linux")]
fn query_gpu_platform() -> GpuInfo {
    let (nv_temp, nv_usage) = query_nvidia_smi();
    if let Some(out) = run_hidden_command(
        "nvidia-smi",
        &[
            "--query-gpu=name,memory.total,driver_version",
            "--format=csv,noheader,nounits",
        ],
    ) {
        let parts: Vec<&str> = out.lines().next().unwrap_or("").split(',').map(|s| s.trim()).collect();
        if parts.len() >= 3 {
            let vram_mb = parts[1].parse::<f64>().unwrap_or(0.0);
            return GpuInfo {
                name: parts[0].to_string(),
                vram_gb: ((vram_mb / 1024.0) * 10.0).round() / 10.0,
                driver_version: parts[2].to_string(),
                temp_celsius: nv_temp,
                usage_percent: nv_usage,
            };
        }
    }

    let lspci_out = run_hidden_command("lspci", &[]).unwrap_or_default();
    let gpu_line = lspci_out
        .lines()
        .find(|l| l.contains("VGA compatible controller") || l.contains("3D controller"))
        .and_then(|l| l.split(':').nth(2))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "GPU Linux".to_string());

    GpuInfo {
        name: gpu_line,
        vram_gb: 0.0,
        driver_version: "Kernel DRM".to_string(),
        temp_celsius: nv_temp,
        usage_percent: nv_usage,
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn query_gpu_platform() -> GpuInfo {
    let (nv_temp, nv_usage) = query_nvidia_smi();
    GpuInfo {
        name: "GPU".to_string(),
        vram_gb: 0.0,
        driver_version: "—".to_string(),
        temp_celsius: nv_temp,
        usage_percent: nv_usage,
    }
}

#[cfg(target_os = "windows")]
fn query_motherboard_platform() -> MotherboardInfo {
    let script = r#"
        $bb = Get-CimInstance Win32_BaseBoard | Select-Object -First 1 Manufacturer, Product
        $bios = Get-CimInstance Win32_BIOS | Select-Object -First 1 SMBIOSBIOSVersion
        $tz = Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue | Select-Object -First 1 CurrentTemperature
        [PSCustomObject]@{
            Manufacturer = $bb.Manufacturer
            Product = $bb.Product
            Bios = $bios.SMBIOSBIOSVersion
            RawTemp = $tz.CurrentTemperature
        } | ConvertTo-Json -Compress
    "#;

    if let Some(val) = run_powershell_json(script) {
        let manufacturer = val
            .get("Manufacturer")
            .and_then(|v| v.as_str())
            .unwrap_or("Desconhecida")
            .trim()
            .to_string();
        let product = val
            .get("Product")
            .and_then(|v| v.as_str())
            .unwrap_or("Placa-mãe")
            .trim()
            .to_string();
        let bios_version = val
            .get("Bios")
            .and_then(|v| v.as_str())
            .unwrap_or("—")
            .trim()
            .to_string();
        let cpu_temp_celsius = val
            .get("RawTemp")
            .and_then(|v| v.as_i64())
            .map(|tenths_kelvin| ((tenths_kelvin as f64 / 10.0) - 273.15).round() as i32)
            .filter(|t| *t > 10 && *t < 120);

        return MotherboardInfo {
            manufacturer,
            product,
            bios_version,
            cpu_temp_celsius,
        };
    }

    MotherboardInfo {
        manufacturer: "Desconhecida".to_string(),
        product: "Placa-mãe".to_string(),
        bios_version: "—".to_string(),
        cpu_temp_celsius: None,
    }
}

#[cfg(target_os = "linux")]
fn query_motherboard_platform() -> MotherboardInfo {
    let read_dmi = |file: &str, fallback: &str| -> String {
        std::fs::read_to_string(format!("/sys/devices/virtual/dmi/id/{}", file))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };
    MotherboardInfo {
        manufacturer: read_dmi("board_vendor", "Linux"),
        product: read_dmi("board_name", "Placa-mãe"),
        bios_version: read_dmi("bios_version", "—"),
        cpu_temp_celsius: crate::hardware::read_linux_cpu_temp(),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn query_motherboard_platform() -> MotherboardInfo {
    MotherboardInfo {
        manufacturer: "Sistema".to_string(),
        product: "Host".to_string(),
        bios_version: "—".to_string(),
        cpu_temp_celsius: None,
    }
}

#[cfg(target_os = "windows")]
fn query_drive_letter_map() -> Vec<DriveDiskMapping> {
    let script = r#"
        $maps = Get-Partition | Where-Object { $_.DriveLetter } | ForEach-Object {
            $d = $_ | Get-Disk -ErrorAction SilentlyContinue
            if ($d) {
                [PSCustomObject]@{
                    Letter = "$($_.DriveLetter):\"
                    DeviceId = "$($d.Number)"
                }
            }
        }
        @($maps) | ConvertTo-Json -Compress
    "#;

    let mut out = Vec::new();
    let Some(val) = run_powershell_json(script) else {
        return out;
    };
    let arr = match val {
        Value::Array(a) => a,
        obj @ Value::Object(_) => vec![obj],
        _ => Vec::new(),
    };
    for item in arr {
        if let (Some(letter), Some(device_id)) = (
            item.get("Letter").and_then(|v| v.as_str()),
            item.get("DeviceId").and_then(|v| v.as_str()),
        ) {
            out.push(DriveDiskMapping {
                letter: letter.to_string(),
                device_id: device_id.to_string(),
            });
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn query_drive_letter_map() -> Vec<DriveDiskMapping> {
    let mut out = Vec::new();
    let Some(raw) = run_hidden_command("lsblk", &["-J", "-o", "NAME,MOUNTPOINT,PKNAME"]) else {
        return out;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return out;
    };
    fn walk_blk(nodes: &[Value], parent: Option<&str>, out: &mut Vec<DriveDiskMapping>) {
        for n in nodes {
            let name = n.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let pk = n.get("pkname").and_then(|v| v.as_str()).or(parent).unwrap_or(name);
            if let Some(mp) = n.get("mountpoint").and_then(|v| v.as_str()) {
                if !mp.is_empty() {
                    out.push(DriveDiskMapping {
                        letter: mp.to_string(),
                        device_id: pk.to_string(),
                    });
                }
            }
            if let Some(children) = n.get("children").and_then(|v| v.as_array()) {
                walk_blk(children, Some(pk), out);
            }
        }
    }
    if let Some(arr) = val.get("blockdevices").and_then(|v| v.as_array()) {
        walk_blk(arr, None, &mut out);
    }
    out
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn query_drive_letter_map() -> Vec<DriveDiskMapping> {
    Vec::new()
}

#[cfg(target_os = "windows")]
fn query_smart_platform() -> Vec<SmartDriveReport> {
    let script = r#"
        $disks = Get-PhysicalDisk | ForEach-Object {
            $rel = $_ | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue
            [PSCustomObject]@{
                DeviceId = $_.DeviceId
                FriendlyName = $_.FriendlyName
                BusType = $_.BusType.ToString()
                MediaType = $_.MediaType.ToString()
                HealthStatus = $_.HealthStatus.ToString()
                Temperature = $rel.Temperature
                Wear = $rel.Wear
                PowerOnHours = $rel.PowerOnHours
                ReadErrorsTotal = $rel.ReadErrorsTotal
                WriteErrorsTotal = $rel.WriteErrorsTotal
            }
        }
        @($disks) | ConvertTo-Json -Compress
    "#;

    let mut reports = Vec::new();
    let Some(val) = run_powershell_json(script) else {
        return reports;
    };

    let items = match val {
        Value::Array(arr) => arr,
        obj @ Value::Object(_) => vec![obj],
        _ => Vec::new(),
    };

    for item in items {
        let device_id = item
            .get("DeviceId")
            .map(|v| v.to_string().trim_matches('"').to_string())
            .unwrap_or_else(|| "0".to_string());
        let friendly_name = item
            .get("FriendlyName")
            .and_then(|v| v.as_str())
            .unwrap_or("Disco Físico")
            .to_string();
        let bus_type = item
            .get("BusType")
            .and_then(|v| v.as_str())
            .unwrap_or("SATA")
            .to_string();
        let media_type = item
            .get("MediaType")
            .and_then(|v| v.as_str())
            .unwrap_or("SSD")
            .to_string();
        let win_health = item
            .get("HealthStatus")
            .and_then(|v| v.as_str())
            .unwrap_or("Healthy");

        let temp = item
            .get("Temperature")
            .and_then(|v| v.as_i64())
            .map(|t| t as i32)
            .filter(|t| *t > 0 && *t < 110);
        let wear = item.get("Wear").and_then(|v| v.as_u64());
        let hours = item.get("PowerOnHours").and_then(|v| v.as_u64());
        let read_err = item.get("ReadErrorsTotal").and_then(|v| v.as_u64()).unwrap_or(0);
        let write_err = item.get("WriteErrorsTotal").and_then(|v| v.as_u64()).unwrap_or(0);

        let mut health_pct: i32 = 100;
        if let Some(w) = wear {
            health_pct = (100 - w as i32).clamp(10, 100);
        }
        if read_err > 0 || write_err > 0 {
            health_pct = (health_pct - 15).max(20);
        }
        if win_health != "Healthy" {
            health_pct = health_pct.min(60);
        }

        let (status, status_label) = if win_health != "Healthy" || read_err > 5 || health_pct < 70 {
            ("critical".to_string(), "Alerta SMART".to_string())
        } else if health_pct < 85 || temp.unwrap_or(0) >= 55 || read_err > 0 {
            ("warning".to_string(), "Atenção".to_string())
        } else {
            ("healthy".to_string(), "Saudável".to_string())
        };

        let mut attributes = Vec::new();
        attributes.push(SmartAttributeRow {
            id: "01".to_string(),
            name: "Health Status (Windows)".to_string(),
            raw: win_health.to_string(),
            status: if win_health == "Healthy" { "ok" } else { "crit" }.to_string(),
        });
        attributes.push(SmartAttributeRow {
            id: "C2".to_string(),
            name: "Temperature".to_string(),
            raw: temp.map(|t| format!("{} °C", t)).unwrap_or_else(|| "— (Requer Admin)".to_string()),
            status: match temp {
                Some(t) if t >= 60 => "crit",
                Some(t) if t >= 50 => "warn",
                _ => "ok",
            }
            .to_string(),
        });
        if let Some(w) = wear {
            attributes.push(SmartAttributeRow {
                id: "E7".to_string(),
                name: "SSD Wear Leveling".to_string(),
                raw: format!("{}% usado", w),
                status: if w >= 50 { "warn" } else { "ok" }.to_string(),
            });
        }
        attributes.push(SmartAttributeRow {
            id: "0E".to_string(),
            name: "Read / Write Errors".to_string(),
            raw: format!("{} / {}", read_err, write_err),
            status: if read_err + write_err > 0 { "warn" } else { "ok" }.to_string(),
        });
        if let Some(h) = hours {
            attributes.push(SmartAttributeRow {
                id: "09".to_string(),
                name: "Power-On Hours".to_string(),
                raw: format!("{} h", h),
                status: "ok".to_string(),
            });
        }

        reports.push(SmartDriveReport {
            device_id,
            friendly_name,
            bus_type,
            media_type,
            health_percent: health_pct as u8,
            status,
            status_label,
            temp_celsius: temp,
            power_on_hours: hours,
            wear_percent: wear,
            read_errors: read_err,
            write_errors: write_err,
            source: "windows_storage".to_string(),
            attributes,
        });
    }

    reports
}

#[cfg(target_os = "linux")]
fn query_smart_platform() -> Vec<SmartDriveReport> {
    let mut reports = Vec::new();
    let Some(raw) = run_hidden_command("lsblk", &["-J", "-d", "-o", "NAME,MODEL,TRAN,ROTA,TYPE"]) else {
        return reports;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return reports;
    };
    let Some(devs) = val.get("blockdevices").and_then(|v| v.as_array()) else {
        return reports;
    };

    for dev in devs {
        let dtype = dev.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if dtype != "disk" {
            continue;
        }
        let name = dev.get("name").and_then(|v| v.as_str()).unwrap_or("sda").to_string();
        if name.starts_with("loop") || name.starts_with("zram") {
            continue;
        }
        let model = dev
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("Disco Linux")
            .trim()
            .to_string();
        let tran = dev
            .get("tran")
            .and_then(|v| v.as_str())
            .unwrap_or("SATA")
            .to_uppercase();
        let rota = dev.get("rota").and_then(|v| v.as_bool()).unwrap_or(false);
        let media_type = if rota { "HDD".to_string() } else { "SSD".to_string() };

        let dev_path = format!("/dev/{}", name);
        let mut temp: Option<i32> = None;
        let mut hours: Option<u64> = None;
        let mut passed = true;

        if let Some(smart_raw) = run_hidden_command("smartctl", &["-a", "-j", &dev_path]) {
            if let Ok(sv) = serde_json::from_str::<Value>(&smart_raw) {
                passed = sv
                    .get("smart_status")
                    .and_then(|s| s.get("passed"))
                    .and_then(|p| p.as_bool())
                    .unwrap_or(true);
                temp = sv
                    .get("temperature")
                    .and_then(|t| t.get("current"))
                    .and_then(|c| c.as_i64())
                    .map(|c| c as i32);
                hours = sv
                    .get("power_on_time")
                    .and_then(|p| p.get("hours"))
                    .and_then(|h| h.as_u64());
            }
        }

        let health_pct: u8 = if passed { 100 } else { 55 };
        let (status, status_label) = if passed {
            ("healthy".to_string(), "Saudável".to_string())
        } else {
            ("critical".to_string(), "Alerta SMART".to_string())
        };

        let mut attributes = vec![SmartAttributeRow {
            id: "01".to_string(),
            name: "SMART Overall Health".to_string(),
            raw: if passed { "PASSED" } else { "FAILED" }.to_string(),
            status: if passed { "ok" } else { "crit" }.to_string(),
        }];
        attributes.push(SmartAttributeRow {
            id: "C2".to_string(),
            name: "Temperature".to_string(),
            raw: temp.map(|t| format!("{} °C", t)).unwrap_or_else(|| "— (smartctl / root)".to_string()),
            status: "ok".to_string(),
        });
        if let Some(h) = hours {
            attributes.push(SmartAttributeRow {
                id: "09".to_string(),
                name: "Power-On Hours".to_string(),
                raw: format!("{} h", h),
                status: "ok".to_string(),
            });
        }

        reports.push(SmartDriveReport {
            device_id: name,
            friendly_name: model,
            bus_type: tran,
            media_type,
            health_percent: health_pct,
            status,
            status_label,
            temp_celsius: temp,
            power_on_hours: hours,
            wear_percent: None,
            read_errors: 0,
            write_errors: 0,
            source: "linux_lsblk_smartctl".to_string(),
            attributes,
        });
    }

    reports
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn query_smart_platform() -> Vec<SmartDriveReport> {
    Vec::new()
}

#[tauri::command]
pub async fn scan_extended_telemetry() -> Result<ExtendedTelemetry, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let is_admin = check_is_admin();
        let gpu = query_gpu_platform();
        let motherboard = query_motherboard_platform();
        let smart_drives = query_smart_platform();
        let drive_letter_map = query_drive_letter_map();

        ExtendedTelemetry {
            is_admin,
            gpu,
            motherboard,
            smart_drives,
            drive_letter_map,
        }
    })
    .await
    .map_err(|e| format!("Falha na thread de telemetria: {}", e))
}
