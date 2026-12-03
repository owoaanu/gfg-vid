use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::Emitter;

use gfg_core::assets::{
    list_available_font_families, render_custom_overlay_png, render_gfg_callout_banner_png,
    render_gfg_speaker_lower_third_png, AssetGenerator, BrandedCardConfig, OverlayPlacement,
};
use gfg_core::audio::AudioAnalyzer;
use gfg_core::config::ConfigManager;
use gfg_core::gemini::{
    detect_callouts_with_gemini, generate_youtube_kit_with_gemini, GeminiAnalyzer,
    YouTubePublishingKit, DEFAULT_GEMINI_MODEL, PROFILE_GFG_CONVENER_PRAYER,
};
use gfg_core::media::{
    extract_preview_frame_data_url, extract_waveform_peaks, probe_media,
    read_image_file_as_data_url, resolve_ffmpeg_bin, resolve_ffprobe_bin, MediaInfo, WaveformData,
};
use gfg_core::models::{
    CropRect, CutCategory, CutSegment, EpisodeFinishingConfig, EpisodeReviewState, InfoCallout,
    ReviewMetrics, SeriesConfig, ShortCaptionCue, ShortClip, SpeakerIntro, TextStyleConfig,
    YouTubeChapter,
};
use gfg_core::packager::ProjectPackager;
use gfg_core::render::{
    FFmpegRenderer, MasterOverlaySpec, MasterQuality, MasterRenderPlan, RenderOptions,
};
use gfg_core::shorts::{
    build_short_captions_preview, detect_shorts_with_gemini,
    extract_source_subranges_for_edited_window, map_edited_time_to_source, render_short_clip,
    RenderedShort, ShortLayout, ShortRenderConfig, SubtitleStyle,
};
use gfg_core::state::StateStore;
use gfg_core::timeline::{
    calculate_keep_ranges, format_ass, format_srt, format_vtt, retime_chapters_to_timeline,
    retime_cues_to_timeline,
};
use gfg_core::transcribe::{load_word_timings_for_vtt, GroqTranscriber};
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
    pub ai_warning: Option<String>,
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
        return p;
    }
    let fname = p.file_name().unwrap_or_default();
    let in_p = gfg_core::paths::input_dir().join(fname);
    if in_p.exists() {
        return in_p;
    }
    let up_p = gfg_core::paths::uploads_dir().join(fname);
    if up_p.exists() {
        return up_p;
    }
    p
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
        ai_warning: None,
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
    let cache_dir = gfg_core::paths::episodes_cache_dir();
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
    let out_dir_raw = if !app_settings.output_dir.trim().is_empty() && app_settings.output_dir != "output" {
        app_settings.output_dir.clone()
    } else {
        ep_config
            .as_ref()
            .map(|c| c.output_dir.clone())
            .unwrap_or_else(|| app_settings.output_dir.clone())
    };
    let out_dir = gfg_core::paths::resolve_output_dir(&out_dir_raw);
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
    let mut media_info = probe_media(&resolved_media).await.unwrap_or_default();
    if let Some(explicit_fps) = fps {
        if explicit_fps > 1.0 {
            media_info.fps = explicit_fps;
        }
    }
    let packager = ProjectPackager::with_media_info(&media_info);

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
            app_settings.punch_in_zoom,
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

#[derive(Serialize, Clone)]
pub struct RenderProgressPayload {
    pub episode_id: usize,
    pub percent: f64,
    pub stage: String,
}

#[derive(Serialize)]
pub struct RenderResponse {
    pub output_path: String,
    pub subtitle_path: Option<String>,
    pub chapters_path: Option<String>,
    pub duration: String,
    pub loudnorm: bool,
    pub punch_in_zoom: bool,
}

#[tauri::command]
pub async fn render_mp4(
    app: tauri::AppHandle,
    episode_id: usize,
    quality: Option<String>,
    loudnorm: Option<bool>,
    punch_in_zoom: Option<bool>,
    burn_subtitles: Option<bool>,
) -> Result<RenderResponse, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let config_mgr = ConfigManager::default();
    let ep_config = config_mgr.get_episode_config(episode_id).map_err(|e| e.to_string())?;
    let app_settings = get_app_settings().unwrap_or_default();
    let out_dir_raw = if !app_settings.output_dir.trim().is_empty() && app_settings.output_dir != "output" {
        app_settings.output_dir.clone()
    } else {
        ep_config
            .as_ref()
            .map(|c| c.output_dir.clone())
            .unwrap_or_else(|| app_settings.output_dir.clone())
    };
    let out_dir = gfg_core::paths::resolve_output_dir(&out_dir_raw);
    let _ = fs::create_dir_all(&out_dir);

    let v_path = resolve_media(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path).unwrap_or(v_path);
    let media_info: MediaInfo = probe_media(&resolved_media).await.unwrap_or_default();

    let use_loudnorm = loudnorm.unwrap_or(app_settings.loudnorm);
    let use_punch_in = punch_in_zoom.unwrap_or(app_settings.punch_in_zoom);
    let use_burn_subs = burn_subtitles.unwrap_or(false);
    let q = quality.unwrap_or_else(|| app_settings.default_render_quality.clone());

    let out_mp4 = out_dir.join(format!("episode_{:02}_rough_cut.mp4", episode_id));

    // Generate re-timed companion subtitles & shifted YouTube chapters alongside the MP4
    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );
    let final_dur_sec: f64 = keeps.iter().map(|(s, e)| (e - s).max(0.0)).sum();

    let mut subtitle_path_out: Option<String> = None;
    let mut burn_ass_path: Option<PathBuf> = None;

    if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
        if let Ok(raw_cues) = parse_vtt_file(&state.vtt_file) {
            let retimed = retime_cues_to_timeline(&raw_cues, &keeps);
            if !retimed.is_empty() {
                let srt_out = out_dir.join(format!("episode_{:02}_rough_cut.srt", episode_id));
                if fs::write(&srt_out, format_srt(&retimed)).is_ok() {
                    subtitle_path_out = Some(srt_out.to_string_lossy().to_string());
                }
                if use_burn_subs {
                    let ass_out = out_dir.join(format!("episode_{:02}_rough_cut.ass", episode_id));
                    if fs::write(&ass_out, format_ass(&retimed, media_info.width, media_info.height))
                        .is_ok()
                    {
                        burn_ass_path = Some(ass_out);
                    }
                }
            }
        }
    }

    let mut chapters_path_out: Option<String> = None;
    if !state.chapters.is_empty() {
        let shifted = retime_chapters_to_timeline(&state.chapters, &keeps);
        let mut yt_text = format!("=== {} ===\n\nTIMESTAMPS / CHAPTERS:\n", state.title);
        for ch in &shifted {
            yt_text.push_str(&format!("{} {}\n", ch.time_str, ch.title));
        }
        let ch_out = out_dir.join(format!("episode_{:02}_chapters.txt", episode_id));
        if fs::write(&ch_out, yt_text).is_ok() {
            chapters_path_out = Some(ch_out.to_string_lossy().to_string());
        }
    }

    let options = RenderOptions {
        quality: q.clone(),
        crossfade_ms: 10.0,
        loudnorm: use_loudnorm,
        punch_in_zoom: use_punch_in,
        subtitle_path: burn_ass_path,
        source_width: media_info.width,
        source_height: media_info.height,
    };

    let renderer = FFmpegRenderer::default();
    let app_clone = app.clone();
    let _ = app.emit(
        "render-progress",
        RenderProgressPayload {
            episode_id,
            percent: 0.0,
            stage: format!("Encoding ({})...", q),
        },
    );

    let rendered = renderer
        .render_rough_cut_with_options(
            &resolved_media,
            state.total_duration_sec,
            &state.cuts,
            state.padding_sec,
            None,
            Some(&out_mp4),
            &options,
            move |pct| {
                let _ = app_clone.emit(
                    "render-progress",
                    RenderProgressPayload {
                        episode_id,
                        percent: pct,
                        stage: format!("Encoding MP4... {:.0}%", pct),
                    },
                );
            },
        )
        .await
        .map_err(|e| e.to_string())?;

    Ok(RenderResponse {
        output_path: rendered.to_string_lossy().to_string(),
        subtitle_path: subtitle_path_out,
        chapters_path: chapters_path_out,
        duration: seconds_to_timestamp(final_dur_sec, false),
        loudnorm: use_loudnorm,
        punch_in_zoom: use_punch_in,
    })
}

