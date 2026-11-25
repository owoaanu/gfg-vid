use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

use crate::media::apply_no_window;
use crate::models::ShortClip;
use crate::render::escape_ffmpeg_filter_path;
use crate::timeline::{format_ass, format_srt};
use crate::vtt::{generate_editorial_transcript_text, parse_timestamp_to_seconds, NormalizedCue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortLayout {
    VerticalBlur,
    VerticalCrop,
    Square,
    Landscape,
}

impl ShortLayout {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "vertical_crop" | "crop" | "portrait" => Self::VerticalCrop,
            "square" | "1:1" => Self::Square,
            "landscape" | "16:9" => Self::Landscape,
            _ => Self::VerticalBlur,
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::VerticalBlur | Self::VerticalCrop => (1080, 1920),
            Self::Square => (1080, 1080),
            Self::Landscape => (1920, 1080),
        }
    }
}

/// Maps a timestamp on the EDITED (post-cut) timeline back into the original source video timestamp.
pub fn map_edited_time_to_source(edited_sec: f64, keeps: &[(f64, f64)]) -> Option<f64> {
    if keeps.is_empty() || edited_sec < 0.0 {
        return None;
    }
    let mut accum = 0.0;
    for &(k_start, k_end) in keeps {
        let dur = (k_end - k_start).max(0.0);
        if edited_sec <= accum + dur + 1e-6 {
            let offset = (edited_sec - accum).clamp(0.0, dur);
            return Some(((k_start + offset) * 1000.0).round() / 1000.0);
        }
        accum += dur;
    }
    keeps.last().map(|&(_, end)| end)
}

/// Given an edited-timeline window `[edited_start, edited_end]` (post-cut time),
/// returns the exact sequence of source video `[start, end]` keep sub-ranges that make up
/// that Short clip — automatically skipping every approved cut inside the window!
pub fn extract_source_subranges_for_edited_window(
    keeps: &[(f64, f64)],
    edited_start: f64,
    edited_end: f64,
) -> Vec<(f64, f64)> {
    if edited_end <= edited_start || keeps.is_empty() {
        return Vec::new();
    }

    let mut subranges = Vec::new();
    let mut accum = 0.0;

    for &(k_start, k_end) in keeps {
        let seg_dur = (k_end - k_start).max(0.0);
        let seg_edited_start = accum;
        let seg_edited_end = accum + seg_dur;

        let ov_start = edited_start.max(seg_edited_start);
        let ov_end = edited_end.min(seg_edited_end);
        if ov_end - ov_start >= 0.05 {
            let src_s = ((k_start + (ov_start - seg_edited_start)) * 1000.0).round() / 1000.0;
            let src_e = ((k_start + (ov_end - seg_edited_start)) * 1000.0).round() / 1000.0;
            if src_e - src_s >= 0.05 {
                subranges.push((src_s, src_e));
            }
        }

        accum = seg_edited_end;
    }

    subranges
}

/// Extracts and zero-bases re-timed post-cut cues for a specific Short window `[edited_start, edited_end]`.
pub fn extract_cues_for_edited_window(
    retimed_cues: &[NormalizedCue],
    edited_start: f64,
    edited_end: f64,
) -> Vec<NormalizedCue> {
    let mut out = Vec::new();
    for cue in retimed_cues {
        let ov_start = cue.start_sec.max(edited_start);
        let ov_end = cue.end_sec.min(edited_end);
        if ov_end - ov_start >= 0.05 {
            let s = ((ov_start - edited_start) * 1000.0).round() / 1000.0;
            let e = ((ov_end - edited_start) * 1000.0).round() / 1000.0;
            out.push(NormalizedCue {
                index: out.len() + 1,
                start_sec: s,
                end_sec: e,
                duration_sec: ((e - s) * 1000.0).round() / 1000.0,
                speaker: cue.speaker.clone(),
                text: cue.text.clone(),
            });
        }
    }
    out
}

#[derive(Debug, Deserialize)]
struct GeminiShortItem {
    title: String,
    #[serde(default)]
    hook: String,
    #[serde(default)]
    reason: String,
    #[serde(default = "default_score")]
    score: u8,
    start: String,
    end: String,
}

fn default_score() -> u8 {
    80
}

#[derive(Debug, Deserialize)]
struct GeminiShortsResponse {
    #[serde(default)]
    shorts: Vec<GeminiShortItem>,
}

