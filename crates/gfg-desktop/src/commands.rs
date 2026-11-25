use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use gfg_core::assets::AssetGenerator;
use gfg_core::config::ConfigManager;
use gfg_core::gemini::GeminiAnalyzer;
use gfg_core::models::{
    CutCategory, CutSegment, EpisodeReviewState, ReviewMetrics, SeriesConfig, SpeakerIntro,
    YouTubeChapter,
};
use gfg_core::packager::ProjectPackager;
use gfg_core::render::FFmpegRenderer;
use gfg_core::state::StateStore;
use gfg_core::vtt::{
    detect_mechanical_cuts, generate_editorial_transcript_text, parse_vtt_file,
    seconds_to_timestamp,
};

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

#[derive(Serialize)]
pub struct ToggleCutResponse {
    pub approved: bool,
    pub metrics: ReviewMetrics,
}

#[derive(Serialize)]
pub struct AddCutResponse {
    pub cut: CutSegment,
    pub metrics: ReviewMetrics,
}

#[tauri::command]
pub fn toggle_cut(
    episode_id: usize,
    cut_id: usize,
    approved: Option<bool>,
) -> Result<ToggleCutResponse, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let res = store
        .toggle_cut_approval(&mut state, cut_id, approved)
        .map_err(|e| e.to_string())?;

    let metrics = store.calculate_metrics(&state);
    Ok(ToggleCutResponse {
        approved: res,
        metrics,
    })
}

#[tauri::command]
pub fn bulk_toggle(
    episode_id: usize,
    category: Option<String>,
    approved: bool,
) -> Result<ReviewMetrics, String> {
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

    let metrics = store.calculate_metrics(&state);
    Ok(metrics)
}

#[tauri::command]
pub fn add_custom_cut(
    episode_id: usize,
    start_sec: f64,
    end_sec: f64,
    reason: Option<String>,
    transcript_snippet: Option<String>,
    approved: Option<bool>,
) -> Result<AddCutResponse, String> {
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
            reason.unwrap_or_else(|| "Manual custom cut".to_string()),
            transcript_snippet.unwrap_or_default(),
            approved.unwrap_or(true),
        )
        .map_err(|e| e.to_string())?;

    let metrics = store.calculate_metrics(&state);
    Ok(AddCutResponse { cut, metrics })
}

#[tauri::command]
pub fn delete_cut(episode_id: usize, cut_id: usize) -> Result<ReviewMetrics, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    store
        .delete_cut(&mut state, cut_id)
        .map_err(|e| e.to_string())?;

    let metrics = store.calculate_metrics(&state);
    Ok(metrics)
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
pub async fn finalize_project(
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

    let app_settings = get_app_settings().unwrap_or_default();
    let out_dir = PathBuf::from(
        if !app_settings.output_dir.trim().is_empty() && app_settings.output_dir != "output" {
            app_settings.output_dir.clone()
        } else {
            ep_config
                .as_ref()
                .map(|c| c.output_dir.clone())
                .unwrap_or_else(|| app_settings.output_dir.clone())
        },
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
    if !Path::new(&state.video_file).exists() {
        if let Some(dest_video) = res.dest_video {
            state.video_file = dest_video;
        }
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
    let app_settings = get_app_settings().unwrap_or_default();
    let out_dir = PathBuf::from(
        if !app_settings.output_dir.trim().is_empty() && app_settings.output_dir != "output" {
            app_settings.output_dir.clone()
        } else {
            ep_config
                .as_ref()
                .map(|c| c.output_dir.clone())
                .unwrap_or_else(|| app_settings.output_dir.clone())
        },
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

#[derive(Serialize)]
pub struct UploadResponse {
    pub status: String,
    pub filename: String,
    pub filepath: String,
    pub size_bytes: u64,
}

#[derive(Serialize)]
pub struct FilesResponse {
    pub videos: Vec<String>,
    pub transcripts: Vec<String>,
}

#[derive(Deserialize)]
pub struct IngestPayload {
    pub vtt_file: String,
    pub video_file: String,
    pub episode_id: usize,
    pub title: String,
    pub series_name: Option<String>,
    pub primary_speaker: Option<String>,
    pub primary_speaker_title: Option<String>,
    pub editorial_mode: Option<String>,
    pub min_silence_sec: Option<f64>,
}

#[tauri::command]
pub fn save_uploaded_file(filename: String, data: Vec<u8>) -> Result<UploadResponse, String> {
    let uploads_dir = Path::new("input").join("uploads");
    fs::create_dir_all(&uploads_dir).map_err(|e| e.to_string())?;

    let safe_filename = Path::new(&filename)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "uploaded_file".to_string());

    let target_path = uploads_dir.join(&safe_filename);
    fs::write(&target_path, &data).map_err(|e| e.to_string())?;

    let size_bytes = fs::metadata(&target_path)
        .map(|m| m.len())
        .unwrap_or(data.len() as u64);

    Ok(UploadResponse {
        status: "success".to_string(),
        filename: safe_filename,
        filepath: target_path.to_string_lossy().to_string(),
        size_bytes,
    })
}

#[tauri::command]
pub fn list_input_files() -> Result<FilesResponse, String> {
    let mut videos = Vec::new();
    let mut transcripts = Vec::new();

    let dirs = [Path::new("input"), Path::new("input/uploads")];
    for d in &dirs {
        if let Ok(entries) = fs::read_dir(d) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if path.is_file() {
                    let ext = path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    let path_str = path.to_string_lossy().to_string();
                    if matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "webm") {
                        if !videos.contains(&path_str) {
                            videos.push(path_str);
                        }
                    } else if ext == "vtt" && !transcripts.contains(&path_str) {
                        transcripts.push(path_str);
                    }
                }
            }
        }
    }

    videos.sort();
    transcripts.sort();

    Ok(FilesResponse {
        videos,
        transcripts,
    })
}