#[tauri::command]
pub async fn get_waveform(episode_id: usize) -> Result<WaveformData, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let v_path = resolve_media(&state.video_file);
    let resolved = fs::canonicalize(&v_path).unwrap_or(v_path);
    if !resolved.exists() {
        return Err(format!("Source media not found: {:?}", resolved));
    }

    // Target ~12-20 bins/sec for crisp zoomed waveforms while staying compact (~24k floats for 30 min)
    let bins_per_sec = if state.total_duration_sec > 3600.0 {
        10.0
    } else {
        20.0
    };

    extract_waveform_peaks(&resolved, bins_per_sec, None)
        .await
        .map_err(|e| e.to_string())
}

#[derive(Serialize, Clone)]
pub struct ShortsProgressPayload {
    pub episode_id: usize,
    pub completed: usize,
    pub total: usize,
    pub percent: f64,
    pub stage: String,
}

#[derive(Serialize)]
pub struct RenderShortsResponse {
    pub output_dir: String,
    pub rendered: Vec<RenderedShort>,
}

#[tauri::command]
pub async fn generate_shorts(
    episode_id: usize,
    count: Option<usize>,
    big_idea: Option<String>,
    action_focus: Option<String>,
) -> Result<Vec<ShortClip>, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    if state.vtt_file.is_empty() || !Path::new(&state.vtt_file).exists() {
        return Err("Transcript (.vtt) not found for this episode. Re-ingest the episode first.".to_string());
    }

    let raw_cues = parse_vtt_file(&state.vtt_file).map_err(|e| e.to_string())?;
    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );
    let retimed_cues = retime_cues_to_timeline(&raw_cues, &keeps);

    let app_settings = get_app_settings().unwrap_or_default();
    let gemini_key = if !app_settings.gemini_api_key.trim().is_empty() {
        app_settings.gemini_api_key.trim().to_string()
    } else {
        std::env::var("GEMINI_API_KEY").unwrap_or_default()
    };

    let effective_big_idea = big_idea
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let s = state.summary.trim();
            if s.is_empty() { None } else { Some(s) }
        });
    let effective_action_focus = action_focus
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut shorts = detect_shorts_with_gemini(
        &gemini_key,
        Some(app_settings.gemini_model.as_str()),
        &retimed_cues,
        &state.title,
        count.unwrap_or(5),
        effective_big_idea,
        effective_action_focus,
    )
    .await
    .map_err(|e| e.to_string())?;

    // Anchor each detected Short (and every multi-segment stitch piece) to raw source-video timestamps
    // so later edits to main-video cuts never shift the Short to the wrong part of the episode.
    for s in &mut shorts {
        s.source_start_sec = map_edited_time_to_source(s.start_sec, &keeps);
        s.source_end_sec = map_edited_time_to_source(s.end_sec, &keeps);
        for seg in &mut s.segments {
            seg.source_start_sec = map_edited_time_to_source(seg.start_sec, &keeps);
            seg.source_end_sec = map_edited_time_to_source(seg.end_sec, &keeps);
        }
    }

    state.shorts = shorts.clone();
    store.save_state(&mut state).map_err(|e| e.to_string())?;
    Ok(shorts)
}

#[tauri::command]
pub fn save_shorts(episode_id: usize, mut shorts: Vec<ShortClip>) -> Result<Vec<ShortClip>, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );

    for (idx, s) in shorts.iter_mut().enumerate() {
        s.id = idx + 1;
        let prev = state.shorts.iter().find(|p| p.id == s.id);
        let bounds_changed = prev
            .map(|p| (p.start_sec - s.start_sec).abs() > 0.05 || (p.end_sec - s.end_sec).abs() > 0.05)
            .unwrap_or(true);
        if s.source_start_sec.is_none() || s.source_end_sec.is_none() || bounds_changed {
            s.source_start_sec = map_edited_time_to_source(s.start_sec, &keeps);
            s.source_end_sec = map_edited_time_to_source(s.end_sec, &keeps);
        }
        // Keep single-segment mirror in sync when bounds are edited directly
        if s.segments.len() == 1 && bounds_changed {
            s.segments[0].start_sec = s.start_sec;
            s.segments[0].end_sec = s.end_sec;
            s.segments[0].source_start_sec = s.source_start_sec;
            s.segments[0].source_end_sec = s.source_end_sec;
        } else {
            for seg in &mut s.segments {
                if seg.source_start_sec.is_none() || seg.source_end_sec.is_none() {
                    seg.source_start_sec = map_edited_time_to_source(seg.start_sec, &keeps);
                    seg.source_end_sec = map_edited_time_to_source(seg.end_sec, &keeps);
                }
            }
        }

        let total_dur = if !s.segments.is_empty() {
            s.segments.iter().map(|seg| (seg.end_sec - seg.start_sec).max(0.0)).sum::<f64>()
        } else {
            (s.end_sec - s.start_sec).max(0.0)
        };
        s.duration_sec = (total_dur * 1000.0).round() / 1000.0;
    }

    state.shorts = shorts.clone();
    store.save_state(&mut state).map_err(|e| e.to_string())?;
    Ok(shorts)
}

#[tauri::command]
pub fn get_short_captions(
    episode_id: usize,
    clip_id: usize,
    tight_pacing: Option<bool>,
) -> Result<Vec<ShortCaptionCue>, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let clip = state
        .shorts
        .iter()
        .find(|s| s.id == clip_id)
        .ok_or_else(|| format!("Short clip #{} not found", clip_id))?;

    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );
    let raw_cues = if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
        parse_vtt_file(&state.vtt_file).unwrap_or_default()
    } else {
        Vec::new()
    };
    let source_words = if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
        load_word_timings_for_vtt(&state.vtt_file)
    } else {
        None
    };

    Ok(build_short_captions_preview(
        clip,
        &keeps,
        &state.cuts,
        &raw_cues,
        source_words.as_deref(),
        state.padding_sec,
        tight_pacing.unwrap_or(true),
    ))
}

#[tauri::command]
pub fn save_short_captions(
    episode_id: usize,
    clip_id: usize,
    captions: Option<Vec<ShortCaptionCue>>,
) -> Result<ShortClip, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let cleaned = captions.and_then(|list| {
        let filtered: Vec<ShortCaptionCue> = list
            .into_iter()
            .filter(|c| !c.text.trim().is_empty() && c.end_sec > c.start_sec)
            .map(|mut c| {
                c.text = c.text.trim().to_string();
                c
            })
            .collect();
        if filtered.is_empty() {
            None
        } else {
            Some(filtered)
        }
    });

    let updated = {
        let clip = state
            .shorts
            .iter_mut()
            .find(|s| s.id == clip_id)
            .ok_or_else(|| format!("Short clip #{} not found", clip_id))?;
        clip.custom_captions = cleaned;
        clip.clone()
    };

    store.save_state(&mut state).map_err(|e| e.to_string())?;
    Ok(updated)
}

