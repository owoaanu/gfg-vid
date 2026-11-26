use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

use crate::assets::{
    render_branded_short_card_png, BrandedCardConfig, CARD_HEIGHT, CARD_WIDTH, SUB_CENTER_X,
    SUB_CENTER_Y, VIDEO_SLOT_H, VIDEO_SLOT_W, VIDEO_SLOT_X, VIDEO_SLOT_Y,
};
use crate::gemini::{call_gemini_json, DEFAULT_GEMINI_MODEL};
use crate::media::apply_no_window;
use crate::models::{CropRect, ShortClip, TimedWord};
use crate::render::escape_ffmpeg_filter_path;
use crate::timeline::{format_ass, format_srt, map_source_time_to_timeline};
use crate::vtt::{generate_editorial_transcript_text, parse_timestamp_to_seconds, NormalizedCue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortLayout {
    BrandedCard,
    VerticalBlur,
    VerticalCrop,
    Square,
    Landscape,
}

impl ShortLayout {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "branded_card" | "branded" | "card" | "gfg_card" => Self::BrandedCard,
            "vertical_crop" | "crop" | "portrait" => Self::VerticalCrop,
            "square" | "1:1" => Self::Square,
            "landscape" | "16:9" => Self::Landscape,
            _ => Self::VerticalBlur,
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::BrandedCard | Self::VerticalBlur | Self::VerticalCrop => {
                (CARD_WIDTH, CARD_HEIGHT)
            }
            Self::Square => (1080, 1080),
            Self::Landscape => (1920, 1080),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleStyle {
    Static,
    Highlight,
}

impl SubtitleStyle {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "highlight" | "karaoke" | "active_word" => Self::Highlight,
            _ => Self::Static,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShortRenderConfig {
    pub layout: ShortLayout,
    pub burn_captions: bool,
    pub subtitle_style: SubtitleStyle,
    pub caption_font_size: u32,
    pub loudnorm: bool,
    pub crop: Option<CropRect>,
    pub branded_card: Option<BrandedCardConfig>,
}

impl Default for ShortRenderConfig {
    fn default() -> Self {
        Self {
            layout: ShortLayout::BrandedCard,
            burn_captions: true,
            subtitle_style: SubtitleStyle::Static,
            caption_font_size: 50,
            loudnorm: true,
            crop: None,
            branded_card: None,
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

/// Maps source word-level timestamps through `keeps` and slices them into zero-based Short time.
/// Falls back to proportional word distribution across `clip_cues` if no raw word timings exist.
pub fn extract_words_for_edited_window(
    source_words: Option<&[TimedWord]>,
    keeps: &[(f64, f64)],
    clip_cues: &[NormalizedCue],
    edited_start: f64,
    edited_end: f64,
) -> Vec<TimedWord> {
    if let Some(words) = source_words {
        let mut mapped = Vec::new();
        for w in words {
            if let (Some(ed_s), Some(ed_e)) = (
                map_source_time_to_timeline(w.start_sec, keeps),
                map_source_time_to_timeline(w.end_sec, keeps),
            ) {
                if ed_e >= edited_start && ed_s <= edited_end {
                    let s = ((ed_s.max(edited_start) - edited_start) * 1000.0).round() / 1000.0;
                    let e = ((ed_e.min(edited_end) - edited_start)
                        .max(s + 0.03)
                        * 1000.0)
                        .round()
                        / 1000.0;
                    mapped.push(TimedWord {
                        word: w.word.clone(),
                        start_sec: s,
                        end_sec: e,
                    });
                }
            }
        }
        if !mapped.is_empty() {
            return mapped;
        }
    }

    // Proportional fallback for manual .vtt files without .words.json
    let mut synthetic = Vec::new();
    for cue in clip_cues {
        let words: Vec<&str> = cue.text.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let total_chars: usize = words.iter().map(|w| w.chars().count().max(1)).sum();
        let dur = (cue.end_sec - cue.start_sec).max(0.05);
        let mut cursor = cue.start_sec;
        for w in words {
            let weight = w.chars().count().max(1) as f64 / total_chars.max(1) as f64;
            let w_dur = (dur * weight).max(0.03);
            let next = (cursor + w_dur).min(cue.end_sec);
            synthetic.push(TimedWord {
                word: w.to_string(),
                start_sec: (cursor * 1000.0).round() / 1000.0,
                end_sec: (next.max(cursor + 0.02) * 1000.0).round() / 1000.0,
            });
            cursor = next;
        }
    }
    synthetic
}

fn hex_to_ass_bgr(hex: &str) -> String {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = &clean[0..2];
        let g = &clean[2..4];
        let b = &clean[4..6];
        return format!("&H00{}{}{}&", b.to_uppercase(), g.to_uppercase(), r.to_uppercase());
    }
    "&H001F6012&".to_string() // Default GFG Forest Green (#12601F) in ASS BGR
}

fn format_ass_ts(seconds: f64) -> String {
    let total_cs = (seconds.max(0.0) * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_sec = total_cs / 100;
    let s = total_sec % 60;
    let m = (total_sec / 60) % 60;
    let h = total_sec / 3600;
    format!("{}:{:02}:{:02}.{:02}", h, m, s, cs)
}

fn sanitize_ass_word(s: &str) -> String {
    s.replace('\\', "")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', " ")
}

/// Wraps a slice of words cleanly into balanced lines (max ~28 chars/line) using ASS `\N`.
fn wrap_ass_words(words: &[String], max_line_chars: usize, highlight_idx: Option<usize>, accent_ass: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut current_line = String::new();
    let mut current_len: usize = 0;

    for (idx, w) in words.iter().enumerate() {
        let clean = sanitize_ass_word(w);
        let w_len = clean.chars().count();
        let formatted = if highlight_idx == Some(idx) {
            format!("{{\\c{}}}{}{{\\c&H00111111&}}", accent_ass, clean)
        } else {
            clean
        };

        if current_len > 0 && current_len + 1 + w_len > max_line_chars {
            lines.push(current_line);
            current_line = formatted;
            current_len = w_len;
        } else {
            if current_len > 0 {
                current_line.push(' ');
                current_len += 1;
            }
            current_line.push_str(&formatted);
            current_len += w_len;
        }
    }
    if !current_line.is_empty() {
        lines.push(current_line);
    }
    lines.join("\\N")
}

/// Generates crisp, centered ASS subtitles positioned mathematically inside the white rectangle
/// of the 1080x1920 Branded Short Card (`x=540, y=1288`).
/// Supports both Clean Static Black lines and GFG-Green Active-Word Highlighting!
pub fn format_branded_card_ass(
    clip_cues: &[NormalizedCue],
    clip_words: &[TimedWord],
    style: SubtitleStyle,
    accent_hex: &str,
    font_size: u32,
) -> String {
    let accent_ass = hex_to_ass_bgr(accent_hex);
    let clamped_fs = font_size.clamp(32, 72);
    // Scale character wrap width inversely with font size so text fills ~80% of the 968px card cleanly
    let max_line_chars = ((830.0 / (clamped_fs as f64 * 0.52)).round() as usize).clamp(22, 42);

    let mut out = format!(
        "[Script Info]\n\
ScriptType: v4.00+\n\
PlayResX: {w}\n\
PlayResY: {h}\n\
WrapStyle: 2\n\
ScaledBorderAndShadow: yes\n\n\
[V4+ Styles]\n\
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: CardSub,DejaVu Sans,{fs},&H00111111,&H00111111,&H00FFFFFF,&H00000000,-1,0,0,0,100,100,0,0,1,0,0,5,95,95,0,1\n\n\
[Events]\n\
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        w = CARD_WIDTH,
        h = CARD_HEIGHT,
        fs = clamped_fs,
    );

    match style {
        SubtitleStyle::Static => {
            // Chunk words cleanly (up to 18 words per card -> 2-3 balanced lines filling the box)
            for cue in clip_cues {
                let raw_words: Vec<String> = cue
                    .text
                    .split_whitespace()
                    .map(String::from)
                    .collect();
                if raw_words.is_empty() {
                    continue;
                }
                if raw_words.len() <= 18 {
                    let wrapped = wrap_ass_words(&raw_words, max_line_chars, None, &accent_ass);
                    out.push_str(&format!(
                        "Dialogue: 0,{},{},CardSub,,0,0,0,,{{\\an5\\pos({},{})}}{}\n",
                        format_ass_ts(cue.start_sec),
                        format_ass_ts(cue.end_sec),
                        SUB_CENTER_X,
                        SUB_CENTER_Y,
                        wrapped
                    ));
                } else {
                    // Split overly long cues cleanly across evenly timed halves
                    let chunk_size = 14usize;
                    let chunks: Vec<&[String]> = raw_words.chunks(chunk_size).collect();
                    let step = (cue.end_sec - cue.start_sec) / chunks.len() as f64;
                    for (ci, ch) in chunks.iter().enumerate() {
                        let cs = cue.start_sec + step * ci as f64;
                        let ce = cue.start_sec + step * (ci + 1) as f64;
                        let wrapped = wrap_ass_words(ch, max_line_chars, None, &accent_ass);
                        out.push_str(&format!(
                            "Dialogue: 0,{},{},CardSub,,0,0,0,,{{\\an5\\pos({},{})}}{}\n",
                            format_ass_ts(cs),
                            format_ass_ts(ce),
                            SUB_CENTER_X,
                            SUB_CENTER_Y,
                            wrapped
                        ));
                    }
                }
            }
        }
        SubtitleStyle::Highlight => {
            // Group TimedWords into crisp up-to-12-word chunks (2-3 balanced lines) and highlight each spoken word in GFG Green
            let words = if !clip_words.is_empty() {
                clip_words.to_vec()
            } else {
                extract_words_for_edited_window(None, &[], clip_cues, 0.0, f64::MAX)
            };

            let mut idx = 0usize;
            while idx < words.len() {
                let mut end_idx = (idx + 1).min(words.len());
                while end_idx < words.len() && (end_idx - idx) < 12 {
                    let prev_word = &words[end_idx - 1].word;
                    let gap = words[end_idx].start_sec - words[end_idx - 1].end_sec;
                    // Break naturally at sentence endings or pauses >= 0.6s once we have at least 5 words
                    if (end_idx - idx) >= 5
                        && (prev_word.ends_with('.')
                            || prev_word.ends_with('?')
                            || prev_word.ends_with('!')
                            || gap >= 0.6)
                    {
                        break;
                    }
                    end_idx += 1;
                }

                let group = &words[idx..end_idx];
                let group_strings: Vec<String> = group.iter().map(|w| w.word.clone()).collect();

                for (wi, w) in group.iter().enumerate() {
                    let w_start = w.start_sec;
                    let w_end = if wi + 1 < group.len() {
                        group[wi + 1].start_sec.max(w.end_sec)
                    } else {
                        w.end_sec
                    };
                    if w_end <= w_start {
                        continue;
                    }
                    let wrapped = wrap_ass_words(&group_strings, max_line_chars, Some(wi), &accent_ass);
                    out.push_str(&format!(
                        "Dialogue: 0,{},{},CardSub,,0,0,0,,{{\\an5\\pos({},{})}}{}\n",
                        format_ass_ts(w_start),
                        format_ass_ts(w_end),
                        SUB_CENTER_X,
                        SUB_CENTER_Y,
                        wrapped
                    ));
                }

                idx = end_idx;
            }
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
        .or_else(|| {
            std::env::var("GEMINI_MODEL")
                .ok()
                .filter(|m| !m.trim().is_empty())
        })
        .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());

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

    let text_content = call_gemini_json(api_key, &model, &prompt, 0.3).await?;
    let parsed: GeminiShortsResponse = serde_json::from_str(&text_content)?;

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
/// When `layout == ShortLayout::BrandedCard`, expects input `1` to be the 1080x1920 Branded Card PNG.
pub fn build_short_filtergraph(
    source_subranges: &[(f64, f64)],
    layout: ShortLayout,
    crop: Option<CropRect>,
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

    // Optional normalized Convener webcam region crop (e.g. isolating speaker from Google Meet slide view)
    if let Some(raw_crop) = crop {
        let c = raw_crop.clamped();
        let is_full = c.x <= 0.005 && c.y <= 0.005 && c.w >= 0.99 && c.h >= 0.99;
        if !is_full {
            parts.push(format!(
                ";{current_v}crop=iw*{:.5}:ih*{:.5}:iw*{:.5}:ih*{:.5}[v_cropped]",
                c.w, c.h, c.x, c.y
            ));
            current_v = "[v_cropped]".to_string();
        }
    }

    // Aspect ratio layout formatting
    match layout {
        ShortLayout::BrandedCard => {
            // Scale & fill the 924x560 video slot cleanly, then composite onto the 1080x1920 Branded Card PNG (input 1)
            parts.push(format!(
                ";{current_v}scale={vw}:{vh}:force_original_aspect_ratio=increase,crop={vw}:{vh},setsar=1[v_slot];\
[1:v][v_slot]overlay={vx}:{vy}:shortest=1[v_framed]",
                vw = VIDEO_SLOT_W,
                vh = VIDEO_SLOT_H,
                vx = VIDEO_SLOT_X,
                vy = VIDEO_SLOT_Y,
            ));
            current_v = "[v_framed]".to_string();
        }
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
/// into `<shorts_dir>/epXX_short_YY_<slug>.mp4` with optional Branded Card, Convener Crop,
/// burned-in ASS captions (static or active-word highlight), and loudnorm.
#[allow(clippy::too_many_arguments)]
pub async fn render_short_clip<P: AsRef<Path>, O: AsRef<Path>>(
    media_path: P,
    episode_id: usize,
    clip: &ShortClip,
    keeps: &[(f64, f64)],
    retimed_cues: &[NormalizedCue],
    source_words: Option<&[TimedWord]>,
    shorts_dir: O,
    config: &ShortRenderConfig,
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

    // Render 1080x1920 Branded Card template PNG when using BrandedCard layout
    let branded_card_png: Option<PathBuf> = if config.layout == ShortLayout::BrandedCard {
        let card_cfg = config.branded_card.clone().unwrap_or_default();
        let card_png = out_dir.join(format!("_card_ep{:02}.png", episode_id));
        render_branded_short_card_png(&card_cfg, &card_png)?;
        Some(card_png)
    } else {
        None
    };

    let clip_cues = extract_cues_for_edited_window(retimed_cues, clip.start_sec, clip.end_sec);
    let clip_words = extract_words_for_edited_window(
        source_words,
        keeps,
        &clip_cues,
        clip.start_sec,
        clip.end_sec,
    );

    let mut srt_out_path: Option<String> = None;
    let mut ass_file_path: Option<PathBuf> = None;

    if !clip_cues.is_empty() {
        let srt_path = out_dir.join(format!("{}.srt", base_name));
        if fs::write(&srt_path, format_srt(&clip_cues)).is_ok() {
            srt_out_path = Some(srt_path.to_string_lossy().to_string());
        }
        if config.burn_captions {
            let ass_path = out_dir.join(format!("{}.ass", base_name));
            let ass_content = if config.layout == ShortLayout::BrandedCard {
                let accent = config
                    .branded_card
                    .as_ref()
                    .map(|c| c.accent_color.as_str())
                    .unwrap_or("#12601F");
                format_branded_card_ass(
                    &clip_cues,
                    &clip_words,
                    config.subtitle_style,
                    accent,
                    config.caption_font_size,
                )
            } else {
                let (w, h) = config.layout.dimensions();
                format_ass(&clip_cues, w, h)
            };
            if fs::write(&ass_path, ass_content).is_ok() {
                ass_file_path = Some(ass_path);
            }
        }
    }

    let (filter_complex, v_lbl, a_lbl) = build_short_filtergraph(
        &subranges,
        config.layout,
        config.crop,
        ass_file_path.as_deref(),
        config.loudnorm,
    );

    let mut cmd = Command::new(ffmpeg_bin);
    apply_no_window(&mut cmd);
    cmd.args(["-y", "-v", "error", "-i", src.to_str().unwrap_or_default()]);
    if let Some(ref card_png) = branded_card_png {
        cmd.args(["-loop", "1", "-i", card_png.to_str().unwrap_or_default()]);
    }
    cmd.args([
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
    ]);

    let output = cmd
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
        let keeps = vec![(0.0, 10.0), (20.0, 50.0)];
        let sub = extract_source_subranges_for_edited_window(&keeps, 5.0, 20.0);
        assert_eq!(sub, vec![(5.0, 10.0), (20.0, 30.0)]);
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
    fn test_build_short_filtergraph_branded_card_with_crop() {
        let sub = vec![(5.0, 15.0), (25.0, 45.0)];
        let crop = Some(CropRect {
            x: 0.72,
            y: 0.15,
            w: 0.26,
            h: 0.35,
        });
        let (fg, v, a) =
            build_short_filtergraph(&sub, ShortLayout::BrandedCard, crop, None, true);
        assert!(fg.contains("crop=iw*0.26000:ih*0.35000:iw*0.72000:ih*0.15000[v_cropped]"));
        assert!(fg.contains("scale=924:520:force_original_aspect_ratio=increase,crop=924:520"));
        assert!(fg.contains("[1:v][v_slot]overlay=78:576:shortest=1[v_framed]"));
        assert!(fg.contains("loudnorm=I=-14:TP=-1.5:LRA=11[a_norm]"));
        assert_eq!(v, "[v_framed]");
        assert_eq!(a, "[a_norm]");
    }

    #[test]
    fn test_format_branded_card_ass_static_and_highlight() {
        let cues = vec![NormalizedCue {
            index: 1,
            start_sec: 0.0,
            end_sec: 4.0,
            duration_sec: 4.0,
            speaker: "".into(),
            text: "So don't ignore the present for something futuristic.".into(),
        }];
        let ass_static =
            format_branded_card_ass(&cues, &[], SubtitleStyle::Static, "#12601F", 50);
        assert!(ass_static.contains("Style: CardSub,DejaVu Sans,50"));
        assert!(ass_static.contains("\\pos(540,1288)"));
        assert!(ass_static.contains("So don't ignore"));

        let ass_hl =
            format_branded_card_ass(&cues, &[], SubtitleStyle::Highlight, "#12601F", 50);
        assert!(ass_hl.contains("{\\c&H001F6012&}"));
        assert!(ass_hl.lines().filter(|l| l.starts_with("Dialogue:")).count() >= 8);
    }
}
