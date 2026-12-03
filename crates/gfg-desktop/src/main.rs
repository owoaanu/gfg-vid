#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;

mod commands;
mod stream;

fn main() {
    dotenvy::dotenv().ok();

    // Start native HTTP Range streaming server on 127.0.0.1:0 for HTML5 Range requests
    let _ = tauri::async_runtime::block_on(async {
        stream::start_stream_server().await
    });

    tauri::Builder::default()
        .setup(|app| {
            // Register bundled resources dir so packaged ffmpeg/ffprobe are always discovered
            if let Ok(res_dir) = app.path().resource_dir() {
                gfg_core::media::set_bundled_resource_dir(res_dir);
            }
            // When running as an installed binary (outside the dev repo), pin mutable state
            // to the OS-standard writable app data directory instead of read-only Program Files / /usr/bin.
            if !gfg_core::paths::is_dev_workspace() {
                if let Ok(data_dir) = app.path().app_data_dir() {
                    gfg_core::paths::set_app_data_root(data_dir);
                }
            }
            let _ = gfg_core::paths::ensure_app_dirs_exist();
            let env_in_data = gfg_core::paths::app_data_root().join(".env");
            if env_in_data.is_file() {
                let _ = dotenvy::from_path(env_in_data);
            }
            Ok(())
        })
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
            commands::get_waveform,
            commands::generate_shorts,
            commands::save_shorts,
            commands::get_short_captions,
            commands::save_short_captions,
            commands::map_edited_to_source,
            commands::extract_preview_frame,
            commands::save_short_crop,
            commands::read_image_data_url,
            commands::list_system_fonts,
            commands::render_shorts,
            commands::save_finishing_config,
            commands::detect_callouts,
            commands::generate_youtube_kit,
            commands::render_master_episode,
            commands::render_master_preview,
            commands::save_uploaded_file,
            commands::list_input_files,
            commands::ingest_episode,
            commands::log_client,
            commands::pick_file,
            commands::get_stream_port,
            commands::get_app_settings,
            commands::save_app_settings,
            commands::pick_directory,
            commands::check_system_health,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