#[tauri::command]
pub fn map_edited_to_source(episode_id: usize, edited_sec: f64) -> Result<f64, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );

    Ok(map_edited_time_to_source(edited_sec, &keeps).unwrap_or(0.0))
}

#[tauri::command]
pub async fn extract_preview_frame(
    episode_id: usize,
    timestamp_sec: Option<f64>,
) -> Result<String, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let v_path = resolve_media(&state.video_file);
    let resolved = fs::canonicalize(&v_path).unwrap_or(v_path);
    if !resolved.exists() {
        return Err(format!("Source media not found: {:?}", resolved));
    }

    let ts = if let Some(t) = timestamp_sec {
        t.clamp(0.0, state.total_duration_sec.max(0.0))
    } else {
        // Default to the midpoint of the cleaned teaching so we capture the Convener on camera!
        let keeps = calculate_keep_ranges(
            &state.cuts,
            state.total_duration_sec,
            state.padding_sec,
            0.15,
        );
        let edited_dur: f64 = keeps.iter().map(|(s, e)| (e - s).max(0.0)).sum();
        map_edited_time_to_source(edited_dur * 0.35, &keeps)
            .unwrap_or((state.total_duration_sec * 0.35).max(1.0))
    };

    extract_preview_frame_data_url(&resolved, ts)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_short_crop(
    episode_id: usize,
    crop: Option<CropRect>,
) -> Result<Option<CropRect>, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let clamped = crop.map(|c| c.clamped());
    state.short_crop = clamped;
    store.save_state(&mut state).map_err(|e| e.to_string())?;
    Ok(clamped)
}

#[tauri::command]
pub fn read_image_data_url(path: String) -> Result<String, String> {
    read_image_file_as_data_url(path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_system_fonts() -> Vec<String> {
    list_available_font_families()
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn render_shorts(
    app: tauri::AppHandle,
    episode_id: usize,
    layout: Option<String>,
    burn_captions: Option<bool>,
    subtitle_style: Option<String>,
    loudnorm: Option<bool>,
    tight_pacing: Option<bool>,
    punch_in_zoom: Option<bool>,
    crop: Option<CropRect>,
    series_hashtag: Option<String>,
    card_title: Option<String>,
    org_name: Option<String>,
    logo_path: Option<String>,
    bg_image_path: Option<String>,
    bg_color: Option<String>,
    logo_scale_pct: Option<u32>,
    caption_font_size: Option<u32>,
    tag_style: Option<TextStyleConfig>,
    title_style: Option<TextStyleConfig>,
    caption_style: Option<TextStyleConfig>,
) -> Result<RenderShortsResponse, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let selected: Vec<ShortClip> = state
        .shorts
        .iter()
        .filter(|s| s.selected && (s.end_sec > s.start_sec || !s.segments.is_empty()))
        .cloned()
        .collect();

    if selected.is_empty() {
        return Err("No Short clips are selected for export.".to_string());
    }

    let app_settings = get_app_settings().unwrap_or_default();
    let out_root = gfg_core::paths::resolve_output_dir(&app_settings.output_dir);
    let shorts_dir = out_root.join(format!("episode_{:02}_shorts", episode_id));
    fs::create_dir_all(&shorts_dir).map_err(|e| e.to_string())?;

    let v_path = resolve_media(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path).unwrap_or(v_path);

    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );
    let raw_cues = if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
        parse_vtt_file(&state.vtt_file).unwrap_or_default()
    } else {
        Vec::new()
    };
    let source_words = if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
        load_word_timings_for_vtt(&state.vtt_file)
    } else {
        None
    };

    let layout_enum = ShortLayout::from_str_lossy(layout.as_deref().unwrap_or("branded_card"));
    let sub_style = SubtitleStyle::from_str_lossy(
        subtitle_style
            .as_deref()
            .unwrap_or(&app_settings.short_subtitle_style),
    );
    let use_captions = burn_captions.unwrap_or(true);
    let use_loudnorm = loudnorm.unwrap_or(app_settings.loudnorm);
    let use_tight_pacing = tight_pacing.unwrap_or(true);
    let use_punch_in = punch_in_zoom.unwrap_or(app_settings.punch_in_zoom);
    let effective_crop = crop.or(state.short_crop);

    let hashtag = series_hashtag
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app_settings.series_hashtag.clone());
    let ep_tag = if hashtag.trim().is_empty() {
        format!("EPISODE {}", episode_id)
    } else {
        format!("{} - EPISODE {}", hashtag.trim(), episode_id)
    };
    let title_for_card = card_title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| state.title.clone());
    let chosen_bg_color = bg_color
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app_settings.short_bg_color.clone());
    let chosen_logo = logo_path
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            let s = app_settings.org_logo_path.trim();
            if s.is_empty() { None } else { Some(s.to_string()) }
        });
    let chosen_bg_img = bg_image_path
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            let s = app_settings.short_bg_image_path.trim();
            if s.is_empty() { None } else { Some(s.to_string()) }
        });
    let chosen_org = org_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app_settings.project_name.clone());

    let chosen_logo_scale = logo_scale_pct
        .unwrap_or(app_settings.short_logo_scale_pct)
        .clamp(60, 150);
    let chosen_caption_fs = caption_font_size
        .unwrap_or(app_settings.short_caption_font_size)
        .clamp(32, 72);
    let chosen_caption_style = caption_style.unwrap_or_else(|| {
        TextStyleConfig::new("DejaVu Sans", chosen_caption_fs, "bold")
    });
    let chosen_tag_style = tag_style
        .unwrap_or_else(|| TextStyleConfig::new("DejaVu Sans", 64, "bold_italic"));
    let chosen_title_style = title_style
        .unwrap_or_else(|| TextStyleConfig::new("DejaVu Sans", 50, "bold_italic"));

    let render_cfg = ShortRenderConfig {
        layout: layout_enum,
        burn_captions: use_captions,
        subtitle_style: sub_style,
        caption_style: chosen_caption_style,
        loudnorm: use_loudnorm,
        tight_pacing: use_tight_pacing,
        punch_in_zoom: use_punch_in,
        main_padding_sec: state.padding_sec,
        crop: effective_crop,
        branded_card: Some(BrandedCardConfig {
            org_name: chosen_org,
            logo_path: chosen_logo,
            bg_image_path: chosen_bg_img,
            bg_color: chosen_bg_color.clone(),
            bg_wave_color: "#0C4816".to_string(),
            tag_text: ep_tag,
            episode_title: title_for_card,
            accent_color: chosen_bg_color,
            logo_scale_pct: chosen_logo_scale,
            tag_style: chosen_tag_style,
            title_style: chosen_title_style,
        }),
    };

    let total = selected.len();
    let mut rendered = Vec::with_capacity(total);
    let ffmpeg_bin = resolve_ffmpeg_bin();

    for (idx, clip) in selected.iter().enumerate() {
        let pct = ((idx as f64) / (total as f64) * 100.0).round();
        let _ = app.emit(
            "shorts-progress",
            ShortsProgressPayload {
                episode_id,
                completed: idx,
                total,
                percent: pct,
                stage: format!("Rendering Short {}/{}: {}", idx + 1, total, clip.title),
            },
        );

        let item = render_short_clip(
            &resolved_media,
            episode_id,
            clip,
            &keeps,
            &state.cuts,
            &raw_cues,
            source_words.as_deref(),
            &shorts_dir,
            &render_cfg,
            &ffmpeg_bin,
        )
        .await
        .map_err(|e| e.to_string())?;
        rendered.push(item);
    }

    let _ = app.emit(
        "shorts-progress",
        ShortsProgressPayload {
            episode_id,
            completed: total,
            total,
            percent: 100.0,
            stage: format!("Exported {} Short clips!", total),
        },
    );

    Ok(RenderShortsResponse {
        output_dir: shorts_dir.to_string_lossy().to_string(),
        rendered,
    })
}

