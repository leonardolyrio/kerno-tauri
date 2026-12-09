use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupTarget {
    pub id: String,
    pub name: String,
    pub path: String,
    pub desc: String,
    pub size_gb: f64,
    pub size_bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupExecutionResult {
    pub total_freed_gb: f64,
    pub logs: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationItem {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub cmd: String,
    pub space_gb: f64,
    pub enabled: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationsPayload {
    pub active_power_plan: String,
    pub items: Vec<OptimizationItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationToggleResult {
    pub id: String,
    pub enabled: bool,
    pub message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceItem {
    pub name: String,
    pub display_name: String,
    pub status: String,
    pub kind: String,
    pub can_pause: bool,
}

fn bytes_to_gb(bytes: u64) -> f64 {
    let gb = bytes as f64 / 1_073_741_824.0;
    (gb * 100.0).round() / 100.0
}

fn dir_size(path: &Path) -> u64 {
    let mut total: u64 = 0;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            total = total.saturating_add(dir_size(&entry.path()));
        }
    }
    total
}

fn clean_directory_contents(path: &Path) -> (u64, usize, usize) {
    let mut freed_bytes: u64 = 0;
    let mut removed_count: usize = 0;
    let mut skipped_count: usize = 0;

    let Ok(entries) = fs::read_dir(path) else {
        return (0, 0, 0);
    };

    for entry in entries.flatten() {
        let item_path = entry.path();
        let Ok(meta) = entry.metadata() else {
            skipped_count += 1;
            continue;
        };

        if meta.is_file() {
            let len = meta.len();
            if fs::remove_file(&item_path).is_ok() {
                freed_bytes = freed_bytes.saturating_add(len);
                removed_count += 1;
            } else {
                skipped_count += 1;
            }
        } else if meta.is_dir() {
            let sub_size = dir_size(&item_path);
            if fs::remove_dir_all(&item_path).is_ok() {
                freed_bytes = freed_bytes.saturating_add(sub_size);
                removed_count += 1;
            } else {
                let (sub_freed, sub_rem, sub_skip) = clean_directory_contents(&item_path);
                freed_bytes = freed_bytes.saturating_add(sub_freed);
                removed_count += sub_rem;
                skipped_count += sub_skip;
            }
        }
    }

    (freed_bytes, removed_count, skipped_count)
}

fn run_cmd(program: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let combined = if stdout.is_empty() { stderr } else { stdout };
            (out.status.success(), combined)
        }
        Err(e) => (false, e.to_string()),
    }
}

#[cfg(target_os = "windows")]
fn run_ps(script: &str) -> (bool, String) {
    run_cmd(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    )
}

#[cfg(target_os = "windows")]
fn get_target_paths(id: &str) -> Vec<PathBuf> {
    let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let temp_env = std::env::var("TEMP").unwrap_or_default();

    match id {
        "win-temp" => {
            let mut paths = Vec::new();
            if !temp_env.is_empty() {
                paths.push(PathBuf::from(temp_env));
            }
            paths.push(PathBuf::from("C:\\Windows\\Temp"));
            paths
        }
        "shader-cache" => {
            let mut paths = Vec::new();
            if !local_app.is_empty() {
                paths.push(PathBuf::from(&local_app).join("NVIDIA\\DXCache"));
                paths.push(PathBuf::from(&local_app).join("D3DSCache"));
            }
            paths
        }
        "dev-cache" => {
            let mut paths = Vec::new();
            if !local_app.is_empty() {
                paths.push(PathBuf::from(&local_app).join("npm-cache"));
                paths.push(PathBuf::from(&local_app).join("pip\\Cache"));
            }
            paths
        }
        "wu-cache" => vec![PathBuf::from("C:\\Windows\\SoftwareDistribution\\Download")],
        _ => Vec::new(),
    }
}

#[cfg(target_os = "linux")]
fn get_target_paths(id: &str) -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let home_path = PathBuf::from(&home);
    match id {
        "linux-thumbs" => vec![home_path.join(".cache/thumbnails")],
        "dev-cache" => vec![
            home_path.join(".npm"),
            home_path.join(".cache/pip"),
            home_path.join(".cache/yarn"),
        ],
        "user-cache" => vec![home_path.join(".cache/mesa_shader_cache")],
        _ => Vec::new(),
    }
}

