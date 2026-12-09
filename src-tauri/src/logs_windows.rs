use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemLogEntry {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub date: String,
    pub title: String,
    pub code: String,
    pub culprit: String,
    pub summary: String,
    pub fix: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemLogsReport {
    pub minidump_count: usize,
    pub entries: Vec<SystemLogEntry>,
}

#[cfg(target_os = "windows")]
fn translate_bugcheck(hex_code: &str) -> (&'static str, &'static str, &'static str) {
    let lower = hex_code.to_lowercase();
    let norm = lower
        .strip_prefix("0x")
        .unwrap_or(&lower)
        .trim_start_matches('0');

    match norm {
        "116" => (
            "VIDEO_TDR_FAILURE",
            "Driver de vídeo (ex.: nvlddmkm.sys / amdkmdag.sys)",
            "A GPU demorou para responder e o Windows reiniciou o driver. Atualize ou faça instalação limpa do driver de vídeo e confira temperaturas.",
        ),
        "13a" => (
            "KERNEL_MODE_HEAP_CORRUPTION",
            "Driver em modo kernel / memória corrompida",
            "Um driver corrompeu a memória do kernel. Atualize drivers de rede, vídeo e chipset, e rode 'sfc /scannow' se persistir.",
        ),
        "7a" | "f4" => (
            "KERNEL_DATA_INPAGE_ERROR",
            "Disco de armazenamento ou cabo SATA/NVMe",
            "Falha ao ler dados da memória paginada no disco. Confira a saúde SMART dos discos e mova o pagefile para o SSD saudável.",
        ),
        "124" => (
            "WHEA_UNCORRECTABLE_ERROR",
            "Erro de hardware (CPU, RAM, overclock ou energia)",
            "Erro fatal de hardware reportado pelo processador. Remova overclocks instáveis, cheque temperaturas e teste os módulos de RAM.",
        ),
        "d1" | "a" => (
            "DRIVER_IRQL_NOT_LESS_OR_EQUAL",
            "Driver de dispositivo em kernel",
            "Um driver acessou endereço de memória inválido. Atualize drivers de rede, chipset e áudio.",
        ),
        "ef" => (
            "CRITICAL_PROCESS_DIED",
            "Processo crítico do Windows",
            "Um serviço essencial do sistema encerrou inesperadamente. Rode 'sfc /scannow' e 'DISM /Online /Cleanup-Image /RestoreHealth'.",
        ),
        "1a" | "50" => (
            "MEMORY_MANAGEMENT",
            "Memória RAM ou driver",
            "Erro no gerenciamento de memória. Teste os pentes com o Diagnóstico de Memória do Windows e confira o perfil XMP.",
        ),
        _ => (
            "BUGCHECK_SYSTEM_CRASH",
            "Sistema / Driver não especificado",
            "O Windows registrou uma Tela Azul. Analise o arquivo .dmp em C:\\Windows\\Minidump (ou MEMORY.DMP) para ver o driver exato.",
        ),
    }
}

#[cfg(target_os = "windows")]
fn run_ps_json(script: &str) -> Option<Value> {
    let wrapped = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; {}",
        script
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &wrapped]);
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        serde_json::from_str::<Value>(&text).ok()
    }
}