#[derive(Serialize)]
pub struct MasterRenderResponse {
    pub output_path: String,
    pub output_dir: String,
    pub subtitle_srt_path: Option<String>,
    pub chapters_path: Option<String>,
    pub publishing_kit_path: Option<String>,
    pub duration_sec: f64,
    pub content_offset_sec: f64,
    pub overlays_applied: usize,
}

fn non_empty_path(ep_val: &Option<String>, global_val: &str) -> Option<PathBuf> {
    let raw = ep_val
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let g = global_val.trim();
            if g.is_empty() { None } else { Some(g) }
        })?;
    let p = PathBuf::from(raw);
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

/// Computes exact `intro_dur + thumbnail_hold_sec` offset in seconds before the Convener's opening prayer.
async fn compute_master_content_offset(
    finishing: &EpisodeFinishingConfig,
    app_settings: &AppSettings,
) -> (f64, f64, f64) {
    let intro_dur = if let Some(intro_p) = non_empty_path(
        &finishing.intro_video_path,
        &app_settings.default_intro_video_path,
    ) {
        probe_media(&intro_p)
            .await
            .map(|m| m.duration_sec.max(0.5))
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let thumb_dur = if finishing
        .thumbnail_image_path
        .as_deref()
        .map(|s| !s.trim().is_empty() && Path::new(s.trim()).exists())
        .unwrap_or(false)
        && finishing.thumbnail_hold_sec > 0.1
    {
        finishing.thumbnail_hold_sec.clamp(0.5, 15.0)
    } else {
        0.0
    };
    (intro_dur, thumb_dur, intro_dur + thumb_dur)
}

fn shift_chapters_for_master(
    chapters: &[YouTubeChapter],
    keeps: &[(f64, f64)],
    content_offset_sec: f64,
) -> Vec<YouTubeChapter> {
    let retimed = retime_chapters_to_timeline(chapters, keeps);
    let mut shifted = Vec::new();
    if content_offset_sec >= 0.5 {
        shifted.push(YouTubeChapter {
            time_str: "00:00".to_string(),
            seconds: 0.0,
            title: "Intro".to_string(),
        });
    }
    for ch in retimed {
        let s = ((ch.seconds + content_offset_sec) * 1000.0).round() / 1000.0;
        let ts = if s >= 3600.0 {
            seconds_to_timestamp(s, false)
        } else {
            let total_s = s.round() as u64;
            format!("{:02}:{:02}", total_s / 60, total_s % 60)
        };
        shifted.push(YouTubeChapter {
            time_str: ts,
            seconds: s,
            title: ch.title,
        });
    }
    if shifted.is_empty() {
        shifted.push(YouTubeChapter {
            time_str: "00:00".to_string(),
            seconds: 0.0,
            title: "Opening Prayer & Teaching".to_string(),
        });
    }
    shifted
}

#[tauri::command]
pub fn save_finishing_config(
    episode_id: usize,
    mut finishing: EpisodeFinishingConfig,
) -> Result<EpisodeFinishingConfig, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    for (idx, c) in finishing.callouts.iter_mut().enumerate() {
        c.id = idx + 1;
        c.time_sec = c.time_sec.max(0.0);
        c.duration_sec = c.duration_sec.clamp(2.0, 20.0);
    }
    state.finishing = finishing.clone();
    store.save_state(&mut state).map_err(|e| e.to_string())?;
    Ok(finishing)
}

#[tauri::command]
pub async fn detect_callouts(episode_id: usize) -> Result<Vec<InfoCallout>, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    if state.vtt_file.is_empty() || !Path::new(&state.vtt_file).exists() {
        return Err("Transcript (.vtt) not found for this episode.".to_string());
    }

    let raw_cues = parse_vtt_file(&state.vtt_file).map_err(|e| e.to_string())?;
    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );
    let retimed_cues = retime_cues_to_timeline(&raw_cues, &keeps);

    let app_settings = get_app_settings().unwrap_or_default();
    let gemini_key = if !app_settings.gemini_api_key.trim().is_empty() {
        app_settings.gemini_api_key.trim().to_string()
    } else {
        std::env::var("GEMINI_API_KEY").unwrap_or_default()
    };

    let callouts = detect_callouts_with_gemini(
        &gemini_key,
        Some(app_settings.gemini_model.as_str()),
        &retimed_cues,
        &state.title,
        &app_settings.org_website_domain,
    )
    .await
    .map_err(|e| e.to_string())?;

    state.finishing.callouts = callouts.clone();
    store.save_state(&mut state).map_err(|e| e.to_string())?;
    Ok(callouts)
}

#[tauri::command]
pub async fn generate_youtube_kit(episode_id: usize) -> Result<YouTubePublishingKit, String> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let app_settings = get_app_settings().unwrap_or_default();
    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );
    let retimed_cues = if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
        parse_vtt_file(&state.vtt_file)
            .map(|c| retime_cues_to_timeline(&c, &keeps))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let (_, _, content_offset) = compute_master_content_offset(&state.finishing, &app_settings).await;
    let shifted_chapters = shift_chapters_for_master(&state.chapters, &keeps, content_offset);

    let gemini_key = if !app_settings.gemini_api_key.trim().is_empty() {
        app_settings.gemini_api_key.trim().to_string()
    } else {
        std::env::var("GEMINI_API_KEY").unwrap_or_default()
    };

    let kit = generate_youtube_kit_with_gemini(
        &gemini_key,
        Some(app_settings.gemini_model.as_str()),
        &retimed_cues,
        episode_id,
        &state.title,
        &state.series_name,
        &app_settings.series_hashtag,
        &shifted_chapters,
        &app_settings.org_website_domain,
    )
    .await
    .map_err(|e| e.to_string())?;

    state.finishing.youtube_title = kit.title.clone();
    state.finishing.youtube_description = kit.description.clone();
    state.finishing.youtube_tags = kit.tags.clone();
    store.save_state(&mut state).map_err(|e| e.to_string())?;
    Ok(kit)
}

