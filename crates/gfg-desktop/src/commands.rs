use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use gfg_core::assets::AssetGenerator;
use gfg_core::config::ConfigManager;
use gfg_core::models::{
    CutCategory, CutSegment, EpisodeReviewState, ReviewMetrics, SeriesConfig, SpeakerIntro,
};
use gfg_core::packager::ProjectPackager;
use gfg_core::render::FFmpegRenderer;
use gfg_core::state::StateStore;
use gfg_core::vtt::seconds_to_timestamp;

#[derive(Serialize)]
pub struct SessionResponse {
    pub state: EpisodeReviewState,
    pub metrics: ReviewMetrics,
    pub series_config: SeriesConfig,
    pub media_path: String,
}

#[derive(Serialize, Deserialize)]
pub struct EpisodeSummary {
    pub episode_id: usize,
    pub title: String,
    pub duration: String,
    pub cuts: String,
    pub is_finalized: bool,
}

#[derive(Serialize)]
pub struct BundleResponse {
    pub bundle_dir: String,
    pub zip_path: String,
    pub zip_size_bytes: u64,
}

fn resolve_media(given: &str) -> PathBuf {
    let p = PathBuf::from(given);
    if p.exists() {
        p
    } else {
        let in_p = Path::new("input").join(p.file_name().unwrap_or_default());
        if in_p.exists() {
            in_p
        } else {
            p
        }
    }
}

#[tauri::command]
pub fn get_session(episode_id: usize) -> Result<SessionResponse, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Review state for Episode {} not found", episode_id))?;

    let metrics = store.calculate_metrics(&state);
    let config_mgr = ConfigManager::default();
    let series_config = config_mgr.load_series_config().unwrap_or_default();

    let resolved = resolve_media(&state.video_file);
    let media_path = resolved.to_string_lossy().to_string();

    Ok(SessionResponse {
        state,
        metrics,
        series_config,
        media_path,
    })
}

#[tauri::command]
pub fn toggle_cut(episode_id: usize, cut_id: usize, approved: Option<bool>) -> Result<bool, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let res = store
        .toggle_cut_approval(&mut state, cut_id, approved)
        .map_err(|e| e.to_string())?;

    Ok(res)
}

#[tauri::command]
pub fn bulk_toggle(
    episode_id: usize,
    category: Option<String>,
    approved: bool,
) -> Result<(), String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let cat_enum = match category.as_deref() {
        Some("TECHNICAL") => Some(CutCategory::Technical),
        Some("SEMANTIC") => Some(CutCategory::Semantic),
        Some("CUSTOM") => Some(CutCategory::Custom),
        _ => None,
    };

    store
        .bulk_set_approval(&mut state, cat_enum, approved)
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
pub fn add_custom_cut(
    episode_id: usize,
    start_sec: f64,
    end_sec: f64,
    reason: String,
    transcript_snippet: String,
    approved: bool,
) -> Result<CutSegment, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let cut = store
        .add_custom_cut(
            &mut state,
            start_sec,
            end_sec,
            CutCategory::Custom,
            reason,
            transcript_snippet,
            approved,
        )
        .map_err(|e| e.to_string())?;

    Ok(cut)
}

#[tauri::command]
pub fn delete_cut(episode_id: usize, cut_id: usize) -> Result<(), String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    store
        .delete_cut(&mut state, cut_id)
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
pub fn update_settings(
    episode_id: usize,
    padding_sec: Option<f64>,
    skip_assets: Option<bool>,
) -> Result<ReviewMetrics, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    store
        .update_settings(&mut state, padding_sec, skip_assets)
        .map_err(|e| e.to_string())?;

    let metrics = store.calculate_metrics(&state);
    Ok(metrics)
}

#[tauri::command]
pub fn list_episodes() -> Result<Vec<EpisodeSummary>, String> {
    let store = StateStore::default();
    let cache_dir = Path::new("cache/episodes");
    if !cache_dir.exists() {
        return Ok(Vec::new());
    }

    let mut state_files: Vec<PathBuf> = fs::read_dir(cache_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("ep_") && n.ends_with("_review_state.json"))
                .unwrap_or(false)
        })
        .collect();

    state_files.sort();

    let mut list = Vec::new();
    for sf in state_files {
        let stem = sf.file_stem().unwrap_or_default().to_string_lossy();
        let parts: Vec<&str> = stem.split('_').collect();
        if parts.len() >= 2 {
            if let Ok(ep_id) = parts[1].parse::<usize>() {
                if let Ok(Some(state)) = store.load_state(ep_id) {
                    let metrics = store.calculate_metrics(&state);
                    list.push(EpisodeSummary {
                        episode_id: ep_id,
                        title: state.title.clone(),
                        duration: seconds_to_timestamp(metrics.final_duration_sec, false),
                        cuts: format!("{}/{}", metrics.approved_cuts, metrics.total_cuts),
                        is_finalized: state.is_finalized,
                    });
                }
            }
        }
    }

    Ok(list)
}

