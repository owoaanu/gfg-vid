#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

fn main() {
    dotenvy::dotenv().ok();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::get_session,
            commands::toggle_cut,
            commands::bulk_toggle,
            commands::add_custom_cut,
            commands::delete_cut,
            commands::update_settings,
            commands::list_episodes,
            commands::finalize_project,
            commands::render_mp4,
            commands::save_uploaded_file,
            commands::list_input_files,
            commands::ingest_episode,
            commands::log_client,
            commands::pick_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