/// Uses Gemini (free AI Studio tier) to identify 3-8 standalone short-form clips (30-75s)
/// from the CLEANED, post-cut transcript.
pub async fn detect_shorts_with_gemini(
    api_key: &str,
    model_name: Option<&str>,
    retimed_cues: &[NormalizedCue],
    episode_title: &str,
    target_count: usize,
) -> Result<Vec<ShortClip>> {
    if api_key.trim().is_empty() {
        return Err(anyhow!(
            "GEMINI_API_KEY is required to auto-detect short-form clips. Configure it in Studio Settings."
        ));
    }
    if retimed_cues.is_empty() {
        return Err(anyhow!("Cleaned post-cut transcript is empty."));
    }

    let model = model_name
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .or_else(|| std::env::var("GEMINI_MODEL").ok())
        .unwrap_or_else(|| "gemini-2.5-flash".to_string());

    let max_edited_sec = retimed_cues.last().map(|c| c.end_sec).unwrap_or(0.0);
    let count = target_count.clamp(1, 10);
    let formatted_transcript = generate_editorial_transcript_text(retimed_cues, false);

    let prompt = format!(
        r#"You are an expert short-form video producer (YouTube Shorts, Instagram Reels, TikTok) specializing in webinars, talks, and podcasts.

Below is the CLEANED, POST-CUT transcript of "{episode_title}". All dead air and technical glitches have already been removed.

Your task: Identify the top {count} standalone, high-impact short-form clips from this cleaned transcript.

Strict Requirements:
1. Each clip MUST be between 25 seconds and 75 seconds long.
2. Each clip MUST start cleanly at the beginning of a compelling hook or thought and end cleanly on a complete sentence / punchline (never cut mid-sentence).
3. Clips should NOT overlap each other.
4. Use exact timecodes (`HH:MM:SS.mmm` or `MM:SS`) strictly from the transcript provided below.
5. Score each clip from 1 to 100 based on hook strength, standalone clarity, and emotional/practical value.

Return STRICT JSON matching this schema:
{{
  "shorts": [
    {{
      "title": "Short punchy title (max 60 chars)",
      "hook": "Exact opening sentence or key quote",
      "reason": "Why this clip works well standalone on social media",
      "score": 92,
      "start": "00:04:12.000",
      "end": "00:05:02.500"
    }}
  ]
}}

Cleaned Post-Cut Transcript:
{formatted_transcript}
"#
    );

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
        model,
        api_key.trim()
    );

    let req_body = serde_json::json!({
        "contents": [{ "parts": [{ "text": prompt }] }],
        "generationConfig": {
            "responseMimeType": "application/json",
            "temperature": 0.3
        }
    });

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;
    let res = client.post(&url).json(&req_body).send().await?;

    if !res.status().is_success() {
        let status = res.status();
        let err_text = res.text().await.unwrap_or_default();
        return Err(anyhow!("Gemini Shorts API error ({}): {}", status, err_text));
    }

    let resp_json: Value = res.json().await?;
    let text_content = resp_json["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .ok_or_else(|| anyhow!("Missing text in Gemini Shorts response"))?;

    let parsed: GeminiShortsResponse = serde_json::from_str(text_content)?;

    let mut shorts = Vec::new();
    for item in parsed.shorts {
        if let (Ok(raw_s), Ok(raw_e)) = (
            parse_timestamp_to_seconds(&item.start),
            parse_timestamp_to_seconds(&item.end),
        ) {
            let start_sec = raw_s.clamp(0.0, max_edited_sec);
            let end_sec = raw_e.clamp(start_sec, max_edited_sec);
            let dur = ((end_sec - start_sec) * 1000.0).round() / 1000.0;
            if dur >= 5.0 {
                shorts.push(ShortClip {
                    id: shorts.len() + 1,
                    title: item.title.trim().to_string(),
                    hook: item.hook.trim().to_string(),
                    reason: item.reason.trim().to_string(),
                    score: item.score.min(100),
                    start_sec: (start_sec * 1000.0).round() / 1000.0,
                    end_sec: (end_sec * 1000.0).round() / 1000.0,
                    duration_sec: dur,
                    selected: true,
                });
            }
        }
    }

    shorts.sort_by(|a, b| b.score.cmp(&a.score));
    for (idx, s) in shorts.iter_mut().enumerate() {
        s.id = idx + 1;
    }

    Ok(shorts)
}

