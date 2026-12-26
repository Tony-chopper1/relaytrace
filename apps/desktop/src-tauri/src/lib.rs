#![forbid(unsafe_code)]

pub mod commands;
pub mod state;

use state::AppState;

/// Boots the RelayTrace Tauri v2 desktop application.
pub fn run() {
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("error: failed to initialize tokio runtime: {err}");
            std::process::exit(1);
        }
    };
    let app_state = match runtime.block_on(AppState::initialize()) {
        Ok(state) => state,
        Err(err) => {
            eprintln!("error: failed to initialize RelayTrace state: {err}");
            std::process::exit(1);
        }
    };

    let result = tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_projects,
            commands::init_project,
            commands::get_project_overview,
            commands::get_handoff_detail,
            commands::get_snapshot_diff,
            commands::decide_review,
            commands::take_snapshot,
            commands::get_project_graph,
            commands::get_handoff_packet,
            commands::submit_web_review,
            commands::run_local_verification,
            commands::export_trajectories,
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        eprintln!("error: Tauri runtime exited with error: {err}");
        std::process::exit(1);
    }
}