#[cfg(target_os = "windows")]
fn get_recycle_bin_bytes() -> u64 {
    let (_, out) = run_ps(
        "(New-Object -ComObject Shell.Application).NameSpace(0x0a).Items() | Measure-Object -Property Size -Sum | Select-Object -ExpandProperty Sum",
    );
    out.trim().parse::<u64>().unwrap_or(0)
}

#[cfg(target_os = "windows")]
#[tauri::command]
pub async fn scan_cleanup_targets() -> Result<Vec<CleanupTarget>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let definitions = [
            (
                "win-temp",
                "Arquivos Temporários do Windows",
                "%TEMP% e C:\\Windows\\Temp",
                "Restos de instaladores e logs temporários seguros para apagar.",
            ),
            (
                "shader-cache",
                "Cache de Shaders (NVIDIA / DirectX)",
                "%LOCALAPPDATA%\\NVIDIA\\DXCache + D3DSCache",
                "Shaders compilados antigos; o sistema recria automaticamente.",
            ),
            (
                "dev-cache",
                "Caches de Dev (npm e pip)",
                "%LOCALAPPDATA%\\npm-cache + pip\\Cache",
                "Pacotes baixados em cache que podem ser baixados de novo se precisar.",
            ),
            (
                "wu-cache",
                "Cache do Windows Update",
                "C:\\Windows\\SoftwareDistribution\\Download",
                "Instaladores de atualizações já aplicadas no sistema.",
            ),
        ];

        let mut targets = Vec::new();
        for (id, name, path_label, desc) in definitions {
            let mut size_bytes: u64 = 0;
            for p in get_target_paths(id) {
                if p.exists() {
                    size_bytes = size_bytes.saturating_add(dir_size(&p));
                }
            }
            targets.push(CleanupTarget {
                id: id.to_string(),
                name: name.to_string(),
                path: path_label.to_string(),
                desc: desc.to_string(),
                size_gb: bytes_to_gb(size_bytes),
                size_bytes,
            });
        }

        let rb_bytes = get_recycle_bin_bytes();
        targets.push(CleanupTarget {
            id: "recycle-bin".to_string(),
            name: "Lixeira do Sistema".to_string(),
            path: "Lixeira (todos os discos)".to_string(),
            desc: "Arquivos já excluídos aguardando remoção definitiva.".to_string(),
            size_gb: bytes_to_gb(rb_bytes),
            size_bytes: rb_bytes,
        });

        targets
    })
    .await
    .map_err(|e| format!("Falha ao escanear limpeza: {}", e))
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn scan_cleanup_targets() -> Result<Vec<CleanupTarget>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let definitions = [
            (
                "linux-thumbs",
                "Cache de Miniaturas (Thumbnails)",
                "~/.cache/thumbnails",
                "Miniaturas antigas de arquivos e imagens; recriadas sob demanda.",
            ),
            (
                "dev-cache",
                "Caches de Dev (npm, pip, yarn)",
                "~/.npm + ~/.cache/pip + ~/.cache/yarn",
                "Pacotes baixados em cache.",
            ),
            (
                "user-cache",
                "Cache de Shaders Mesa / GPU",
                "~/.cache/mesa_shader_cache",
                "Shaders compilados antigos de jogos e desktop.",
            ),
        ];

        let mut targets = Vec::new();
        for (id, name, path_label, desc) in definitions {
            let mut size_bytes: u64 = 0;
            for p in get_target_paths(id) {
                if p.exists() {
                    size_bytes = size_bytes.saturating_add(dir_size(&p));
                }
            }
            targets.push(CleanupTarget {
                id: id.to_string(),
                name: name.to_string(),
                path: path_label.to_string(),
                desc: desc.to_string(),
                size_gb: bytes_to_gb(size_bytes),
                size_bytes,
            });
        }
        targets
    })
    .await
    .map_err(|e| format!("Falha ao escanear limpeza: {}", e))
}