#[tauri::command]
pub fn finalize_project(
    episode_id: usize,
    format: Option<String>,
    bundle_mode: Option<String>,
    fps: Option<f64>,
) -> Result<BundleResponse, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let config_mgr = ConfigManager::default();
    let ep_config = config_mgr.get_episode_config(episode_id).map_err(|e| e.to_string())?;
    let series_config = config_mgr.load_series_config().unwrap_or_default();

    let out_dir = PathBuf::from(
        ep_config
            .as_ref()
            .map(|c| c.output_dir.clone())
            .unwrap_or_else(|| "output".to_string()),
    );
    let _ = fs::create_dir_all(&out_dir);

    let mut lower_thirds_data: Vec<(SpeakerIntro, String)> = Vec::new();
    if !state.skip_asset_generation {
        let template_path = if !series_config.default_template_svg.is_empty() {
            Some(PathBuf::from(&series_config.default_template_svg))
        } else {
            None
        };
        let asset_gen = AssetGenerator::new(template_path);

        let speakers = if !state.speakers.is_empty() {
            state.speakers.clone()
        } else if let Some(ref ep) = ep_config {
            if !ep.primary_speaker.is_empty() {
                vec![SpeakerIntro {
                    speaker_name: ep.primary_speaker.clone(),
                    speaker_title: ep.primary_speaker_title.clone(),
                    timestamp_sec: 10.0,
                    duration_sec: 6.0,
                }]
            } else {
                vec![]
            }
        } else {
            vec![]
        };

        for sp in &speakers {
            let sanitized: String = sp
                .speaker_name
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect::<String>()
                .to_lowercase();
            let png_out = out_dir
                .join("assets")
                .join(format!("ep{:02}_lt_{}.png", episode_id, sanitized));

            let s_name = ep_config
                .as_ref()
                .map(|c| c.series_name.as_str())
                .unwrap_or("Webinar Series");
            let ep_title = ep_config
                .as_ref()
                .map(|c| c.title.as_str())
                .unwrap_or(&state.title);

            let _ = asset_gen.render_lower_third(
                &sp.speaker_name,
                &sp.speaker_title,
                &png_out,
                s_name,
                ep_title,
            );
            let abs_path = fs::canonicalize(&png_out).unwrap_or(png_out);
            lower_thirds_data.push((sp.clone(), abs_path.to_string_lossy().to_string()));
        }
    }

    let fmt_str = format.unwrap_or_else(|| "all".to_string()).to_lowercase();
    let formats: Vec<&str> = match fmt_str.as_str() {
        "kdenlive" => vec!["kdenlive"],
        "otio" => vec!["otio"],
        "fcpxml" => vec!["fcpxml"],
        "both" => vec!["kdenlive", "otio"],
        _ => vec!["kdenlive", "fcpxml", "otio"],
    };

    let project_title = format!("Episode {:02} - {}", episode_id, state.title);
    let project_slug = format!("episode_{:02}", episode_id);
    let v_path = resolve_media(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path)
        .unwrap_or(v_path)
        .to_string_lossy()
        .to_string();

    let b_mode = bundle_mode.unwrap_or_else(|| "full".to_string());
    let packager = ProjectPackager::new(fps.unwrap_or(30.0));

    let lower_thirds_ref = if lower_thirds_data.is_empty() {
        None
    } else {
        Some(lower_thirds_data.as_slice())
    };

    let res = packager
        .create_bundle(
            &state,
            &out_dir,
            Some(&project_title),
            Some(&project_slug),
            Some(&resolved_media),
            lower_thirds_ref,
            &formats,
            true,
            &b_mode,
        )
        .map_err(|e| e.to_string())?;

    state.is_finalized = true;
    if let Some(dest_video) = res.dest_video {
        state.video_file = dest_video;
    }
    let _ = store.save_state(&mut state);

    Ok(BundleResponse {
        bundle_dir: res.bundle_dir.to_string_lossy().to_string(),
        zip_path: res.zip_path.to_string_lossy().to_string(),
        zip_size_bytes: res.zip_size_bytes,
    })
}

#[tauri::command]
pub async fn render_mp4(episode_id: usize, quality: Option<String>) -> Result<String, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let config_mgr = ConfigManager::default();
    let ep_config = config_mgr.get_episode_config(episode_id).map_err(|e| e.to_string())?;
    let out_dir = PathBuf::from(
        ep_config
            .as_ref()
            .map(|c| c.output_dir.clone())
            .unwrap_or_else(|| "output".to_string()),
    );
    let _ = fs::create_dir_all(&out_dir);

    let v_path = resolve_media(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path).unwrap_or(v_path);

    let renderer = FFmpegRenderer::default();
    let out_mp4 = out_dir.join(format!("episode_{:02}_rough_cut.mp4", episode_id));
    let q = quality.unwrap_or_else(|| "draft".to_string());

    let rendered = renderer
        .render_rough_cut(
            &resolved_media,
            state.total_duration_sec,
            &state.cuts,
            state.padding_sec,
            None,
            Some(&out_mp4),
            &q,
            10.0,
        )
        .await
        .map_err(|e| e.to_string())?;

    Ok(rendered.to_string_lossy().to_string())
}
