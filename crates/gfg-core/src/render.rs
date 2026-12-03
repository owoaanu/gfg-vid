use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::media::{apply_no_window, probe_media, resolve_ffmpeg_bin};
use crate::models::{CutSegment, SpeakerIntro};
use crate::timeline::{calculate_keep_ranges, map_source_time_to_timeline};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterQuality {
    Draft,
    Youtube1080p,
    Youtube1440p,
}

impl MasterQuality {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "youtube_1440p" | "1440p" | "2k" | "vp9" | "ultra" => Self::Youtube1440p,
            "youtube_1080p" | "1080p" | "high" | "final" | "master" => Self::Youtube1080p,
            _ => Self::Draft,
        }
    }

    pub fn target_dimensions(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        match self {
            Self::Youtube1440p => (2560, 1440),
            Self::Youtube1080p => (1920, 1080),
            Self::Draft => {
                if src_w >= 1280 && src_h >= 720 {
                    (1280, 720)
                } else {
                    ((src_w / 2) * 2, (src_h / 2) * 2)
                }
            }
        }
    }

    pub fn encoder_params(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Youtube1440p => ("medium", "17", "320k"),
            Self::Youtube1080p => ("medium", "17", "256k"),
            Self::Draft => ("ultrafast", "23", "128k"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MasterOverlaySpec {
    pub png_path: PathBuf,
    /// Start timestamp in FINAL master timeline seconds (already includes intro + thumbnail offset)
    pub start_sec: f64,
    /// Duration on screen in seconds (includes smooth 0.4s alpha fade-in/out)
    pub duration_sec: f64,
}

#[derive(Debug, Clone)]
pub struct MasterRenderPlan {
    pub quality: MasterQuality,
    pub crossfade_ms: f64,
    pub loudnorm: bool,
    pub punch_in_zoom: bool,
    pub fps: f64,
    pub source_width: u32,
    pub source_height: u32,
    pub intro_video_path: Option<PathBuf>,
    pub thumbnail_image_path: Option<PathBuf>,
    pub thumbnail_hold_sec: f64,
    pub outro_image_path: Option<PathBuf>,
    pub outro_hold_sec: f64,
    pub bg_music_path: Option<PathBuf>,
    pub bg_music_volume_db: f64,
    pub overlays: Vec<MasterOverlaySpec>,
    pub subtitle_path: Option<PathBuf>,
}

impl Default for MasterRenderPlan {
    fn default() -> Self {
        Self {
            quality: MasterQuality::Youtube1080p,
            crossfade_ms: 10.0,
            loudnorm: true,
            punch_in_zoom: false,
            fps: 30.0,
            source_width: 1920,
            source_height: 1080,
            intro_video_path: None,
            thumbnail_image_path: None,
            thumbnail_hold_sec: 3.0,
            outro_image_path: None,
            outro_hold_sec: 6.0,
            bg_music_path: None,
            bg_music_volume_db: -16.0,
            overlays: Vec::new(),
            subtitle_path: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MasterGraphInputs {
    pub intro_input: Option<(usize, f64, bool)>, // (input_idx, duration_sec, has_audio)
    pub thumb_input: Option<(usize, f64)>,       // (input_idx, duration_sec)
    pub outro_input: Option<(usize, f64)>,       // (input_idx, duration_sec)
    pub music_input: Option<usize>,
    pub overlay_inputs: Vec<(usize, f64, f64)>,  // (input_idx, start_sec, duration_sec)
}

/// Builds the complete all-in-one Master Finishing FFmpeg `filter_complex` graph:
/// `[Intro Video] -> [Episode Thumbnail Card] -> [Cleaned Teaching + Punch-In Zoom] -> [Static Outro]`
/// + smooth alpha-faded Speaker Lower-Third & Centered Info Callout PNGs
/// + optional burned-in subtitles + Intro/Outro BG music fade-in/fade-out + `-14 LUFS` loudnorm.
pub fn build_master_finishing_filtergraph(
    active_keeps: &[(f64, f64)],
    plan: &MasterRenderPlan,
    graph_inputs: &MasterGraphInputs,
) -> (String, String, String, f64) {
    let (tw, th) = plan
        .quality
        .target_dimensions(plan.source_width.max(2), plan.source_height.max(2));
    let fps = plan.fps.clamp(24.0, 60.0);
    let fade_sec = (plan.crossfade_ms / 1000.0).max(0.005);
    let zoom_w = (((tw as f64) * 1.12 / 2.0).round() as u32) * 2;
    let zoom_h = (((th as f64) * 1.12 / 2.0).round() as u32) * 2;

    let norm_v = format!(
        "scale={tw}:{th}:flags=lanczos:force_original_aspect_ratio=decrease,pad={tw}:{th}:(ow-iw)/2:(oh-ih)/2:black,setsar=1,fps={fps:.3},format=yuv420p"
    );
    let norm_a = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo";

    let mut parts: Vec<String> = Vec::new();
    let mut concat_labels: Vec<String> = Vec::new();
    let mut seg_idx: usize = 0;

    let mut intro_dur = 0.0;
    let mut thumb_dur = 0.0;
    let mut outro_dur = 0.0;

    // 1. Optional Short Intro Video
    if let Some((inp, dur, has_audio)) = graph_inputs.intro_input {
        intro_dur = dur.max(0.1);
        parts.push(format!(
            "[{inp}:v]trim=start=0:end={dur:.3},setpts=PTS-STARTPTS,{norm_v}[mv{seg_idx}];"
        ));
        if has_audio {
            let out_st = (intro_dur - fade_sec).max(0.0);
            parts.push(format!(
                "[{inp}:a]atrim=start=0:end={dur:.3},asetpts=PTS-STARTPTS,{norm_a},afade=t=in:st=0:d={fade_sec:.3},afade=t=out:st={out_st:.3}:d={fade_sec:.3}[ma{seg_idx}];"
            ));
        } else {
            parts.push(format!(
                "anullsrc=r=48000:cl=stereo:d={intro_dur:.3}[ma{seg_idx}];"
            ));
        }
        concat_labels.push(format!("[mv{seg_idx}][ma{seg_idx}]"));
        seg_idx += 1;
    }

    // 2. Optional Episode Thumbnail Card (held cleanly before Convener's opening prayer)
    if let Some((inp, dur)) = graph_inputs.thumb_input {
        thumb_dur = dur.max(0.5);
        let fade_in_d = (thumb_dur * 0.15).min(0.35);
        let fade_out_d = (thumb_dur * 0.18).min(0.40);
        let fade_out_st = (thumb_dur - fade_out_d).max(0.0);
        parts.push(format!(
            "[{inp}:v]trim=start=0:end={thumb_dur:.3},setpts=PTS-STARTPTS,{norm_v},fade=t=in:st=0:d={fade_in_d:.3},fade=t=out:st={fade_out_st:.3}:d={fade_out_d:.3}[mv{seg_idx}];"
        ));
        parts.push(format!(
            "anullsrc=r=48000:cl=stereo:d={thumb_dur:.3}[ma{seg_idx}];"
        ));
        concat_labels.push(format!("[mv{seg_idx}][ma{seg_idx}]"));
        seg_idx += 1;
    }

    // 3. Cleaned Main Teaching Segments (with optional 112% alternating punch-in zoom)
    let n_keeps = active_keeps.len();
    let mut main_dur = 0.0;
    for (ki, &(k_start, k_end)) in active_keeps.iter().enumerate() {
        let seg_dur = (k_end - k_start).max(0.05);
        main_dur += seg_dur;
        let should_zoom = plan.punch_in_zoom && n_keeps > 1 && (ki % 2 == 1);
        let mut v_chain = if should_zoom {
            format!(
                "[0:v]trim=start={k_start:.3}:end={k_end:.3},setpts=PTS-STARTPTS,scale={zoom_w}:{zoom_h}:flags=lanczos:force_original_aspect_ratio=increase,crop={tw}:{th},setsar=1,fps={fps:.3},format=yuv420p"
            )
        } else {
            format!(
                "[0:v]trim=start={k_start:.3}:end={k_end:.3},setpts=PTS-STARTPTS,{norm_v}"
            )
        };

        // Smooth fade-in on opening prayer if preceded by Thumbnail/Intro
        if ki == 0 && (intro_dur > 0.0 || thumb_dur > 0.0) && seg_dur > 0.6 {
            v_chain.push_str(",fade=t=in:st=0:d=0.35");
        }
        // Smooth fade-out at end of closing prayer if followed by Outro card
        if ki + 1 == n_keeps && graph_inputs.outro_input.is_some() && seg_dur > 0.6 {
            let fo_st = (seg_dur - 0.35).max(0.0);
            v_chain.push_str(&format!(",fade=t=out:st={fo_st:.3}:d=0.35"));
        }

        parts.push(format!("{v_chain}[mv{seg_idx}];"));

        let out_fade_st = (seg_dur - fade_sec).max(0.0);
        parts.push(format!(
            "[0:a]atrim=start={k_start:.3}:end={k_end:.3},asetpts=PTS-STARTPTS,{norm_a},afade=t=in:st=0:d={fade_sec:.3},afade=t=out:st={out_fade_st:.3}:d={fade_sec:.3}[ma{seg_idx}];"
        ));
        concat_labels.push(format!("[mv{seg_idx}][ma{seg_idx}]"));
        seg_idx += 1;
    }

    // 4. Optional Static Outro Card
    if let Some((inp, dur)) = graph_inputs.outro_input {
        outro_dur = dur.max(1.0);
        let fade_in_d = (outro_dur * 0.12).min(0.45);
        let fade_out_d = (outro_dur * 0.15).min(0.60);
        let fade_out_st = (outro_dur - fade_out_d).max(0.0);
        parts.push(format!(
            "[{inp}:v]trim=start=0:end={outro_dur:.3},setpts=PTS-STARTPTS,{norm_v},fade=t=in:st=0:d={fade_in_d:.3},fade=t=out:st={fade_out_st:.3}:d={fade_out_d:.3}[mv{seg_idx}];"
        ));
        parts.push(format!(
            "anullsrc=r=48000:cl=stereo:d={outro_dur:.3}[ma{seg_idx}];"
        ));
        concat_labels.push(format!("[mv{seg_idx}][ma{seg_idx}]"));
        seg_idx += 1;
    }

    let total_master_dur = (intro_dur + thumb_dur + main_dur + outro_dur).max(0.1);
    let content_offset = intro_dur + thumb_dur;
    let main_end = content_offset + main_dur;

    parts.push(format!(
        "{}concat=n={seg_idx}:v=1:a=1[v_cat][a_cat]",
        concat_labels.join("")
    ));

    let mut current_v = "[v_cat]".to_string();
    let mut current_a = "[a_cat]".to_string();

    // 5. Smooth Alpha-Faded PNG Overlays (Speaker Lower-Third + Centered Info Callouts)
    for (idx, &(inp, start_sec, dur_sec)) in graph_inputs.overlay_inputs.iter().enumerate() {
        let dur = dur_sec.max(1.0);
        let end_sec = start_sec + dur;
        let fd = (dur * 0.12).min(0.40);
        let fo_st = (dur - fd).max(0.0);
        let ov_lbl = format!("[ov_{idx}]");
        let next_v = format!("[v_ov_{idx}]");
        parts.push(format!(
            ";[{inp}:v]scale={tw}:{th}:flags=lanczos,format=rgba,fade=t=in:st=0:d={fd:.2}:alpha=1,fade=t=out:st={fo_st:.2}:d={fd:.2}:alpha=1,setpts=PTS-STARTPTS+{start_sec:.3}/TB{ov_lbl};\
{current_v}{ov_lbl}overlay=0:0:enable='between(t,{start_sec:.3},{end_sec:.3})':eof_action=pass{next_v}"
        ));
        current_v = next_v;
    }

    // 6. Optional Burned-In Subtitles (already shifted by content_offset)
    if let Some(ref sub_path) = plan.subtitle_path {
        if sub_path.exists() {
            let escaped = escape_ffmpeg_filter_path(sub_path);
            let is_ass = sub_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("ass"))
                .unwrap_or(false);
            let sub_filter = if is_ass {
                if let Some(fonts_dir) = crate::assets::ensure_bundled_fonts_dir() {
                    let escaped_fonts = escape_ffmpeg_filter_path(&fonts_dir);
                    format!("ass='{escaped}':fontsdir='{escaped_fonts}'")
                } else {
                    format!("ass='{escaped}'")
                }
            } else {
                format!("subtitles='{escaped}'")
            };
            parts.push(format!(";{current_v}{sub_filter}[v_sub]"));
            current_v = "[v_sub]".to_string();
        }
    }

    // 7. Intro & Outro Background Music Mixing (fade-in over Intro+Thumbnail, duck/fade out into prayer; fade-in/out over Outro)
    if let Some(m_inp) = graph_inputs.music_input {
        let vol_db = plan.bg_music_volume_db.clamp(-36.0, 0.0);
        let want_intro_music = content_offset > 0.1 || main_dur > 4.0;
        let want_outro_music = outro_dur > 0.1;

        if want_intro_music && want_outro_music {
            let intro_m_dur = (content_offset + 2.5).min(total_master_dur).max(2.0);
            let intro_fo_d = 2.2_f64.min(intro_m_dur * 0.45);
            let intro_fo_st = (intro_m_dur - intro_fo_d).max(0.0);

            let outro_m_start = (main_end - 1.0).max(intro_m_dur);
            let outro_m_dur = (total_master_dur - outro_m_start).max(1.0);
            let outro_fi_d = 1.4_f64.min(outro_m_dur * 0.35);
            let outro_fo_d = 1.5_f64.min(outro_m_dur * 0.35);
            let outro_fo_st = (outro_m_dur - outro_fo_d).max(0.0);
            let delay_ms = (outro_m_start * 1000.0).round() as u64;

            parts.push(format!(
                ";[{m_inp}:a]asplit=2[m_in_raw][m_out_raw];\
[m_in_raw]atrim=start=0:end={intro_m_dur:.3},asetpts=PTS-STARTPTS,{norm_a},volume={vol_db:.1}dB,afade=t=in:st=0:d=0.80,afade=t=out:st={intro_fo_st:.3}:d={intro_fo_d:.3}[m_intro];\
[m_out_raw]atrim=start=0:end={outro_m_dur:.3},asetpts=PTS-STARTPTS,{norm_a},volume={vol_db:.1}dB,afade=t=in:st=0:d={outro_fi_d:.3},afade=t=out:st={outro_fo_st:.3}:d={outro_fo_d:.3},adelay={delay_ms}|{delay_ms}[m_outro];\
{current_a}[m_intro][m_outro]amix=inputs=3:duration=first:dropout_transition=0:normalize=0[a_mix]"
            ));
            current_a = "[a_mix]".to_string();
        } else if want_intro_music {
            let intro_m_dur = (content_offset + 2.5).min(total_master_dur).max(2.0);
            let intro_fo_d = 2.2_f64.min(intro_m_dur * 0.45);
            let intro_fo_st = (intro_m_dur - intro_fo_d).max(0.0);
            parts.push(format!(
                ";[{m_inp}:a]atrim=start=0:end={intro_m_dur:.3},asetpts=PTS-STARTPTS,{norm_a},volume={vol_db:.1}dB,afade=t=in:st=0:d=0.80,afade=t=out:st={intro_fo_st:.3}:d={intro_fo_d:.3}[m_intro];\
{current_a}[m_intro]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[a_mix]"
            ));
            current_a = "[a_mix]".to_string();
        } else if want_outro_music {
            let outro_m_start = (main_end - 1.0).max(0.0);
            let outro_m_dur = (total_master_dur - outro_m_start).max(1.0);
            let outro_fi_d = 1.4_f64.min(outro_m_dur * 0.35);
            let outro_fo_d = 1.5_f64.min(outro_m_dur * 0.35);
            let outro_fo_st = (outro_m_dur - outro_fo_d).max(0.0);
            let delay_ms = (outro_m_start * 1000.0).round() as u64;
            parts.push(format!(
                ";[{m_inp}:a]atrim=start=0:end={outro_m_dur:.3},asetpts=PTS-STARTPTS,{norm_a},volume={vol_db:.1}dB,afade=t=in:st=0:d={outro_fi_d:.3},afade=t=out:st={outro_fo_st:.3}:d={outro_fo_d:.3},adelay={delay_ms}|{delay_ms}[m_outro];\
{current_a}[m_outro]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[a_mix]"
            ));
            current_a = "[a_mix]".to_string();
        }
    }

    // 8. EBU R128 Broadcast Loudness (-14 LUFS)
    if plan.loudnorm {
        parts.push(format!(
            ";{current_a}loudnorm=I=-14:TP=-1.5:LRA=11[a_norm]"
        ));
        current_a = "[a_norm]".to_string();
    }

    (parts.join(""), current_v, current_a, total_master_dur)
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub quality: String,
    pub crossfade_ms: f64,
    pub loudnorm: bool,
    pub punch_in_zoom: bool,
    pub subtitle_path: Option<PathBuf>,
    pub source_width: u32,
    pub source_height: u32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            quality: "draft".to_string(),
            crossfade_ms: 10.0,
            loudnorm: true,
            punch_in_zoom: false,
            subtitle_path: None,
            source_width: 1920,
            source_height: 1080,
        }
    }
}

/// Escapes a filesystem path for safe inclusion inside an FFmpeg filtergraph (works on Linux & Windows).
pub fn escape_ffmpeg_filter_path(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    s.replace(':', "\\:")
        .replace('\'', "\\'")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

/// Builds the FFmpeg `filter_complex` graph and returns `(filter_complex, final_video_label, final_audio_label)`.
pub fn build_rough_cut_filtergraph(
    active_keeps: &[(f64, f64)],
    lt_inputs_map: &[(usize, f64, f64)],
    options: &RenderOptions,
) -> (String, String, String) {
    let mut filter_parts: Vec<String> = Vec::new();
    let n_segments = active_keeps.len();
    let fade_sec = (options.crossfade_ms / 1000.0).max(0.005);
    let w = options.source_width.max(2);
    let h = options.source_height.max(2);

    for (i, &(k_start, k_end)) in active_keeps.iter().enumerate() {
        let should_zoom = options.punch_in_zoom && n_segments > 1 && (i % 2 == 1);
        if should_zoom {
            // Alternating subtle 1.12x center punch-in to mask jump cuts smoothly
            filter_parts.push(format!(
                "[0:v]trim=start={}:end={},setpts=PTS-STARTPTS,crop=iw/1.12:ih/1.12:(iw-iw/1.12)/2:(ih-ih/1.12)/2,scale={}:{}[v{}];",
                k_start, k_end, w, h, i
            ));
        } else {
            filter_parts.push(format!(
                "[0:v]trim=start={}:end={},setpts=PTS-STARTPTS[v{}];",
                k_start, k_end, i
            ));
        }

        let seg_dur = k_end - k_start;
        let out_fade_st = (seg_dur - fade_sec).max(0.0);
        filter_parts.push(format!(
            "[0:a]atrim=start={}:end={},asetpts=PTS-STARTPTS,afade=t=in:st=0:d={},afade=t=out:st={:.3}:d={}[a{}];",
            k_start, k_end, fade_sec, out_fade_st, fade_sec, i
        ));
    }

    let concat_inputs: String = (0..n_segments).map(|i| format!("[v{}][a{}]", i, i)).collect();
    filter_parts.push(format!(
        "{concat_inputs}concat=n={n_segments}:v=1:a=1[v_cat][a_cat]"
    ));

    let mut current_v = "[v_cat]".to_string();
    let mut current_a = "[a_cat]".to_string();

    for (lt_idx, (inp_idx, t_start, t_end)) in lt_inputs_map.iter().enumerate() {
        let next_v = format!("[v_lt_{}]", lt_idx);
        filter_parts.push(format!(
            ";{}[{}:v]overlay=0:0:enable='between(t,{:.2},{:.2})'{}",
            current_v, inp_idx, t_start, t_end, next_v
        ));
        current_v = next_v;
    }

    if let Some(ref sub_path) = options.subtitle_path {
        if sub_path.exists() {
            let escaped = escape_ffmpeg_filter_path(sub_path);
            let is_ass = sub_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("ass"))
                .unwrap_or(false);
            let sub_filter = if is_ass {
                if let Some(fonts_dir) = crate::assets::ensure_bundled_fonts_dir() {
                    let escaped_fonts = escape_ffmpeg_filter_path(&fonts_dir);
                    format!("ass='{}':fontsdir='{}'", escaped, escaped_fonts)
                } else {
                    format!("ass='{}'", escaped)
                }
            } else {
                format!("subtitles='{}'", escaped)
            };
            let next_v = "[v_sub]".to_string();
            filter_parts.push(format!(";{}{}{}", current_v, sub_filter, next_v));
            current_v = next_v;
        }
    }

    if options.loudnorm {
        let next_a = "[a_norm]".to_string();
        filter_parts.push(format!(
            ";{}loudnorm=I=-14:TP=-1.5:LRA=11{}",
            current_a, next_a
        ));
        current_a = next_a;
    }

    (filter_parts.join(""), current_v, current_a)
}

pub struct FFmpegRenderer {
    pub ffmpeg_bin: String,
}

impl Default for FFmpegRenderer {
    fn default() -> Self {
        Self {
            ffmpeg_bin: resolve_ffmpeg_bin(),
        }
    }
}

impl FFmpegRenderer {
    pub fn new(ffmpeg_bin: &str) -> Self {
        Self {
            ffmpeg_bin: ffmpeg_bin.to_string(),
        }
    }

    pub async fn render_rough_cut<P: AsRef<Path>, O: AsRef<Path>>(
        &self,
        media_path: P,
        total_duration_sec: f64,
        cuts: &[CutSegment],
        padding_sec: f64,
        lower_thirds: Option<&[(SpeakerIntro, String)]>,
        output_path: Option<O>,
        quality: &str,
        crossfade_ms: f64,
    ) -> Result<PathBuf> {
        let options = RenderOptions {
            quality: quality.to_string(),
            crossfade_ms,
            loudnorm: false,
            punch_in_zoom: false,
            subtitle_path: None,
            source_width: 1920,
            source_height: 1080,
        };
        self.render_rough_cut_with_options(
            media_path,
            total_duration_sec,
            cuts,
            padding_sec,
            lower_thirds,
            output_path,
            &options,
            |_| {},
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn render_rough_cut_with_options<P: AsRef<Path>, O: AsRef<Path>, F>(
        &self,
        media_path: P,
        total_duration_sec: f64,
        cuts: &[CutSegment],
        padding_sec: f64,
        lower_thirds: Option<&[(SpeakerIntro, String)]>,
        output_path: Option<O>,
        options: &RenderOptions,
        mut on_progress: F,
    ) -> Result<PathBuf>
    where
        F: FnMut(f64),
    {
        let src_path = media_path.as_ref();
        if !src_path.exists() {
            return Err(anyhow!("Source media not found: {:?}", src_path));
        }

        let keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec, 0.15);
        let active_keeps = if keeps.is_empty() {
            vec![(0.0, total_duration_sec)]
        } else {
            keeps
        };

        let expected_duration_sec: f64 = active_keeps
            .iter()
            .map(|(s, e)| (e - s).max(0.0))
            .sum::<f64>()
            .max(0.1);

        let out_file = if let Some(out) = output_path {
            out.as_ref().to_path_buf()
        } else {
            let stem = src_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "media".to_string());
            PathBuf::from("output").join(format!("{}_rough_cut.mp4", stem))
        };

        if let Some(parent) = out_file.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let mut inputs = vec!["-i".to_string(), src_path.to_string_lossy().to_string()];
        let mut lt_inputs_map: Vec<(usize, f64, f64)> = Vec::new();

        if let Some(lts) = lower_thirds {
            for (speaker, png_path) in lts {
                let p = Path::new(png_path);
                if p.exists() {
                    if let Some(timeline_t) =
                        map_source_time_to_timeline(speaker.timestamp_sec, &active_keeps)
                    {
                        let input_idx = inputs.len() / 2;
                        inputs.push("-i".to_string());
                        inputs.push(p.to_string_lossy().to_string());
                        lt_inputs_map.push((input_idx, timeline_t, timeline_t + speaker.duration_sec));
                    }
                }
            }
        }

        let (filter_complex, current_v, current_a) =
            build_rough_cut_filtergraph(&active_keeps, &lt_inputs_map, options);

        let preset = if options.quality == "draft" {
            "ultrafast"
        } else {
            "medium"
        };
        let crf = if options.quality == "draft" { "23" } else { "19" };

        let mut cmd = Command::new(&self.ffmpeg_bin);
        apply_no_window(&mut cmd);
        cmd.args(["-y", "-nostats", "-progress", "pipe:1"]);
        for inp in inputs {
            cmd.arg(inp);
        }
        cmd.args([
            "-filter_complex",
            &filter_complex,
            "-map",
            &current_v,
            "-map",
            &current_a,
            "-c:v",
            "libx264",
            "-preset",
            preset,
            "-crf",
            crf,
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            out_file.to_str().unwrap_or_default(),
        ]);

        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!("Failed to spawn ffmpeg: {}", e))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("Failed to capture ffmpeg progress stdout"))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or_else(|| anyhow!("Failed to capture ffmpeg stderr"))?;

        // Drain stderr concurrently so FFmpeg never deadlocks on a full pipe buffer
        let stderr_handle = tokio::spawn(async move {
            let mut err_buf = Vec::new();
            let _ = stderr.read_to_end(&mut err_buf).await;
            String::from_utf8_lossy(&err_buf).to_string()
        });

        let mut lines = BufReader::new(stdout).lines();
        let mut last_pct: f64 = -1.0;

        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(us_str) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = us_str.trim().parse::<f64>() {
                    if us >= 0.0 {
                        let pct = ((us / 1_000_000.0) / expected_duration_sec * 100.0).clamp(0.0, 99.5);
                        if (pct - last_pct).abs() >= 1.0 {
                            last_pct = pct;
                            on_progress(pct.round());
                        }
                    }
                }
            } else if line.trim() == "progress=end" {
                on_progress(100.0);
            }
        }

        let status = child.wait().await?;
        let err_text = stderr_handle.await.unwrap_or_default();

        if !status.success() {
            let tail = if err_text.len() > 800 {
                &err_text[err_text.len() - 800..]
            } else {
                &err_text
            };
            return Err(anyhow!("FFmpeg rendering failed:\n{}", tail));
        }

        on_progress(100.0);
        Ok(out_file)
    }

    /// Renders a complete, release-ready YouTube Master Episode in a single FFmpeg pass:
    /// Intro Video + Episode Thumbnail Card + Cleaned Teaching + Alpha-Faded Lower-Thirds & Info Callouts
    /// + Static Outro Card + Intro/Outro BG Music + `-14 LUFS` Loudness + 1080p/1440p Master Encoding.
    #[allow(clippy::too_many_arguments)]
    pub async fn render_master_episode<P: AsRef<Path>, O: AsRef<Path>, F>(
        &self,
        media_path: P,
        total_duration_sec: f64,
        cuts: &[CutSegment],
        padding_sec: f64,
        output_path: O,
        plan: &MasterRenderPlan,
        mut on_progress: F,
    ) -> Result<(PathBuf, f64)>
    where
        F: FnMut(f64),
    {
        let src_path = media_path.as_ref();
        if !src_path.exists() {
            return Err(anyhow!("Source media not found: {:?}", src_path));
        }

        let keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec, 0.15);
        let active_keeps = if keeps.is_empty() {
            vec![(0.0, total_duration_sec)]
        } else {
            keeps
        };

        let out_file = output_path.as_ref().to_path_buf();
        if let Some(parent) = out_file.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // Build deterministic FFmpeg input list: each entry is (input_args, input_index)
        let mut input_args: Vec<String> = vec!["-i".to_string(), src_path.to_string_lossy().to_string()];
        let mut next_idx: usize = 1;

        let intro_input = if let Some(ref intro_p) = plan.intro_video_path {
            if intro_p.exists() {
                let info = probe_media(intro_p).await.unwrap_or_default();
                let dur = info.duration_sec.max(0.5);
                let idx = next_idx;
                next_idx += 1;
                input_args.push("-i".to_string());
                input_args.push(intro_p.to_string_lossy().to_string());
                Some((idx, dur, info.has_audio))
            } else {
                None
            }
        } else {
            None
        };

        let thumb_input = if let Some(ref thumb_p) = plan.thumbnail_image_path {
            if thumb_p.exists() && plan.thumbnail_hold_sec > 0.1 {
                let dur = plan.thumbnail_hold_sec.clamp(0.5, 15.0);
                let idx = next_idx;
                next_idx += 1;
                input_args.push("-loop".to_string());
                input_args.push("1".to_string());
                input_args.push("-t".to_string());
                input_args.push(format!("{:.3}", dur + 0.5));
                input_args.push("-i".to_string());
                input_args.push(thumb_p.to_string_lossy().to_string());
                Some((idx, dur))
            } else {
                None
            }
        } else {
            None
        };

        let outro_input = if let Some(ref outro_p) = plan.outro_image_path {
            if outro_p.exists() && plan.outro_hold_sec > 0.1 {
                let dur = plan.outro_hold_sec.clamp(1.0, 20.0);
                let idx = next_idx;
                next_idx += 1;
                input_args.push("-loop".to_string());
                input_args.push("1".to_string());
                input_args.push("-t".to_string());
                input_args.push(format!("{:.3}", dur + 0.5));
                input_args.push("-i".to_string());
                input_args.push(outro_p.to_string_lossy().to_string());
                Some((idx, dur))
            } else {
                None
            }
        } else {
            None
        };

        let music_input = if let Some(ref music_p) = plan.bg_music_path {
            if music_p.exists() {
                let idx = next_idx;
                next_idx += 1;
                input_args.push("-stream_loop".to_string());
                input_args.push("-1".to_string());
                input_args.push("-i".to_string());
                input_args.push(music_p.to_string_lossy().to_string());
                Some(idx)
            } else {
                None
            }
        } else {
            None
        };

        let mut overlay_inputs = Vec::new();
        for ov in &plan.overlays {
            if ov.png_path.exists() && ov.duration_sec >= 0.5 {
                let idx = next_idx;
                next_idx += 1;
                input_args.push("-loop".to_string());
                input_args.push("1".to_string());
                input_args.push("-t".to_string());
                input_args.push(format!("{:.3}", ov.duration_sec + 0.2));
                input_args.push("-i".to_string());
                input_args.push(ov.png_path.to_string_lossy().to_string());
                overlay_inputs.push((idx, ov.start_sec, ov.duration_sec));
            }
        }

        let graph_inputs = MasterGraphInputs {
            intro_input,
            thumb_input,
            outro_input,
            music_input,
            overlay_inputs,
        };

        let (filter_complex, current_v, current_a, expected_duration_sec) =
            build_master_finishing_filtergraph(&active_keeps, plan, &graph_inputs);

        let (preset, crf, audio_bitrate) = plan.quality.encoder_params();

        let mut cmd = Command::new(&self.ffmpeg_bin);
        apply_no_window(&mut cmd);
        cmd.args(["-y", "-nostats", "-progress", "pipe:1"]);
        for arg in input_args {
            cmd.arg(arg);
        }
        cmd.args([
            "-filter_complex",
            &filter_complex,
            "-map",
            &current_v,
            "-map",
            &current_a,
            "-c:v",
            "libx264",
            "-preset",
            preset,
            "-crf",
            crf,
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-c:a",
            "aac",
            "-b:a",
            audio_bitrate,
            out_file.to_str().unwrap_or_default(),
        ]);

        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!("Failed to spawn ffmpeg master render: {}", e))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("Failed to capture ffmpeg progress stdout"))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or_else(|| anyhow!("Failed to capture ffmpeg stderr"))?;

        let stderr_handle = tokio::spawn(async move {
            let mut err_buf = Vec::new();
            let _ = stderr.read_to_end(&mut err_buf).await;
            String::from_utf8_lossy(&err_buf).to_string()
        });

        let mut lines = BufReader::new(stdout).lines();
        let mut last_pct: f64 = -1.0;

        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(us_str) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = us_str.trim().parse::<f64>() {
                    if us >= 0.0 {
                        let pct = ((us / 1_000_000.0) / expected_duration_sec * 100.0).clamp(0.0, 99.5);
                        if (pct - last_pct).abs() >= 1.0 {
                            last_pct = pct;
                            on_progress(pct.round());
                        }
                    }
                }
            } else if line.trim() == "progress=end" {
                on_progress(100.0);
            }
        }

        let status = child.wait().await?;
        let err_text = stderr_handle.await.unwrap_or_default();

        if !status.success() {
            let tail = if err_text.len() > 1000 {
                &err_text[err_text.len() - 1000..]
            } else {
                &err_text
            };
            return Err(anyhow!("FFmpeg Master Finishing failed:\n{}", tail));
        }

        on_progress(100.0);
        Ok((out_file, (expected_duration_sec * 1000.0).round() / 1000.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filtergraph_with_loudnorm_and_punch_in() {
        let keeps = vec![(0.0, 10.0), (15.0, 30.0)];
        let opts = RenderOptions {
            quality: "draft".into(),
            crossfade_ms: 10.0,
            loudnorm: true,
            punch_in_zoom: true,
            subtitle_path: None,
            source_width: 1920,
            source_height: 1080,
        };
        let (fg, v_lbl, a_lbl) = build_rough_cut_filtergraph(&keeps, &[], &opts);
        assert!(fg.contains("crop=iw/1.12:ih/1.12"));
        assert!(fg.contains("scale=1920:1080[v1]"));
        assert!(fg.contains("loudnorm=I=-14:TP=-1.5:LRA=11[a_norm]"));
        assert_eq!(v_lbl, "[v_cat]");
        assert_eq!(a_lbl, "[a_norm]");
    }

    #[test]
    fn test_escape_ffmpeg_filter_path_windows() {
        let p = Path::new(r"C:\Users\team\Videos\ep_01.ass");
        assert_eq!(
            escape_ffmpeg_filter_path(p),
            "C\\:/Users/team/Videos/ep_01.ass"
        );
    }

    #[test]
    fn test_master_finishing_filtergraph_full_assembly() {
        let keeps = vec![(10.0, 40.0), (45.0, 95.0)];
        let plan = MasterRenderPlan {
            quality: MasterQuality::Youtube1440p,
            crossfade_ms: 10.0,
            loudnorm: true,
            punch_in_zoom: true,
            fps: 30.0,
            source_width: 1280,
            source_height: 720,
            bg_music_volume_db: -16.0,
            ..Default::default()
        };
        let inputs = MasterGraphInputs {
            intro_input: Some((1, 5.0, true)),
            thumb_input: Some((2, 3.0)),
            outro_input: Some((3, 6.0)),
            music_input: Some(4),
            overlay_inputs: vec![(5, 12.0, 7.0), (6, 35.0, 6.0)],
        };
        let (fg, v_lbl, a_lbl, total_dur) =
            build_master_finishing_filtergraph(&keeps, &plan, &inputs);

        // Total duration: 5s intro + 3s thumb + (30s + 50s) teaching + 6s outro = 94s
        assert!((total_dur - 94.0).abs() < 0.01);
        // 1440p VP9-Boost Lanczos upscale
        assert!(fg.contains("scale=2560:1440:flags=lanczos"));
        // 5 concatenated segments: intro + thumb + keep0 + keep1 + outro
        assert!(fg.contains("concat=n=5:v=1:a=1[v_cat][a_cat]"));
        // Smooth alpha-faded Speaker Lower-Third & Callout overlays
        assert!(fg.contains("format=rgba,fade=t=in:st=0:d=0.40:alpha=1"));
        assert!(fg.contains("between(t,12.000,19.000)"));
        assert!(fg.contains("between(t,35.000,41.000)"));
        // Dual Intro + Outro BG music mix + loudnorm
        assert!(fg.contains("[4:a]asplit=2[m_in_raw][m_out_raw]"));
        assert!(fg.contains("amix=inputs=3:duration=first"));
        assert!(fg.contains("loudnorm=I=-14:TP=-1.5:LRA=11[a_norm]"));
        assert_eq!(v_lbl, "[v_ov_1]");
        assert_eq!(a_lbl, "[a_norm]");
    }
}