#[tauri::command]
pub async fn execute_cleanup(target_ids: Vec<String>) -> Result<CleanupExecutionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut total_freed: u64 = 0;
        let mut logs: Vec<String> = Vec::new();

        for id in target_ids {
            #[cfg(target_os = "windows")]
            if id == "recycle-bin" {
                let before = get_recycle_bin_bytes();
                let (ok, err) = run_ps("Clear-RecycleBin -Force -ErrorAction SilentlyContinue");
                if ok {
                    total_freed = total_freed.saturating_add(before);
                    logs.push(format!(
                        "REMOVIDO {:.2} GB · Lixeira esvaziada.",
                        bytes_to_gb(before)
                    ));
                } else {
                    logs.push(format!("AVISO · Lixeira: {}", err));
                }
                continue;
            }

            let paths = get_target_paths(&id);
            for p in paths {
                if !p.exists() {
                    continue;
                }
                let (freed, removed, skipped) = clean_directory_contents(&p);
                total_freed = total_freed.saturating_add(freed);
                logs.push(format!(
                    "REMOVIDO {:.2} GB · {} ({} itens apagados, {} em uso ignorados)",
                    bytes_to_gb(freed),
                    p.display(),
                    removed,
                    skipped
                ));
            }
        }

        let total_gb = bytes_to_gb(total_freed);
        logs.push(format!("RESUMO: {:.2} GB liberados nesta execução.", total_gb));

        CleanupExecutionResult {
            total_freed_gb: total_gb,
            logs,
        }
    })
    .await
    .map_err(|e| format!("Falha na limpeza: {}", e))
}