#[tauri::command]
pub async fn ingest_episode(payload: IngestPayload) -> Result<SessionResponse, String> {
    // 0. Resolve VTT path
    let vtt_path = {
        let p = PathBuf::from(&payload.vtt_file);
        if p.exists() {
            p
        } else if Path::new("input").join(&payload.vtt_file).exists() {
            Path::new("input").join(&payload.vtt_file)
        } else if Path::new("input/uploads").join(&payload.vtt_file).exists() {
            Path::new("input/uploads").join(&payload.vtt_file)
        } else {
            return Err(format!("VTT file not found: {}", payload.vtt_file));
        }
    };

    // Resolve Video path
    let video_path = {
        let p = PathBuf::from(&payload.video_file);
        if p.exists() {
            p
        } else if Path::new("input").join(&payload.video_file).exists() {
            Path::new("input").join(&payload.video_file)
        } else if Path::new("input/uploads").join(&payload.video_file).exists() {
            Path::new("input/uploads").join(&payload.video_file)
        } else {
            return Err(format!("Video file not found: {}", payload.video_file));
        }
    };

    // 1. Parse VTT
    let cues = parse_vtt_file(&vtt_path).map_err(|e| format!("Failed to parse WebVTT: {}", e))?;
    if cues.is_empty() {
        return Err("No cues found in WebVTT transcript".to_string());
    }

    let total_duration = cues.last().map(|c| c.end_sec).unwrap_or(0.0);
    let min_silence = payload.min_silence_sec.unwrap_or(1.5);

    // 2. Extract Mechanical Cuts
    let mut cuts = detect_mechanical_cuts(&cues, min_silence, true);

    // 3. Optional Gemini AI Analysis
    let analyzer = GeminiAnalyzer::default();
    let mut chapters = Vec::new();
    let mut speakers = Vec::new();
    let ed_mode = payload
        .editorial_mode
        .unwrap_or_else(|| "descript_aggressive".to_string());
    let series_name = payload
        .series_name
        .clone()
        .unwrap_or_else(|| "Webinar Series".to_string());

    if analyzer.api_key.is_some() {
        let transcript = generate_editorial_transcript_text(&cues, true);
        if let Ok(analysis) = analyzer
            .analyze_transcript(
                payload.episode_id,
                &transcript,
                &series_name,
                &payload.title,
                &ed_mode,
                Some(&cuts),
                false,
            )
            .await
        {
            // Merge semantic cuts
            for sem_cut in analysis.cuts {
                cuts.push(sem_cut);
            }
            chapters = analysis.chapters;
            speakers = analysis.speakers;
        }
    }

    // Fallbacks if empty
    if chapters.is_empty() {
        chapters.push(YouTubeChapter {
            time_str: "00:00:00".to_string(),
            seconds: 0.0,
            title: "Introduction".to_string(),
        });
    }

    if speakers.is_empty() {
        if let Some(name) = payload.primary_speaker {
            if !name.trim().is_empty() {
                speakers.push(SpeakerIntro {
                    speaker_name: name,
                    speaker_title: payload.primary_speaker_title.unwrap_or_default(),
                    timestamp_sec: 15.0,
                    duration_sec: 6.0,
                });
            }
        }
    }

    // Sort cuts chronologically
    cuts.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (idx, c) in cuts.iter_mut().enumerate() {
        c.id = idx + 1;
    }

    // 4. Create and Save EpisodeReviewState
    let mut state = EpisodeReviewState {
        episode_id: payload.episode_id,
        title: payload.title,
        series_name,
        video_file: video_path.to_string_lossy().to_string(),
        vtt_file: vtt_path.to_string_lossy().to_string(),
        total_duration_sec: total_duration,
        padding_sec: 0.25,
        skip_asset_generation: false,
        cuts,
        chapters,
        speakers,
        summary: String::new(),
        is_finalized: false,
        updated_at: String::new(),
    };

    let store = StateStore::default();
    store.save_state(&mut state).map_err(|e| e.to_string())?;

    let metrics = store.calculate_metrics(&state);
    let config_mgr = ConfigManager::default();
    let series_config = config_mgr.load_series_config().unwrap_or_default();
    let media_path = resolve_media(&state.video_file).to_string_lossy().to_string();

    Ok(SessionResponse {
        state,
        metrics,
        series_config,
        media_path,
    })
}

