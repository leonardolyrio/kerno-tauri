mod hardware;
mod logs_windows;
mod maintenance;
mod smart_windows;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            hardware::scan_system,
            hardware::poll_live_metrics,
            smart_windows::scan_extended_telemetry,
            maintenance::scan_cleanup_targets,
            maintenance::execute_cleanup,
            maintenance::get_optimizations_status,
            maintenance::toggle_optimization,
            maintenance::set_power_plan,
            maintenance::relaunch_as_admin,
            maintenance::list_background_services,
            maintenance::control_service,
            logs_windows::scan_system_logs
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o aplicativo Kerno");
}