#[cfg(target_os = "windows")]
fn read_reg_dword(path: &str, name: &str) -> Option<u32> {
    let script = format!(
        "(Get-ItemProperty -Path '{}' -Name '{}' -ErrorAction SilentlyContinue).'{}'",
        path, name, name
    );
    let (ok, out) = run_ps(&script);
    if ok {
        out.trim().parse::<u32>().ok()
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn detect_power_plan() -> String {
    let (ok, out) = run_ps("[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; powercfg /getactivescheme");
    if !ok {
        return "balanced".to_string();
    }
    let lower = out.to_lowercase();
    if lower.contains("e9a42b02-d5df-448d-aa00-03f14749eb61")
        || lower.contains("desempenho máximo")
        || lower.contains("desempenho maximo")
        || lower.contains("ultimate")
    {
        "ultimate".to_string()
    } else if lower.contains("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c")
        || lower.contains("alto desempenho")
        || lower.contains("high performance")
    {
        "high".to_string()
    } else {
        "balanced".to_string()
    }
}

#[cfg(target_os = "windows")]
#[tauri::command]
pub async fn get_optimizations_status() -> Result<OptimizationsPayload, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let hiber_exists = Path::new("C:\\hiberfil.sys").exists();
        let hiber_size = if hiber_exists {
            fs::metadata("C:\\hiberfil.sys")
                .map(|m| bytes_to_gb(m.len()))
                .unwrap_or(12.8)
        } else {
            0.0
        };

        let (trim_ok, trim_out) = run_cmd("fsutil", &["behavior", "query", "DisableDeleteNotify"]);
        let trim_enabled = trim_ok && trim_out.contains("= 0");

        let game_dvr_off = read_reg_dword("HKCU:\\System\\GameConfigStore", "GameDVR_Enabled") == Some(0);
        let transparency_off = read_reg_dword("HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "EnableTransparency") == Some(0);

        let (mouse_ok, mouse_out) = run_ps("(Get-ItemProperty -Path 'HKCU:\\Control Panel\\Mouse' -Name 'MouseSpeed' -ErrorAction SilentlyContinue).MouseSpeed");
        let mouse_accel_off = mouse_ok && mouse_out.trim() == "0";

        let active_power_plan = detect_power_plan();

        OptimizationsPayload {
            active_power_plan,
            items: vec![
                OptimizationItem {
                    id: "hibernation".to_string(),
                    name: "Desativar Hibernação (hiberfil.sys)".to_string(),
                    desc: "Remove o arquivo oculto de hibernação em C:\\ sem afetar o modo Suspender (Sleep).".to_string(),
                    cmd: "powercfg /hibernate off".to_string(),
                    space_gb: hiber_size,
                    enabled: !hiber_exists,
                },
                OptimizationItem {
                    id: "trim-ssd".to_string(),
                    name: "TRIM automático nos SSDs".to_string(),
                    desc: "Mantém a velocidade de escrita e vida útil dos SSDs NVMe/SATA.".to_string(),
                    cmd: "fsutil behavior set DisableDeleteNotify 0".to_string(),
                    space_gb: 0.0,
                    enabled: trim_enabled,
                },
                OptimizationItem {
                    id: "gamedvr".to_string(),
                    name: "Desativar GameDVR (Gravação em 2º plano)".to_string(),
                    desc: "Evita captura oculta do Xbox Game Bar durante jogos, reduzindo engasgos.".to_string(),
                    cmd: "GameDVR_Enabled = 0".to_string(),
                    space_gb: 0.0,
                    enabled: game_dvr_off,
                },
                OptimizationItem {
                    id: "mouse-accel".to_string(),
                    name: "Desativar Aceleração de Mouse".to_string(),
                    desc: "Deixa a resposta do cursor 1:1 (melhora precisão em jogos FPS e uso diário).".to_string(),
                    cmd: "MouseSpeed = 0".to_string(),
                    space_gb: 0.0,
                    enabled: mouse_accel_off,
                },
                OptimizationItem {
                    id: "transparency".to_string(),
                    name: "Desativar Transparência do Windows".to_string(),
                    desc: "Reduz consumo de GPU/VRAM na barra de tarefas e janelas do Windows 11.".to_string(),
                    cmd: "EnableTransparency = 0".to_string(),
                    space_gb: 0.0,
                    enabled: transparency_off,
                },
            ],
        }
    })
    .await
    .map_err(|e| format!("Falha ao ler otimizações: {}", e))
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn get_optimizations_status() -> Result<OptimizationsPayload, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let gov = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
            .unwrap_or_default()
            .trim()
            .to_string();
        let active_power_plan = if gov == "performance" {
            "high".to_string()
        } else {
            "balanced".to_string()
        };

        let (trim_ok, trim_out) = run_cmd("systemctl", &["is-enabled", "fstrim.timer"]);
        let trim_enabled = trim_ok && trim_out.trim() == "enabled";

        let swappiness = fs::read_to_string("/proc/sys/vm/swappiness")
            .unwrap_or_default()
            .trim()
            .parse::<u32>()
            .unwrap_or(60);

        OptimizationsPayload {
            active_power_plan,
            items: vec![
                OptimizationItem {
                    id: "fstrim".to_string(),
                    name: "TRIM semanal automático nos SSDs (fstrim.timer)".to_string(),
                    desc: "Mantém a velocidade e vida útil dos SSDs NVMe/SATA no Linux.".to_string(),
                    cmd: "systemctl enable --now fstrim.timer".to_string(),
                    space_gb: 0.0,
                    enabled: trim_enabled,
                },
                OptimizationItem {
                    id: "swappiness".to_string(),
                    name: "Reduzir Swappiness (vm.swappiness=10)".to_string(),
                    desc: "Prioriza manter dados na RAM antes de usar swap em disco (ideal para 16+ GB RAM).".to_string(),
                    cmd: "sysctl -w vm.swappiness=10".to_string(),
                    space_gb: 0.0,
                    enabled: swappiness <= 15,
                },
            ],
        }
    })
    .await
    .map_err(|e| format!("Falha ao ler otimizações: {}", e))
}