#[tauri::command]
pub async fn render_master_episode(
    app: tauri::AppHandle,
    episode_id: usize,
    quality: Option<String>,
    loudnorm: Option<bool>,
    punch_in_zoom: Option<bool>,
    burn_subtitles: Option<bool>,
) -> Result<MasterRenderResponse, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let app_settings = get_app_settings().unwrap_or_default();
    let v_path = resolve_media(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path).unwrap_or(v_path);
    if !resolved_media.exists() {
        return Err(format!("Source media not found: {:?}", resolved_media));
    }

    let media_info = probe_media(&resolved_media).await.unwrap_or_default();
    let finishing = &state.finishing;

    let out_root = gfg_core::paths::resolve_output_dir(&app_settings.output_dir);
    let master_dir = out_root.join(format!("episode_{:02}_master", episode_id));
    let overlays_dir = master_dir.join("_overlays");
    fs::create_dir_all(&overlays_dir).map_err(|e| e.to_string())?;

    let intro_path = non_empty_path(
        &finishing.intro_video_path,
        &app_settings.default_intro_video_path,
    );
    let thumb_path = finishing
        .thumbnail_image_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && Path::new(s).exists())
        .map(PathBuf::from);
    let outro_path = non_empty_path(
        &finishing.outro_image_path,
        &app_settings.default_outro_image_path,
    );
    let bg_music_path = non_empty_path(
        &finishing.bg_music_path,
        &app_settings.default_bg_music_path,
    );

    let (_, _, content_offset) = compute_master_content_offset(finishing, &app_settings).await;

    // Generate or position Speaker Lower-Third + Centered Info Callout transparent 1920x1080 PNGs
    let mut overlays: Vec<MasterOverlaySpec> = Vec::new();
    if finishing.show_speaker_lower_third {
        let lt_out = overlays_dir.join("speaker_lower_third.png");
        let custom_lt = non_empty_path(
            &finishing.custom_speaker_lt_png,
            &app_settings.default_speaker_lt_png_path,
        );
        let rendered_ok = if let Some(ref cp) = custom_lt {
            render_custom_overlay_png(
                cp.to_str().unwrap_or_default(),
                OverlayPlacement::SpeakerLowerLeft,
                &lt_out,
            )
            .is_ok()
        } else {
            let speaker_name = if !finishing.speaker_name.trim().is_empty() {
                finishing.speaker_name.trim().to_string()
            } else if !app_settings.default_speaker_name.trim().is_empty() {
                app_settings.default_speaker_name.trim().to_string()
            } else {
                "Joseph Mayaki".to_string()
            };
            let speaker_role = if !finishing.speaker_role.trim().is_empty() {
                finishing.speaker_role.trim().to_string()
            } else if !app_settings.default_speaker_title.trim().is_empty() {
                app_settings.default_speaker_title.trim().to_string()
            } else {
                "CONVENER".to_string()
            };
            render_gfg_speaker_lower_third_png(
                &speaker_name,
                &speaker_role,
                Some(&finishing.speaker_name_style),
                Some(&finishing.speaker_role_style),
                &lt_out,
            )
            .is_ok()
        };

        if rendered_ok {
            overlays.push(MasterOverlaySpec {
                png_path: lt_out,
                start_sec: content_offset + finishing.speaker_lt_start_sec.max(0.0),
                duration_sec: finishing.speaker_lt_duration_sec.clamp(2.0, 20.0),
            });
        }
    }

    for callout in finishing.callouts.iter().filter(|c| c.enabled && !c.text.trim().is_empty()) {
        let co_out = overlays_dir.join(format!("callout_{:02}.png", callout.id));
        let rendered_ok = if let Some(ref cp) = callout.custom_png_path {
            if !cp.trim().is_empty() && Path::new(cp.trim()).exists() {
                render_custom_overlay_png(cp.trim(), OverlayPlacement::CenteredCallout, &co_out)
                    .is_ok()
            } else {
                render_gfg_callout_banner_png(
                    &callout.text,
                    Some(&finishing.callout_text_style),
                    &co_out,
                )
                .is_ok()
            }
        } else {
            render_gfg_callout_banner_png(
                &callout.text,
                Some(&finishing.callout_text_style),
                &co_out,
            )
            .is_ok()
        };

        if rendered_ok {
            overlays.push(MasterOverlaySpec {
                png_path: co_out,
                start_sec: content_offset + callout.time_sec.max(0.0),
                duration_sec: callout.duration_sec.clamp(2.0, 20.0),
            });
        }
    }

    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );

    let chosen_quality = MasterQuality::from_str_lossy(
        quality
            .as_deref()
            .unwrap_or(&app_settings.default_render_quality),
    );
    let (target_w, target_h) = chosen_quality.target_dimensions(media_info.width, media_info.height);

    // Export offset-shifted subtitles (.srt, .vtt, and optional burned-in .ass)
    let mut srt_out_path: Option<String> = None;
    let mut burn_ass_path: Option<PathBuf> = None;
    if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
        if let Ok(raw_cues) = parse_vtt_file(&state.vtt_file) {
            let mut shifted_cues = retime_cues_to_timeline(&raw_cues, &keeps);
            for c in &mut shifted_cues {
                c.start_sec = ((c.start_sec + content_offset) * 1000.0).round() / 1000.0;
                c.end_sec = ((c.end_sec + content_offset) * 1000.0).round() / 1000.0;
            }
            if !shifted_cues.is_empty() {
                let srt_p = master_dir.join(format!("episode_{:02}_master.srt", episode_id));
                if fs::write(&srt_p, format_srt(&shifted_cues)).is_ok() {
                    srt_out_path = Some(srt_p.to_string_lossy().to_string());
                }
                let vtt_p = master_dir.join(format!("episode_{:02}_master.vtt", episode_id));
                let _ = fs::write(&vtt_p, format_vtt(&shifted_cues));

                if burn_subtitles.unwrap_or(false) {
                    let ass_p = overlays_dir.join(format!("episode_{:02}_master.ass", episode_id));
                    if fs::write(&ass_p, format_ass(&shifted_cues, target_w, target_h)).is_ok() {
                        burn_ass_path = Some(ass_p);
                    }
                }
            }
        }
    }

    // Export offset-shifted YouTube Chapters & Publishing Kit text file
    let shifted_chapters = shift_chapters_for_master(&state.chapters, &keeps, content_offset);
    let chapters_text = shifted_chapters
        .iter()
        .map(|c| format!("{} {}", c.time_str, c.title))
        .collect::<Vec<_>>()
        .join("\n");
    let ch_path = master_dir.join("youtube_chapters.txt");
    let chapters_out = if fs::write(&ch_path, &chapters_text).is_ok() {
        Some(ch_path.to_string_lossy().to_string())
    } else {
        None
    };

    let kit_path = master_dir.join("youtube_publishing_kit.txt");
    let kit_body = format!(
        "TITLE:\n{}\n\nDESCRIPTION:\n{}\n\nCHAPTERS (EXACT MASTER TIMECODES):\n{}\n\nTAGS:\n{}\n",
        if finishing.youtube_title.is_empty() {
            &state.title
        } else {
            &finishing.youtube_title
        },
        finishing.youtube_description,
        chapters_text,
        finishing.youtube_tags.join(", ")
    );
    let publishing_kit_out = if fs::write(&kit_path, kit_body).is_ok() {
        Some(kit_path.to_string_lossy().to_string())
    } else {
        None
    };

    let plan = MasterRenderPlan {
        quality: chosen_quality,
        crossfade_ms: 10.0,
        loudnorm: loudnorm.unwrap_or(app_settings.loudnorm),
        punch_in_zoom: punch_in_zoom.unwrap_or(false),
        fps: media_info.fps,
        source_width: media_info.width,
        source_height: media_info.height,
        intro_video_path: intro_path,
        thumbnail_image_path: thumb_path,
        thumbnail_hold_sec: finishing.thumbnail_hold_sec,
        outro_image_path: outro_path,
        outro_hold_sec: finishing.outro_hold_sec,
        bg_music_path,
        bg_music_volume_db: finishing.bg_music_volume_db,
        overlays: overlays.clone(),
        subtitle_path: burn_ass_path,
    };

    let out_mp4 = master_dir.join(format!("episode_{:02}_youtube_master.mp4", episode_id));
    let renderer = FFmpegRenderer::default();
    let app_clone = app.clone();
    let (rendered_path, total_dur) = renderer
        .render_master_episode(
            &resolved_media,
            state.total_duration_sec,
            &state.cuts,
            state.padding_sec,
            &out_mp4,
            &plan,
            move |pct| {
                let _ = app_clone.emit(
                    "render-progress",
                    RenderProgressPayload {
                        episode_id,
                        percent: pct,
                        stage: if pct >= 100.0 {
                            "YouTube Master Complete!".to_string()
                        } else {
                            format!("Mastering YouTube MP4 ({:.0}%)...", pct)
                        },
                    },
                );
            },
        )
        .await
        .map_err(|e| e.to_string())?;

    Ok(MasterRenderResponse {
        output_path: rendered_path.to_string_lossy().to_string(),
        output_dir: master_dir.to_string_lossy().to_string(),
        subtitle_srt_path: srt_out_path,
        chapters_path: chapters_out,
        publishing_kit_path: publishing_kit_out,
        duration_sec: total_dur,
        content_offset_sec: (content_offset * 1000.0).round() / 1000.0,
        overlays_applied: overlays.len(),
    })
}