/// Builds the FFmpeg `filter_complex` string for rendering a single Short clip from source keep sub-ranges.
pub fn build_short_filtergraph(
    source_subranges: &[(f64, f64)],
    layout: ShortLayout,
    subtitle_ass_path: Option<&Path>,
    loudnorm: bool,
) -> (String, String, String) {
    let mut parts: Vec<String> = Vec::new();
    let n = source_subranges.len();
    let fade_sec = 0.010;

    for (i, &(s, e)) in source_subranges.iter().enumerate() {
        parts.push(format!(
            "[0:v]trim=start={}:end={},setpts=PTS-STARTPTS[sv{}];",
            s, e, i
        ));
        let seg_dur = (e - s).max(0.05);
        let out_fade = (seg_dur - fade_sec).max(0.0);
        parts.push(format!(
            "[0:a]atrim=start={}:end={},asetpts=PTS-STARTPTS,afade=t=in:st=0:d={},afade=t=out:st={:.3}:d={}[sa{}];",
            s, e, fade_sec, out_fade, fade_sec, i
        ));
    }

    let concat_inputs: String = (0..n).map(|i| format!("[sv{}][sa{}]", i, i)).collect();
    parts.push(format!(
        "{concat_inputs}concat=n={n}:v=1:a=1[v_cat][a_cat]"
    ));

    let mut current_v = "[v_cat]".to_string();
    let mut current_a = "[a_cat]".to_string();

    // Aspect ratio layout formatting
    match layout {
        ShortLayout::VerticalBlur => {
            parts.push(format!(
                ";{current_v}split=2[v_bg_in][v_fg_in];\
[v_bg_in]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,gblur=sigma=28[v_bg];\
[v_fg_in]scale=1080:-2:force_original_aspect_ratio=decrease[v_fg];\
[v_bg][v_fg]overlay=(W-w)/2:(H-h)/2[v_framed]"
            ));
            current_v = "[v_framed]".to_string();
        }
        ShortLayout::VerticalCrop => {
            parts.push(format!(
                ";{current_v}scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920[v_framed]"
            ));
            current_v = "[v_framed]".to_string();
        }
        ShortLayout::Square => {
            parts.push(format!(
                ";{current_v}scale=1080:1080:force_original_aspect_ratio=increase,crop=1080:1080[v_framed]"
            ));
            current_v = "[v_framed]".to_string();
        }
        ShortLayout::Landscape => {
            parts.push(format!(
                ";{current_v}scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2[v_framed]"
            ));
            current_v = "[v_framed]".to_string();
        }
    }

    if let Some(ass_path) = subtitle_ass_path {
        if ass_path.exists() {
            let escaped = escape_ffmpeg_filter_path(ass_path);
            parts.push(format!(";{current_v}ass='{escaped}'[v_sub]"));
            current_v = "[v_sub]".to_string();
        }
    }

    if loudnorm {
        parts.push(format!(";{current_a}loudnorm=I=-14:TP=-1.5:LRA=11[a_norm]"));
        current_a = "[a_norm]".to_string();
    }

    (parts.join(""), current_v, current_a)
}