#[cfg(target_os = "windows")]
#[tauri::command]
pub async fn set_power_plan(plan: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (ok, out) = match plan.as_str() {
            "balanced" => run_cmd("powercfg", &["/setactive", "381b4222-f694-41f0-9685-ff5bb260df2e"]),
            "high" => run_cmd("powercfg", &["/setactive", "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"]),
            "ultimate" => {
                let (_, list_out) = run_ps("[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; powercfg /list");
                let existing_guid = list_out
                    .lines()
                    .find(|l| {
                        let ll = l.to_lowercase();
                        ll.contains("desempenho máximo")
                            || ll.contains("desempenho maximo")
                            || ll.contains("ultimate")
                            || ll.contains("e9a42b02-d5df-448d-aa00-03f14749eb61")
                    })
                    .and_then(|l| l.split_whitespace().find(|w| w.len() == 36 && w.contains('-')))
                    .map(|g| g.to_string());

                let guid = if let Some(g) = existing_guid {
                    g
                } else {
                    let (_, dup) = run_cmd("powercfg", &["-duplicatescheme", "e9a42b02-d5df-448d-aa00-03f14749eb61"]);
                    dup.split_whitespace()
                        .find(|w| w.len() == 36 && w.contains('-'))
                        .unwrap_or("e9a42b02-d5df-448d-aa00-03f14749eb61")
                        .to_string()
                };
                run_cmd("powercfg", &["/setactive", &guid])
            }
            _ => return Err("Plano de energia inválido.".to_string()),
        };

        if ok {
            Ok(format!("Plano de energia alterado para '{}'.", plan))
        } else {
            Err(format!("Não foi possível alterar o plano: {}", out))
        }
    })
    .await
    .map_err(|e| format!("Falha ao alterar plano de energia: {}", e))?
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn set_power_plan(plan: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let gov = if plan == "balanced" { "powersave" } else { "performance" };
        let script = format!("for f in /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor; do echo {} > $f; done", gov);
        let (ok, out) = run_cmd("pkexec", &["sh", "-c", &script]);
        if ok {
            Ok(format!("CPU Governor alterado para '{}'.", gov))
        } else {
            Err(format!("Não foi possível alterar Governor: {}", out))
        }
    })
    .await
    .map_err(|e| format!("Falha ao alterar plano: {}", e))?
}