#[derive(Serialize)]
pub struct MasterPreviewResponse {
    pub preview_path: String,
    pub duration_sec: f64,
    pub stream_port: u16,
}

/// Renders a fast (~15-25s) 720p `ultrafast` preview MP4 combining:
/// `[Intro Video] -> [Thumbnail Card] -> [First 12s of Cleaned Teaching + Speaker Lower-Third + First Callout] -> [Outro Card]`
/// with real Intro/Outro BG music fades so the producer can watch & hear the full flow before rendering the full episode!
#[tauri::command]
pub async fn render_master_preview(
    episode_id: usize,
    loudnorm: Option<bool>,
    punch_in_zoom: Option<bool>,
) -> Result<MasterPreviewResponse, String> {
    let store = StateStore::default();
    let state = store
        .load_state(episode_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Episode {} not found", episode_id))?;

    let app_settings = get_app_settings().unwrap_or_default();
    let v_path = resolve_media(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path).unwrap_or(v_path);
    if !resolved_media.exists() {
        return Err(format!("Source media not found: {:?}", resolved_media));
    }

    let media_info = probe_media(&resolved_media).await.unwrap_or_default();
    let finishing = &state.finishing;

    let out_root = gfg_core::paths::resolve_output_dir(&app_settings.output_dir);
    let master_dir = out_root.join(format!("episode_{:02}_master", episode_id));
    let overlays_dir = master_dir.join("_overlays");
    fs::create_dir_all(&overlays_dir).map_err(|e| e.to_string())?;

    let intro_path = non_empty_path(
        &finishing.intro_video_path,
        &app_settings.default_intro_video_path,
    );
    let thumb_path = finishing
        .thumbnail_image_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && Path::new(s).exists())
        .map(PathBuf::from);
    let outro_path = non_empty_path(
        &finishing.outro_image_path,
        &app_settings.default_outro_image_path,
    );
    let bg_music_path = non_empty_path(
        &finishing.bg_music_path,
        &app_settings.default_bg_music_path,
    );

    let (_, _, content_offset) = compute_master_content_offset(finishing, &app_settings).await;

    let keeps = calculate_keep_ranges(
        &state.cuts,
        state.total_duration_sec,
        state.padding_sec,
        0.15,
    );
    let sample_window_sec = 12.0;
    let preview_keeps = extract_source_subranges_for_edited_window(&keeps, 0.0, sample_window_sec);
    if preview_keeps.is_empty() {
        return Err("Episode has no surviving content after cuts to preview.".to_string());
    }

    let mut overlays: Vec<MasterOverlaySpec> = Vec::new();
    if finishing.show_speaker_lower_third {
        let lt_out = overlays_dir.join("preview_speaker_lt.png");
        let custom_lt = non_empty_path(
            &finishing.custom_speaker_lt_png,
            &app_settings.default_speaker_lt_png_path,
        );
        let ok = if let Some(ref cp) = custom_lt {
            render_custom_overlay_png(
                cp.to_str().unwrap_or_default(),
                OverlayPlacement::SpeakerLowerLeft,
                &lt_out,
            )
            .is_ok()
        } else {
            let speaker_name = if !finishing.speaker_name.trim().is_empty() {
                finishing.speaker_name.trim().to_string()
            } else if !app_settings.default_speaker_name.trim().is_empty() {
                app_settings.default_speaker_name.trim().to_string()
            } else {
                "Joseph Mayaki".to_string()
            };
            let speaker_role = if !finishing.speaker_role.trim().is_empty() {
                finishing.speaker_role.trim().to_string()
            } else if !app_settings.default_speaker_title.trim().is_empty() {
                app_settings.default_speaker_title.trim().to_string()
            } else {
                "CONVENER".to_string()
            };
            render_gfg_speaker_lower_third_png(
                &speaker_name,
                &speaker_role,
                Some(&finishing.speaker_name_style),
                Some(&finishing.speaker_role_style),
                &lt_out,
            )
            .is_ok()
        };
        if ok {
            // Show speaker lower-third cleanly inside the 12s sample (clamped so it's always visible!)
            let lt_start = finishing.speaker_lt_start_sec.clamp(1.0, 2.5);
            overlays.push(MasterOverlaySpec {
                png_path: lt_out,
                start_sec: content_offset + lt_start,
                duration_sec: 4.5,
            });
        }
    }

    if let Some(first_co) = finishing
        .callouts
        .iter()
        .find(|c| c.enabled && !c.text.trim().is_empty())
    {
        let co_out = overlays_dir.join("preview_callout.png");
        let ok = if let Some(ref cp) = first_co.custom_png_path {
            if !cp.trim().is_empty() && Path::new(cp.trim()).exists() {
                render_custom_overlay_png(cp.trim(), OverlayPlacement::CenteredCallout, &co_out)
                    .is_ok()
            } else {
                render_gfg_callout_banner_png(
                    &first_co.text,
                    Some(&finishing.callout_text_style),
                    &co_out,
                )
                .is_ok()
            }
        } else {
            render_gfg_callout_banner_png(
                &first_co.text,
                Some(&finishing.callout_text_style),
                &co_out,
            )
            .is_ok()
        };
        if ok {
            overlays.push(MasterOverlaySpec {
                png_path: co_out,
                start_sec: content_offset + 7.2,
                duration_sec: 4.2,
            });
        }
    }

    let plan = MasterRenderPlan {
        quality: MasterQuality::Draft,
        crossfade_ms: 10.0,
        loudnorm: loudnorm.unwrap_or(app_settings.loudnorm),
        punch_in_zoom: punch_in_zoom.unwrap_or(false),
        fps: media_info.fps,
        source_width: media_info.width,
        source_height: media_info.height,
        intro_video_path: intro_path,
        thumbnail_image_path: thumb_path,
        thumbnail_hold_sec: finishing.thumbnail_hold_sec,
        outro_image_path: outro_path,
        outro_hold_sec: finishing.outro_hold_sec.min(4.5),
        bg_music_path,
        bg_music_volume_db: finishing.bg_music_volume_db,
        overlays,
        subtitle_path: None,
    };

    // Build synthetic cut list that keeps ONLY `preview_keeps` so we reuse `render_master_episode` cleanly
    let mut synthetic_cuts: Vec<CutSegment> = Vec::new();
    let mut cursor = 0.0;
    let mut cid = 1usize;
    for &(ks, ke) in &preview_keeps {
        if ks > cursor + 0.01 {
            synthetic_cuts.push(CutSegment {
                id: cid,
                start_sec: cursor,
                end_sec: ks,
                duration_sec: ks - cursor,
                category: CutCategory::Technical,
                reason: "Preview trim".into(),
                transcript_snippet: String::new(),
                approved: true,
            });
            cid += 1;
        }
        cursor = ke;
    }
    if state.total_duration_sec > cursor + 0.01 {
        synthetic_cuts.push(CutSegment {
            id: cid,
            start_sec: cursor,
            end_sec: state.total_duration_sec,
            duration_sec: state.total_duration_sec - cursor,
            category: CutCategory::Technical,
            reason: "Preview trim".into(),
            transcript_snippet: String::new(),
            approved: true,
        });
    }

    let preview_mp4 = master_dir.join(format!("episode_{:02}_preview_sample.mp4", episode_id));
    let renderer = FFmpegRenderer::default();
    let (rendered_path, total_dur) = renderer
        .render_master_episode(
            &resolved_media,
            state.total_duration_sec,
            &synthetic_cuts,
            0.0,
            &preview_mp4,
            &plan,
            |_| {},
        )
        .await
        .map_err(|e| e.to_string())?;

    let canonical = fs::canonicalize(&rendered_path).unwrap_or(rendered_path);
    Ok(MasterPreviewResponse {
        preview_path: canonical.to_string_lossy().to_string(),
        duration_sec: total_dur,
        stream_port: crate::stream::get_stream_port(),
    })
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
    #[serde(default)]
    pub vtt_file: Option<String>,
    pub video_file: String,
    pub episode_id: usize,
    pub title: String,
    pub series_name: Option<String>,
    pub primary_speaker: Option<String>,
    pub primary_speaker_title: Option<String>,
    pub editorial_mode: Option<String>,
    #[serde(default)]
    pub editorial_profile: Option<String>,
    pub min_silence_sec: Option<f64>,
    #[serde(default)]
    pub force: Option<bool>,
}