#[cfg(target_os = "windows")]
fn query_platform_events() -> (usize, Vec<SystemLogEntry>) {
    let minidump_dir = Path::new("C:\\Windows\\Minidump");
    let minidump_count = if minidump_dir.exists() {
        fs::read_dir(minidump_dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("dmp"))
                    .count()
            })
            .unwrap_or(0)
    } else {
        0
    };

    let script = r#"
        $events = @()
        try {
            $bsods = Get-WinEvent -FilterHashtable @{LogName='System'; Id=1001; ProviderName='Microsoft-Windows-WER-SystemErrorReporting'} -MaxEvents 10 -ErrorAction SilentlyContinue
            foreach ($e in $bsods) {
                $events += [PSCustomObject]@{ Kind='bsod'; Time=$e.TimeCreated.ToString('dd/MM/yyyy HH:mm'); Id=$e.Id; Msg=$e.Message }
            }
        } catch {}
        try {
            $kp = Get-WinEvent -FilterHashtable @{LogName='System'; Id=41; ProviderName='Microsoft-Windows-Kernel-Power'} -MaxEvents 5 -ErrorAction SilentlyContinue
            foreach ($e in $kp) {
                $events += [PSCustomObject]@{ Kind='power'; Time=$e.TimeCreated.ToString('dd/MM/yyyy HH:mm'); Id=$e.Id; Msg=$e.Message }
            }
        } catch {}
        try {
            $disk = Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName=@('disk','Ntfs'); Level=1,2,3} -MaxEvents 8 -ErrorAction SilentlyContinue
            foreach ($e in $disk) {
                $events += [PSCustomObject]@{ Kind='disk'; Time=$e.TimeCreated.ToString('dd/MM/yyyy HH:mm'); Id=$e.Id; Msg=$e.Message }
            }
        } catch {}
        @($events) | ConvertTo-Json -Compress
    "#;

    let mut entries = Vec::new();
    let Some(val) = run_ps_json(script) else {
        return (minidump_count, entries);
    };

    let arr = match val {
        Value::Array(a) => a,
        obj @ Value::Object(_) => vec![obj],
        _ => Vec::new(),
    };

    for (idx, item) in arr.iter().enumerate() {
        let kind = item.get("Kind").and_then(|v| v.as_str()).unwrap_or("power");
        let date = item
            .get("Time")
            .and_then(|v| v.as_str())
            .unwrap_or("—")
            .to_string();
        let event_id = item.get("Id").and_then(|v| v.as_u64()).unwrap_or(0);
        let msg = item
            .get("Msg")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        if kind == "bsod" {
            let stop_code = msg
                .split_whitespace()
                .find(|w| w.starts_with("0x"))
                .unwrap_or("0x00000000")
                .trim_end_matches(&[',', '.', ')'][..])
                .to_string();
            let (name, culprit, fix) = translate_bugcheck(&stop_code);
            entries.push(SystemLogEntry {
                id: format!("evt-bsod-{}-{}", stop_code, date),
                category: "bsod".to_string(),
                severity: "crit".to_string(),
                date,
                title: format!("Tela Azul (BSOD) — {}", name),
                code: format!("{} · BugCheck {}", stop_code, event_id),
                culprit: culprit.to_string(),
                summary: msg.lines().next().unwrap_or("Reinício por erro crítico.").to_string(),
                fix: fix.to_string(),
            });
        } else if kind == "disk" {
            entries.push(SystemLogEntry {
                id: format!("evt-disk-{}-{}", idx, date),
                category: "disk".to_string(),
                severity: "warn".to_string(),
                date,
                title: format!("Evento de Disco / NTFS (ID {})", event_id),
                code: format!("Event ID {}", event_id),
                culprit: "Subsistema de armazenamento".to_string(),
                summary: msg.lines().next().unwrap_or("Aviso de disco registrado.").to_string(),
                fix: "Verifique a aba Discos & Mapa SMART e considere fazer backup caso haja setores pendentes.".to_string(),
            });
        } else {
            entries.push(SystemLogEntry {
                id: format!("evt-power-{}-{}", idx, date),
                category: "power".to_string(),
                severity: "warn".to_string(),
                date,
                title: "Kernel-Power 41 — Reinício inesperado".to_string(),
                code: format!("Event ID {}", event_id),
                culprit: "Queda de energia, travamento ou BSOD".to_string(),
                summary: "O sistema foi reiniciado sem concluir o desligamento normal.".to_string(),
                fix: "Confira se ocorreu no mesmo horário de uma Tela Azul ou falta de energia.".to_string(),
            });
        }
    }

    (minidump_count, entries)
}

#[cfg(target_os = "linux")]
fn query_platform_events() -> (usize, Vec<SystemLogEntry>) {
    let crash_dir = Path::new("/var/crash");
    let crash_count = if crash_dir.exists() {
        fs::read_dir(crash_dir)
            .map(|rd| rd.flatten().count())
            .unwrap_or(0)
    } else {
        0
    };

    let mut entries = Vec::new();
    let Ok(output) = Command::new("journalctl")
        .args(["-p", "0..3", "-n", "15", "-o", "json", "--no-pager"])
        .output()
    else {
        return (crash_count, entries);
    };

    if !output.status.success() {
        return (crash_count, entries);
    }

    let text = String::from_utf8_lossy(&output.stdout);
    for (idx, line) in text.lines().enumerate() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let msg = val
            .get("MESSAGE")
            .and_then(|v| v.as_str())
            .unwrap_or("Erro de sistema")
            .to_string();
        let unit = val
            .get("_SYSTEMD_UNIT")
            .or_else(|| val.get("SYSLOG_IDENTIFIER"))
            .and_then(|v| v.as_str())
            .unwrap_or("kernel")
            .to_string();
        let prio = val
            .get("PRIORITY")
            .and_then(|v| v.as_str())
            .unwrap_or("3");

        let msg_lower = msg.to_lowercase();
        let category = if msg_lower.contains("nvme") || msg_lower.contains("ata") || msg_lower.contains("ext4") || msg_lower.contains("btrfs") {
            "disk"
        } else if prio == "0" || prio == "1" || prio == "2" || msg_lower.contains("panic") || msg_lower.contains("oom") {
            "bsod"
        } else {
            "power"
        };

        let severity = if category == "bsod" { "crit" } else { "warn" };

        entries.push(SystemLogEntry {
            id: format!("linux-journal-{}", idx),
            category: category.to_string(),
            severity: severity.to_string(),
            date: "Journald".to_string(),
            title: format!("{} ({})", unit, if category == "bsod" { "Erro Crítico" } else { "Aviso" }),
            code: format!("Prio {}", prio),
            culprit: unit,
            summary: msg,
            fix: "Verifique detalhes completos com 'journalctl -xe' no terminal.".to_string(),
        });
    }

    (crash_count, entries)
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn query_platform_events() -> (usize, Vec<SystemLogEntry>) {
    (0, Vec::new())
}

#[tauri::command]
pub async fn scan_system_logs() -> Result<SystemLogsReport, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let (minidump_count, entries) = query_platform_events();
        SystemLogsReport {
            minidump_count,
            entries,
        }
    })
    .await
    .map_err(|e| format!("Falha ao ler logs: {}", e))
}