#[cfg(target_os = "windows")]
#[tauri::command]
pub async fn toggle_optimization(id: String, enable: bool) -> Result<OptimizationToggleResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (ok, output) = match id.as_str() {
            "hibernation" => {
                let arg = if enable { "off" } else { "on" };
                run_cmd("powercfg", &["/hibernate", arg])
            }
            "trim-ssd" => {
                let val = if enable { "0" } else { "1" };
                run_cmd("fsutil", &["behavior", "set", "DisableDeleteNotify", val])
            }
            "gamedvr" => {
                let v = if enable { 0 } else { 1 };
                let s = format!(
                    "Set-ItemProperty -Path 'HKCU:\\System\\GameConfigStore' -Name 'GameDVR_Enabled' -Value {} -Type DWord -Force; Set-ItemProperty -Path 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR' -Name 'AppCaptureEnabled' -Value {} -Type DWord -Force",
                    v, v
                );
                run_ps(&s)
            }
            "mouse-accel" => {
                let (spd, t1, t2) = if enable { ("0", "0", "0") } else { ("1", "6", "10") };
                let s = format!(
                    "Set-ItemProperty -Path 'HKCU:\\Control Panel\\Mouse' -Name 'MouseSpeed' -Value '{}' -Force; Set-ItemProperty -Path 'HKCU:\\Control Panel\\Mouse' -Name 'MouseThreshold1' -Value '{}' -Force; Set-ItemProperty -Path 'HKCU:\\Control Panel\\Mouse' -Name 'MouseThreshold2' -Value '{}' -Force",
                    spd, t1, t2
                );
                run_ps(&s)
            }
            "transparency" => {
                let v = if enable { 0 } else { 1 };
                let s = format!(
                    "Set-ItemProperty -Path 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize' -Name 'EnableTransparency' -Value {} -Type DWord -Force",
                    v
                );
                run_ps(&s)
            }
            _ => return Err("Otimização desconhecida".to_string()),
        };

        if ok {
            Ok(OptimizationToggleResult {
                id,
                enabled: enable,
                message: "Ajuste aplicado com sucesso.".to_string(),
            })
        } else {
            Err(format!(
                "Requer permissão de Administrador (clique em 'Abrir como Admin' no topo): {}",
                output
            ))
        }
    })
    .await
    .map_err(|e| format!("Falha ao aplicar otimização: {}", e))?
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn toggle_optimization(id: String, enable: bool) -> Result<OptimizationToggleResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (ok, output) = match id.as_str() {
            "fstrim" => {
                let act = if enable { "enable" } else { "disable" };
                run_cmd("pkexec", &["systemctl", act, "--now", "fstrim.timer"])
            }
            "swappiness" => {
                let val = if enable { "10" } else { "60" };
                run_cmd("pkexec", &["sysctl", "-w", &format!("vm.swappiness={}", val)])
            }
            _ => return Err("Otimização desconhecida".to_string()),
        };
        if ok {
            Ok(OptimizationToggleResult {
                id,
                enabled: enable,
                message: "Ajuste aplicado no Linux.".to_string(),
            })
        } else {
            Err(format!("Falha (autenticação cancelada ou erro): {}", output))
        }
    })
    .await
    .map_err(|e| format!("Falha ao aplicar otimização: {}", e))?
}

#[cfg(target_os = "windows")]
#[tauri::command]
pub async fn relaunch_as_admin(app: tauri::AppHandle) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Erro ao localizar executável: {}", e))?;
    let exe_str = exe.to_string_lossy().replace('\'', "''");
    let script = format!("Start-Process -FilePath '{}' -Verb RunAs", exe_str);
    let (ok, err) = run_ps(&script);
    if ok {
        app.exit(0);
        Ok(())
    } else {
        Err(format!("Elevação cancelada ou falhou: {}", err))
    }
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn relaunch_as_admin(app: tauri::AppHandle) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Erro ao localizar binário: {}", e))?;
    let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".to_string());
    let xauth = std::env::var("XAUTHORITY").unwrap_or_default();
    let status = Command::new("pkexec")
        .args([
            "env",
            &format!("DISPLAY={}", display),
            &format!("XAUTHORITY={}", xauth),
            &exe.to_string_lossy(),
        ])
        .spawn();
    match status {
        Ok(_) => {
            app.exit(0);
            Ok(())
        }
        Err(e) => Err(format!("Elevação pkexec falhou: {}", e)),
    }
}