#[derive(Serialize, Clone)]
pub struct IngestProgressPayload {
    pub stage: String,
    pub subtext: String,
}

#[tauri::command]
pub fn save_uploaded_file(filename: String, data: Vec<u8>) -> Result<UploadResponse, String> {
    let uploads_dir = gfg_core::paths::uploads_dir();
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

    let dirs = [gfg_core::paths::input_dir(), gfg_core::paths::uploads_dir()];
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
pub async fn ingest_episode(
    app: tauri::AppHandle,
    payload: IngestPayload,
) -> Result<SessionResponse, String> {
    let emit_stage = |stage: &str, subtext: &str| {
        let _ = app.emit(
            "ingest-progress",
            IngestProgressPayload {
                stage: stage.to_string(),
                subtext: subtext.to_string(),
            },
        );
    };

    // 0. Resolve Video path first (video is always required)
    let video_path = {
        let p = PathBuf::from(&payload.video_file);
        if p.exists() {
            p
        } else if gfg_core::paths::input_dir().join(&payload.video_file).exists() {
            gfg_core::paths::input_dir().join(&payload.video_file)
        } else if gfg_core::paths::uploads_dir().join(&payload.video_file).exists() {
            gfg_core::paths::uploads_dir().join(&payload.video_file)
        } else {
            return Err(format!("Video file not found: {}", payload.video_file));
        }
    };

    let app_settings = get_app_settings().unwrap_or_default();

    // 1. Resolve VTT path OR auto-transcribe directly from the video via Groq Whisper
    let provided_vtt = payload
        .vtt_file
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let vtt_path = if let Some(vtt_str) = provided_vtt {
        let p = PathBuf::from(vtt_str);
        if p.exists() {
            p
        } else if gfg_core::paths::input_dir().join(vtt_str).exists() {
            gfg_core::paths::input_dir().join(vtt_str)
        } else if gfg_core::paths::uploads_dir().join(vtt_str).exists() {
            gfg_core::paths::uploads_dir().join(vtt_str)
        } else {
            return Err(format!("VTT file not found: {}", vtt_str));
        }
    } else {
        emit_stage(
            "Auto-Transcribing Video (Groq Whisper)...",
            "Extracting lightweight mono audio and generating millisecond-aligned subtitles ($0 free tier).",
        );
        let groq_key = if !app_settings.groq_api_key.trim().is_empty() {
            app_settings.groq_api_key.trim().to_string()
        } else {
            std::env::var("GROQ_API_KEY").unwrap_or_default()
        };
        let transcriber = GroqTranscriber::new(groq_key, None);
        let app_clone = app.clone();
        transcriber
            .transcribe_media(&video_path, None, false, move |stage| {
                let _ = app_clone.emit(
                    "ingest-progress",
                    IngestProgressPayload {
                        stage: stage.to_string(),
                        subtext: "Transcript will be cached locally so this episode is never transcribed twice.".to_string(),
                    },
                );
            })
            .await
            .map_err(|e| format!("Auto-transcription failed: {}", e))?
    };

    // 2. Parse VTT & Probe True Video Duration
    emit_stage(
        "Parsing Transcript & Probing Media...",
        "Reading exact video FPS, resolution, and cue boundaries.",
    );
    let cues = parse_vtt_file(&vtt_path).map_err(|e| format!("Failed to parse WebVTT: {}", e))?;
    if cues.is_empty() {
        return Err("No cues found in WebVTT transcript".to_string());
    }

    let vtt_duration = cues.last().map(|c| c.end_sec).unwrap_or(0.0);
    let probed_duration = probe_media(&video_path)
        .await
        .map(|m| m.duration_sec)
        .unwrap_or(0.0);
    let total_duration = probed_duration.max(vtt_duration);
    let min_silence = payload.min_silence_sec.unwrap_or(app_settings.min_silence_sec);

    // 3. Extract Mechanical Cuts (VTT pauses/stutters + FFmpeg acoustic silences & fillers)
    emit_stage(
        "Analyzing Acoustic Silences & Fillers...",
        "Scanning audio waveform for dead air, pauses, stutters, and filler words.",
    );
    let mut cuts = detect_mechanical_cuts(&cues, min_silence, true);
    let audio_analyzer = AudioAnalyzer::default();
    let filler_cuts = audio_analyzer.detect_filler_words(&cues);
    cuts.extend(filler_cuts);
    if let Ok(acoustic_silences) = audio_analyzer
        .detect_acoustic_silences(&video_path, min_silence, -32.0)
        .await
    {
        cuts = audio_analyzer.reconcile_cuts(&cuts, &acoustic_silences, 1.0);
    }

    // 4. Gemini AI Semantic Editorial & Convener Boundary Analysis
    let gemini_key = if !app_settings.gemini_api_key.trim().is_empty() {
        Some(app_settings.gemini_api_key.trim().to_string())
    } else {
        std::env::var("GEMINI_API_KEY").ok()
    };
    let analyzer = GeminiAnalyzer::new(
        gemini_key,
        Some(app_settings.gemini_model.clone()),
        None,
    );
    let mut chapters = Vec::new();
    let mut speakers = Vec::new();
    let mut summary = String::new();
    let mut ai_warning: Option<String> = None;

    let ed_mode = payload
        .editorial_mode
        .unwrap_or_else(|| "descript_aggressive".to_string());
    let ed_profile = payload
        .editorial_profile
        .unwrap_or_else(|| app_settings.editorial_profile.clone());
    let series_name = payload
        .series_name
        .clone()
        .unwrap_or_else(|| app_settings.project_name.clone());

    if analyzer.api_key.is_some() {
        emit_stage(
            &format!("Running Gemini AI Editorial Analysis ({})...", analyzer.model_name),
            "Detecting Convener prayer-to-prayer boundaries, slide fumbles, stumbles, chapters, and speaker intros.",
        );
        let transcript = generate_editorial_transcript_text(&cues, true);
        match analyzer
            .analyze_transcript_with_profile(
                payload.episode_id,
                &transcript,
                &series_name,
                &payload.title,
                &ed_mode,
                &ed_profile,
                total_duration,
                Some(&cuts),
                payload.force.unwrap_or(false),
            )
            .await
        {
            Ok(analysis) => {
                // `build_editorial_analysis` already merged mechanical cuts inside
                // [content_start, content_end] and cleanly absorbed outer micro-cuts.
                cuts = analysis.cuts;
                chapters = analysis.chapters;
                speakers = analysis.speakers;
                summary = analysis.summary;
            }
            Err(e) => {
                let msg = format!(
                    "Gemini AI analysis failed (showing mechanical/acoustic cuts only): {}",
                    e
                );
                eprintln!("[GEMINI WARNING] {}", msg);
                ai_warning = Some(msg);
            }
        }
    } else {
        ai_warning = Some(
            "No Gemini API key configured in Studio Settings — only acoustic/mechanical cuts were detected."
                .to_string(),
        );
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

    // 5. Create and Save EpisodeReviewState
    let mut state = EpisodeReviewState {
        episode_id: payload.episode_id,
        title: payload.title,
        series_name,
        video_file: video_path.to_string_lossy().to_string(),
        vtt_file: vtt_path.to_string_lossy().to_string(),
        total_duration_sec: total_duration,
        padding_sec: app_settings.default_padding_sec,
        skip_asset_generation: false,
        cuts,
        chapters,
        speakers,
        shorts: Vec::new(),
        short_crop: None,
        finishing: Default::default(),
        summary,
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
        ai_warning,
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

#[derive(Serialize)]
pub struct SystemHealth {
    pub ffmpeg_available: bool,
    pub ffprobe_available: bool,
    pub ffmpeg_path: String,
    pub ffprobe_path: String,
}

#[tauri::command]
pub fn check_system_health() -> SystemHealth {
    let ffmpeg_path = resolve_ffmpeg_bin();
    let ffprobe_path = resolve_ffprobe_bin();

    let check = |bin: &str| -> bool {
        let mut cmd = std::process::Command::new(bin);
        cmd.arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.status().map(|s| s.success()).unwrap_or(false)
    };

    SystemHealth {
        ffmpeg_available: check(&ffmpeg_path),
        ffprobe_available: check(&ffprobe_path),
        ffmpeg_path,
        ffprobe_path,
    }
}

#[tauri::command]
pub fn pick_file(title: String, filter_ext: Vec<String>) -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let safe_title = title.replace('\'', "''");
        let filter = if filter_ext.is_empty() {
            "All files (*.*)|*.*".to_string()
        } else {
            let pattern: Vec<String> = filter_ext.iter().map(|ext| format!("*.{}", ext)).collect();
            let joined = pattern.join(";");
            format!("Supported files ({})|{}|All files (*.*)|*.*", joined, joined)
        };
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.OpenFileDialog; \
             $d.Title = '{}'; \
             $d.Filter = '{}'; \
             if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.FileName }}",
            safe_title, filter
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("Failed to open Windows file dialog: {}", e))?;
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(if path.is_empty() { None } else { Some(path) });
    }

    #[cfg(target_os = "macos")]
    {
        let safe_title = title.replace('"', "\\\"");
        let script = format!("POSIX path of (choose file with prompt \"{}\")", safe_title);
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
        {
            if out.status.success() {
                let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !path.is_empty() {
                    return Ok(Some(path));
                }
            }
            return Ok(None);
        }
        return Err("Failed to open macOS file dialog.".to_string());
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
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
}