fn sanitize_slug(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let compact = s
        .split('_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    let trimmed = if compact.len() > 36 {
        &compact[..36]
    } else {
        &compact
    };
    if trimmed.is_empty() {
        "clip".to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderedShort {
    pub id: usize,
    pub title: String,
    pub output_path: String,
    pub subtitle_path: Option<String>,
    pub duration_sec: f64,
}

/// Renders a single post-cut Short directly from the source video (skipping all approved cuts!)
/// into `<shorts_dir>/epXX_short_YY_<slug>.mp4` with optional burned-in ASS captions and loudnorm.
#[allow(clippy::too_many_arguments)]
pub async fn render_short_clip<P: AsRef<Path>, O: AsRef<Path>>(
    media_path: P,
    episode_id: usize,
    clip: &ShortClip,
    keeps: &[(f64, f64)],
    retimed_cues: &[NormalizedCue],
    shorts_dir: O,
    layout: ShortLayout,
    burn_captions: bool,
    loudnorm: bool,
    ffmpeg_bin: &str,
) -> Result<RenderedShort> {
    let src = media_path.as_ref();
    if !src.exists() {
        return Err(anyhow!("Source media not found: {:?}", src));
    }

    let subranges = extract_source_subranges_for_edited_window(keeps, clip.start_sec, clip.end_sec);
    if subranges.is_empty() {
        return Err(anyhow!(
            "Short #{} ({:.1}s–{:.1}s) produced no valid keep segments.",
            clip.id,
            clip.start_sec,
            clip.end_sec
        ));
    }

    let out_dir = shorts_dir.as_ref();
    fs::create_dir_all(out_dir)?;

    let slug = sanitize_slug(&clip.title);
    let base_name = format!("ep{:02}_short_{:02}_{}", episode_id, clip.id, slug);
    let out_mp4 = out_dir.join(format!("{}.mp4", base_name));

    let clip_cues = extract_cues_for_edited_window(retimed_cues, clip.start_sec, clip.end_sec);
    let mut srt_out_path: Option<String> = None;
    let mut ass_file_path: Option<PathBuf> = None;

    if !clip_cues.is_empty() {
        let srt_path = out_dir.join(format!("{}.srt", base_name));
        if fs::write(&srt_path, format_srt(&clip_cues)).is_ok() {
            srt_out_path = Some(srt_path.to_string_lossy().to_string());
        }
        if burn_captions {
            let (w, h) = layout.dimensions();
            let ass_path = out_dir.join(format!("{}.ass", base_name));
            if fs::write(&ass_path, format_ass(&clip_cues, w, h)).is_ok() {
                ass_file_path = Some(ass_path);
            }
        }
    }

    let (filter_complex, v_lbl, a_lbl) =
        build_short_filtergraph(&subranges, layout, ass_file_path.as_deref(), loudnorm);

    let mut cmd = Command::new(ffmpeg_bin);
    apply_no_window(&mut cmd);
    let output = cmd
        .args([
            "-y",
            "-v",
            "error",
            "-i",
            src.to_str().unwrap_or_default(),
            "-filter_complex",
            &filter_complex,
            "-map",
            &v_lbl,
            "-map",
            &a_lbl,
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            out_mp4.to_str().unwrap_or_default(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| anyhow!("Failed to run FFmpeg for Short #{}: {}", clip.id, e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "FFmpeg failed rendering Short #{}: {}",
            clip.id,
            err
        ));
    }

    let actual_dur: f64 = subranges.iter().map(|(s, e)| (e - s).max(0.0)).sum();

    Ok(RenderedShort {
        id: clip.id,
        title: clip.title.clone(),
        output_path: out_mp4.to_string_lossy().to_string(),
        subtitle_path: srt_out_path,
        duration_sec: (actual_dur * 1000.0).round() / 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_source_subranges_across_cut() {
        // Keeps: [0..10] (10s edited), [20..50] (30s edited -> 10..40 edited)
        let keeps = vec![(0.0, 10.0), (20.0, 50.0)];

        // Edited window [5.0 .. 20.0] spans 5..10 of keep #1 and 20..30 of keep #2!
        let sub = extract_source_subranges_for_edited_window(&keeps, 5.0, 20.0);
        assert_eq!(sub, vec![(5.0, 10.0), (20.0, 30.0)]);

        // Edited time 15.0 maps to source 25.0
        assert_eq!(map_edited_time_to_source(15.0, &keeps), Some(25.0));
        assert_eq!(map_edited_time_to_source(5.0, &keeps), Some(5.0));
    }

    #[test]
    fn test_extract_cues_for_edited_window() {
        let cues = vec![
            NormalizedCue {
                index: 1,
                start_sec: 10.0,
                end_sec: 14.0,
                duration_sec: 4.0,
                speaker: "".into(),
                text: "Hook line".into(),
            },
            NormalizedCue {
                index: 2,
                start_sec: 14.5,
                end_sec: 20.0,
                duration_sec: 5.5,
                speaker: "".into(),
                text: "Payoff line".into(),
            },
        ];
        let sliced = extract_cues_for_edited_window(&cues, 10.0, 18.0);
        assert_eq!(sliced.len(), 2);
        assert_eq!(sliced[0].start_sec, 0.0);
        assert_eq!(sliced[0].end_sec, 4.0);
        assert_eq!(sliced[1].start_sec, 4.5);
        assert_eq!(sliced[1].end_sec, 8.0);
    }

    #[test]
    fn test_build_short_filtergraph_vertical_blur() {
        let sub = vec![(5.0, 15.0), (25.0, 45.0)];
        let (fg, v, a) = build_short_filtergraph(&sub, ShortLayout::VerticalBlur, None, true);
        assert!(fg.contains("gblur=sigma=28"));
        assert!(fg.contains("overlay=(W-w)/2:(H-h)/2[v_framed]"));
        assert!(fg.contains("loudnorm=I=-14:TP=-1.5:LRA=11[a_norm]"));
        assert_eq!(v, "[v_framed]");
        assert_eq!(a, "[a_norm]");
    }
}