#[tauri::command]
pub async fn list_background_services() -> Result<Vec<ServiceItem>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "windows")]
        {
            let script = r#"
                [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
                $results = @()
                $seenKeys = @{}

                $patterns = @('*jellyfin*', '*tailscale*', '*docker*', '*syncthing*', '*plex*', '*zerotier*', '*cloudflared*', '*postgres*', '*mysql*', '*sshd*', '*parsec*', '*anydesk*', '*rustdesk*')
                $svcs = Get-Service -ErrorAction SilentlyContinue | Where-Object {
                    $n = $_.Name.ToLower()
                    $d = $_.DisplayName.ToLower()
                    $hit = $false
                    foreach ($pat in $patterns) {
                        if ($n -like $pat -or $d -like $pat) { $hit = $true; break }
                    }
                    $hit
                } | Select-Object -First 12

                foreach ($s in $svcs) {
                    $key = $s.Name.ToLower()
                    $seenKeys[$key] = $true
                    $results += [PSCustomObject]@{
                        Name = $s.Name
                        DisplayName = $s.DisplayName
                        StatusStr = $s.Status.ToString()
                        Kind = 'service'
                        CanPause = [bool]$s.CanPauseAndContinue
                    }
                }

                $procTargets = @(
                    @{ Proc = 'jellyfin'; Alt = 'Jellyfin.Windows.Tray'; Label = 'Jellyfin Media Server'; Key = 'jellyfin' },
                    @{ Proc = 'syncthing'; Alt = ''; Label = 'Syncthing'; Key = 'syncthing' },
                    @{ Proc = 'Plex Media Server'; Alt = ''; Label = 'Plex Media Server'; Key = 'plex' },
                    @{ Proc = 'Docker Desktop'; Alt = ''; Label = 'Docker Desktop'; Key = 'docker' },
                    @{ Proc = 'rustdesk'; Alt = ''; Label = 'RustDesk'; Key = 'rustdesk' },
                    @{ Proc = 'cloudflared'; Alt = ''; Label = 'Cloudflared Tunnel'; Key = 'cloudflared' },
                    @{ Proc = 'ollama'; Alt = 'ollama app'; Label = 'Ollama'; Key = 'ollama' }
                )

                $runningProcs = Get-Process -ErrorAction SilentlyContinue
                foreach ($pt in $procTargets) {
                    $already = $false
                    foreach ($sk in $seenKeys.Keys) {
                        if ($sk -like "*$($pt.Key)*") { $already = $true; break }
                    }
                    if ($already) { continue }

                    $pMatch = $runningProcs | Where-Object {
                        $_.ProcessName -ieq $pt.Proc -or ($pt.Alt -ne '' -and $_.ProcessName -ieq $pt.Alt)
                    } | Select-Object -First 1

                    if ($pMatch) {
                        $results += [PSCustomObject]@{
                            Name = "proc:$($pMatch.ProcessName)"
                            DisplayName = $pt.Label
                            StatusStr = 'Running'
                            Kind = 'process'
                            CanPause = $false
                        }
                    }
                }

                @($results) | ConvertTo-Json -Compress
            "#;
            let (ok, out) = run_ps(script);
            if !ok || out.trim().is_empty() {
                return Vec::new();
            }
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&out) else {
                return Vec::new();
            };
            let arr = match val {
                serde_json::Value::Array(a) => a,
                obj @ serde_json::Value::Object(_) => vec![obj],
                _ => Vec::new(),
            };
            let mut items: Vec<ServiceItem> = arr
                .into_iter()
                .filter_map(|item| {
                    let name = item.get("Name")?.as_str()?.to_string();
                    let display_name = item.get("DisplayName")?.as_str()?.to_string();
                    let status = item.get("StatusStr")?.as_str()?.to_string();
                    let kind = item
                        .get("Kind")
                        .and_then(|v| v.as_str())
                        .unwrap_or("service")
                        .to_string();
                    let can_pause = item
                        .get("CanPause")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    Some(ServiceItem {
                        name,
                        display_name,
                        status,
                        kind,
                        can_pause,
                    })
                })
                .collect();
            items.sort_by_key(|s| match (s.status == "Running", s.kind == "process") {
                (true, true) => 0,
                (true, false) => 1,
                _ => 2,
            });
            items
        }
        #[cfg(target_os = "linux")]
        {
            let candidates = [
                ("jellyfin.service", "Jellyfin Media Server"),
                ("tailscaled.service", "Tailscale VPN"),
                ("docker.service", "Docker Engine"),
                ("syncthing.service", "Syncthing"),
                ("plexmediaserver.service", "Plex Media Server"),
                ("zerotier-one.service", "ZeroTier"),
                ("ssh.service", "OpenSSH Server"),
                ("sshd.service", "OpenSSH Daemon"),
                ("postgresql.service", "PostgreSQL"),
                ("rustdesk.service", "RustDesk"),
            ];
            let (ok_sys, list_sys) = run_cmd("systemctl", &["list-unit-files", "--type=service", "--no-legend"]);
            let (ok_usr, list_usr) = run_cmd("systemctl", &["--user", "list-unit-files", "--type=service", "--no-legend"]);
            let mut items = Vec::new();
            for (unit, label) in candidates {
                if ok_sys && list_sys.contains(unit) {
                    let (_, act) = run_cmd("systemctl", &["is-active", unit]);
                    let status = if act.trim() == "active" { "Running" } else { "Stopped" };
                    items.push(ServiceItem {
                        name: unit.to_string(),
                        display_name: label.to_string(),
                        status: status.to_string(),
                        kind: "service".to_string(),
                        can_pause: false,
                    });
                } else if ok_usr && list_usr.contains(unit) {
                    let (_, act) = run_cmd("systemctl", &["--user", "is-active", unit]);
                    let status = if act.trim() == "active" { "Running" } else { "Stopped" };
                    items.push(ServiceItem {
                        name: format!("user:{}", unit),
                        display_name: label.to_string(),
                        status: status.to_string(),
                        kind: "user_service".to_string(),
                        can_pause: false,
                    });
                }
            }
            items
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            Vec::new()
        }
    })
    .await
    .map_err(|e| format!("Falha ao listar serviços: {}", e))
}