#[tauri::command]
pub fn get_stream_port() -> u16 {
    crate::stream::get_stream_port()
}

fn default_true() -> bool {
    true
}

fn default_gemini_model() -> String {
    DEFAULT_GEMINI_MODEL.to_string()
}

fn default_editorial_profile() -> String {
    PROFILE_GFG_CONVENER_PRAYER.to_string()
}

fn default_series_hashtag() -> String {
    "#MRG1010".to_string()
}

fn default_short_bg_color() -> String {
    "#12601F".to_string()
}

fn default_short_subtitle_style() -> String {
    "static".to_string()
}

fn default_short_logo_scale_pct() -> u32 {
    100
}

fn default_short_caption_font_size() -> u32 {
    50
}

fn default_bg_music_volume_db() -> f64 {
    -16.0
}

fn default_org_website_domain() -> String {
    "godfirstgeneration.org".to_string()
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
    #[serde(default = "default_true")]
    pub loudnorm: bool,
    #[serde(default = "default_editorial_profile")]
    pub editorial_profile: String,
    pub default_export_format: String,
    pub default_render_quality: String,
    pub gemini_api_key: String,
    #[serde(default = "default_gemini_model")]
    pub gemini_model: String,
    #[serde(default)]
    pub groq_api_key: String,
    pub branding_template_svg: String,
    #[serde(default = "default_series_hashtag")]
    pub series_hashtag: String,
    #[serde(default)]
    pub org_logo_path: String,
    #[serde(default)]
    pub short_bg_image_path: String,
    #[serde(default = "default_short_bg_color")]
    pub short_bg_color: String,
    #[serde(default = "default_short_subtitle_style")]
    pub short_subtitle_style: String,
    #[serde(default = "default_short_logo_scale_pct")]
    pub short_logo_scale_pct: u32,
    #[serde(default = "default_short_caption_font_size")]
    pub short_caption_font_size: u32,
    #[serde(default)]
    pub default_intro_video_path: String,
    #[serde(default)]
    pub default_outro_image_path: String,
    #[serde(default)]
    pub default_bg_music_path: String,
    #[serde(default = "default_bg_music_volume_db")]
    pub default_bg_music_volume_db: f64,
    #[serde(default)]
    pub default_speaker_lt_png_path: String,
    #[serde(default = "default_org_website_domain")]
    pub org_website_domain: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        let key = std::env::var("GEMINI_API_KEY").unwrap_or_default();
        let groq_key = std::env::var("GROQ_API_KEY").unwrap_or_default();
        Self {
            project_name: "God-First Generation".to_string(),
            default_speaker_name: "Joseph Mayaki".to_string(),
            default_speaker_title: "CONVENER".to_string(),
            output_dir: gfg_core::paths::default_output_dir()
                .to_string_lossy()
                .to_string(),
            default_padding_sec: 0.25,
            min_silence_sec: 1.5,
            punch_in_zoom: false,
            loudnorm: true,
            editorial_profile: default_editorial_profile(),
            default_export_format: "all".to_string(),
            default_render_quality: "youtube_1440p".to_string(),
            gemini_api_key: key,
            gemini_model: default_gemini_model(),
            groq_api_key: groq_key,
            branding_template_svg: "templates/lower_third_template.svg".to_string(),
            series_hashtag: default_series_hashtag(),
            org_logo_path: String::new(),
            short_bg_image_path: String::new(),
            short_bg_color: default_short_bg_color(),
            short_subtitle_style: default_short_subtitle_style(),
            short_logo_scale_pct: default_short_logo_scale_pct(),
            short_caption_font_size: default_short_caption_font_size(),
            default_intro_video_path: String::new(),
            default_outro_image_path: String::new(),
            default_bg_music_path: String::new(),
            default_bg_music_volume_db: default_bg_music_volume_db(),
            default_speaker_lt_png_path: String::new(),
            org_website_domain: default_org_website_domain(),
        }
    }
}

pub fn settings_file_path() -> PathBuf {
    gfg_core::paths::config_dir().join("settings.json")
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
                if settings.groq_api_key.is_empty() {
                    if let Ok(env_g) = std::env::var("GROQ_API_KEY") {
                        settings.groq_api_key = env_g;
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
    if !settings.groq_api_key.trim().is_empty() {
        std::env::set_var("GROQ_API_KEY", settings.groq_api_key.trim());
    }

    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(&p, json).map_err(|e| e.to_string())?;
    Ok(settings)
}

#[tauri::command]
pub fn pick_directory(title: String) -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let safe_title = title.replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
             $d.Description = '{}'; \
             if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.SelectedPath }}",
            safe_title
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("Failed to open Windows folder dialog: {}", e))?;
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(if path.is_empty() { None } else { Some(path) });
    }

    #[cfg(target_os = "macos")]
    {
        let safe_title = title.replace('"', "\\\"");
        let script = format!("POSIX path of (choose folder with prompt \"{}\")", safe_title);
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
        {
            if out.status.success() {
                let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !path.is_empty() {
                    return Ok(Some(path));
                }
            }
            return Ok(None);
        }
        return Err("Failed to open macOS folder dialog.".to_string());
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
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
}