#[tauri::command]
pub fn log_client(level: String, message: String, context: Option<String>) {
    let tag = match level.to_uppercase().as_str() {
        "ERROR" => "\x1b[1;31m[FRONTEND ERROR]\x1b[0m",
        "WARN" => "\x1b[1;33m[FRONTEND WARN]\x1b[0m",
        "DEBUG" => "\x1b[1;35m[FRONTEND DEBUG]\x1b[0m",
        _ => "\x1b[1;36m[FRONTEND INFO]\x1b[0m",
    };

    if let Some(ctx) = context {
        eprintln!("{} [{}] {}", tag, ctx, message);
    } else {
        eprintln!("{} {}", tag, message);
    }
}

#[tauri::command]
pub fn pick_file(title: String, filter_ext: Vec<String>) -> Result<Option<String>, String> {
    // 1. Try zenity (standard on GNOME / Ubuntu Linux desktops)
    let mut cmd = std::process::Command::new("zenity");
    cmd.arg("--file-selection").arg(format!("--title={}", title));

    if !filter_ext.is_empty() {
        let pattern: Vec<String> = filter_ext.iter().map(|ext| format!("*.{}", ext)).collect();
        cmd.arg(format!("--file-filter=Supported files | {}", pattern.join(" ")));
    }

    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !path.is_empty() {
                return Ok(Some(path));
            }
        }
        return Ok(None);
    }

    // 2. Try kdialog (KDE desktops)
    let mut kcmd = std::process::Command::new("kdialog");
    kcmd.arg("--getopenfilename")
        .arg(".")
        .arg(format!("--title={}", title));

    if let Ok(out) = kcmd.output() {
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !path.is_empty() {
                return Ok(Some(path));
            }
        }
        return Ok(None);
    }

    Err("No native file dialog tool found (zenity or kdialog). You can enter the path manually.".to_string())
}

#[tauri::command]
pub fn get_stream_port() -> u16 {
    crate::stream::get_stream_port()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub project_name: String,
    pub default_speaker_name: String,
    pub default_speaker_title: String,
    pub output_dir: String,
    pub default_padding_sec: f64,
    pub min_silence_sec: f64,
    pub punch_in_zoom: bool,
    pub default_export_format: String,
    pub default_render_quality: String,
    pub gemini_api_key: String,
    pub branding_template_svg: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        let key = std::env::var("GEMINI_API_KEY").unwrap_or_default();
        Self {
            project_name: "Video Production Project".to_string(),
            default_speaker_name: "".to_string(),
            default_speaker_title: "".to_string(),
            output_dir: "output".to_string(),
            default_padding_sec: 0.25,
            min_silence_sec: 1.5,
            punch_in_zoom: true,
            default_export_format: "all".to_string(),
            default_render_quality: "draft".to_string(),
            gemini_api_key: key,
            branding_template_svg: "templates/lower_third_template.svg".to_string(),
        }
    }
}

pub fn settings_file_path() -> PathBuf {
    PathBuf::from("config/settings.json")
}

#[tauri::command]
pub fn get_app_settings() -> Result<AppSettings, String> {
    let p = settings_file_path();
    if p.exists() {
        if let Ok(content) = fs::read_to_string(&p) {
            if let Ok(mut settings) = serde_json::from_str::<AppSettings>(&content) {
                if settings.gemini_api_key.is_empty() {
                    if let Ok(env_k) = std::env::var("GEMINI_API_KEY") {
                        settings.gemini_api_key = env_k;
                    }
                }
                return Ok(settings);
            }
        }
    }
    Ok(AppSettings::default())
}

#[tauri::command]
pub fn save_app_settings(settings: AppSettings) -> Result<AppSettings, String> {
    let p = settings_file_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    if !settings.gemini_api_key.trim().is_empty() {
        std::env::set_var("GEMINI_API_KEY", settings.gemini_api_key.trim());
    }

    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(&p, json).map_err(|e| e.to_string())?;
    Ok(settings)
}

#[tauri::command]
pub fn pick_directory(title: String) -> Result<Option<String>, String> {
    // 1. Try zenity
    let mut cmd = std::process::Command::new("zenity");
    cmd.arg("--file-selection")
        .arg("--directory")
        .arg(format!("--title={}", title));

    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !path.is_empty() {
                return Ok(Some(path));
            }
        }
        return Ok(None);
    }

    // 2. Try kdialog
    let mut kcmd = std::process::Command::new("kdialog");
    kcmd.arg("--getexistingdirectory")
        .arg(".")
        .arg(format!("--title={}", title));

    if let Ok(out) = kcmd.output() {
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !path.is_empty() {
                return Ok(Some(path));
            }
        }
        return Ok(None);
    }

    Err("No native folder dialog tool found (zenity or kdialog).".to_string())
}