#[tauri::command]
pub async fn control_service(name: String, action: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        let (ok, out) = {
            if let Some(proc_name) = name.strip_prefix("proc:") {
                let safe_proc = proc_name.replace('\'', "");
                let extra_jellyfin = if safe_proc.to_lowercase().contains("jellyfin") {
                    "Get-Process -Name 'jellyfin','Jellyfin.Windows.Tray' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue;"
                } else {
                    ""
                };
                let cmd_str = match action.as_str() {
                    "stop" => format!(
                        "{} Stop-Process -Name '{}' -Force -ErrorAction SilentlyContinue",
                        extra_jellyfin, safe_proc
                    ),
                    "restart" => format!(
                        "$exe = (Get-Process -Name '{}' -ErrorAction SilentlyContinue | Select-Object -First 1).Path; {} Stop-Process -Name '{}' -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 600; if ($exe) {{ Start-Process -FilePath $exe }}",
                        safe_proc, extra_jellyfin, safe_proc
                    ),
                    _ => return Err("Ação não suportada para aplicativo em segundo plano.".to_string()),
                };
                run_ps(&cmd_str)
            } else {
                let safe_name = name.replace('\'', "");
                let cmd_str = match action.as_str() {
                    "start" => format!("Start-Service -Name '{}' -ErrorAction Stop", safe_name),
                    "stop" => format!("Stop-Service -Name '{}' -Force -ErrorAction Stop", safe_name),
                    "restart" => format!("Restart-Service -Name '{}' -Force -ErrorAction Stop", safe_name),
                    "pause" => format!("Suspend-Service -Name '{}' -ErrorAction Stop", safe_name),
                    _ => return Err("Ação inválida.".to_string()),
                };
                run_ps(&cmd_str)
            }
        };
        #[cfg(target_os = "linux")]
        let (ok, out) = {
            let act = match action.as_str() {
                "start" => "start",
                "stop" | "pause" => "stop",
                "restart" => "restart",
                _ => return Err("Ação inválida.".to_string()),
            };
            if let Some(user_unit) = name.strip_prefix("user:") {
                run_cmd("systemctl", &["--user", act, user_unit])
            } else {
                run_cmd("pkexec", &["systemctl", act, &name])
            }
        };
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        let (ok, out) = (false, "Sistema não suportado".to_string());

        if ok {
            Ok(format!("Serviço '{}' atualizado ({}).", name.trim_start_matches("proc:").trim_start_matches("user:"), action))
        } else {
            Err(format!("Falha (pode exigir Admin/Root): {}", out))
        }
    })
    .await
    .map_err(|e| format!("Erro ao controlar serviço: {}", e))?
}
