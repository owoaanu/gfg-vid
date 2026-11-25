use anyhow::{anyhow, Result};
use regex::Regex;
use std::sync::LazyLock;

use crate::models::{CutCategory, CutSegment};

static TIMECODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"((?:\d{1,2}:)?\d{2}:\d{2}[\.,]\d{3})\s*-->\s*((?:\d{1,2}:)?\d{2}:\d{2}[\.,]\d{3})")
        .expect("Valid timecode regex")
});

static V_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<v\s+([^>]+)>(.*?)(?:</v>|$)").expect("Valid <v> tag regex")
});

static STRIP_TAGS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<[^>]+>").expect("Valid HTML tag stripping regex")
});

static COLON_SPEAKER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Z][A-Za-z0-9\s\.\-_]{1,30}):\s*(.+)$")
        .expect("Valid speaker colon regex")
});

const INTENTIONAL_REPEAT_WORDS: &[&str] = &[
    "very", "so", "really", "many", "much", "amen", "yes", "no", "lord", "god", "pray", "thank",
    "holy", "please", "more", "far", "long", "well", "good", "right", "now", "come", "go",
];

/// Detects accidental consecutive repeated words (vocal stutters) like "the the" or "we we",
/// while ignoring deliberate rhetorical emphasis words like "very very" or "Amen. Amen."
pub fn find_consecutive_repeated_word(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
        .filter(|w| w.len() >= 2)
        .collect();

    for window in words.windows(2) {
        if window[0].eq_ignore_ascii_case(window[1]) {
            let lower = window[0].to_ascii_lowercase();
            if INTENTIONAL_REPEAT_WORDS.contains(&lower.as_str()) {
                continue;
            }
            return Some(format!("{} {}", window[0], window[1]));
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedCue {
    pub index: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub speaker: String,
    pub text: String,
}

impl NormalizedCue {
    pub fn new(index: usize, start_sec: f64, end_sec: f64, speaker: String, text: String) -> Self {
        let duration_sec = ((end_sec - start_sec) * 1000.0).round() / 1000.0;
        Self {
            index,
            start_sec,
            end_sec,
            duration_sec,
            speaker,
            text,
        }
    }
}

/// Parses timestamp string (HH:MM:SS.mmm or MM:SS.mmm or SS.mmm) into f64 seconds.
pub fn parse_timestamp_to_seconds(ts_str: &str) -> Result<f64> {
    let clean = ts_str.trim().replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();

    match parts.len() {
        3 => {
            let h: f64 = parts[0].parse()?;
            let m: f64 = parts[1].parse()?;
            let s: f64 = parts[2].parse()?;
            Ok(((h * 3600.0 + m * 60.0 + s) * 1000.0).round() / 1000.0)
        }
        2 => {
            let m: f64 = parts[0].parse()?;
            let s: f64 = parts[1].parse()?;
            Ok(((m * 60.0 + s) * 1000.0).round() / 1000.0)
        }
        1 => {
            let s: f64 = parts[0].parse()?;
            Ok((s * 1000.0).round() / 1000.0)
        }
        _ => Err(anyhow!("Unrecognized timestamp format: '{}'", ts_str)),
    }
}

/// Formats seconds into HH:MM:SS.mmm or HH:MM:SS.
pub fn seconds_to_timestamp(seconds: f64, include_ms: bool) -> String {
    let total = seconds.max(0.0);
    let h = (total / 3600.0).floor() as u64;
    let remainder = total % 3600.0;
    let m = (remainder / 60.0).floor() as u64;
    let s = remainder % 60.0;

    if include_ms {
        format!("{:02}:{:02}:{:06.3}", h, m, s)
    } else {
        format!("{:02}:{:02}:{:02}", h, m, s.floor() as u64)
    }
}

/// Extracts speaker name and cleaned text from raw cue text.
pub fn clean_vtt_text(raw_text: &str) -> (String, String) {
    let mut speaker = String::new();
    let mut cleaned = raw_text.trim().to_string();

    // Check Case 1: <v Speaker Name>Text</v>
    if let Some(caps) = V_TAG_RE.captures(&cleaned) {
        speaker = caps[1].trim().to_string();
        cleaned = caps[2].trim().to_string();
    }

    // Strip remaining tags like <b>, <i>, <c.color>
    cleaned = STRIP_TAGS_RE.replace_all(&cleaned, "").trim().to_string();

    // Check Case 2: Speaker: Text
    if speaker.is_empty() {
        if let Some(caps) = COLON_SPEAKER_RE.captures(&cleaned) {
            speaker = caps[1].trim().to_string();
            cleaned = caps[2].trim().to_string();
        }
    }

    (speaker, cleaned)
}

/// Parses full WebVTT string content into normalized cues.
pub fn parse_vtt(content: &str) -> Result<Vec<NormalizedCue>> {
    let mut cues = Vec::new();
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let blocks: Vec<&str> = normalized.split("\n\n").collect();
    let mut cue_idx = 1;

    for block in blocks {
        let lines: Vec<&str> = block
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();

        if lines.is_empty() {
            continue;
        }

        // Find timecode line
        let mut tc_line_idx = None;
        let mut start_str = "";
        let mut end_str = "";

        for (idx, line) in lines.iter().enumerate() {
            if let Some(caps) = TIMECODE_RE.captures(line) {
                tc_line_idx = Some(idx);
                start_str = caps.get(1).unwrap().as_str();
                end_str = caps.get(2).unwrap().as_str();
                break;
            }
        }

        if let Some(t_idx) = tc_line_idx {
            let text_lines = &lines[t_idx + 1..];
            let raw_text = text_lines.join(" ");
            if raw_text.is_empty() {
                continue;
            }

            let (speaker, cleaned_text) = clean_vtt_text(&raw_text);
            let start_sec = parse_timestamp_to_seconds(start_str)?;
            let end_sec = parse_timestamp_to_seconds(end_str)?;

            if end_sec > start_sec {
                cues.push(NormalizedCue::new(
                    cue_idx,
                    start_sec,
                    end_sec,
                    speaker,
                    cleaned_text,
                ));
                cue_idx += 1;
            }
        }
    }

    Ok(cues)
}

/// Parses a WebVTT file from disk.
pub fn parse_vtt_file<P: AsRef<std::path::Path>>(path: P) -> Result<Vec<NormalizedCue>> {
    let content = std::fs::read_to_string(path)?;
    parse_vtt(&content)
}

/// Finds gaps between cues where silence duration >= min_gap_sec.
/// Returns (gap_start, gap_end, gap_duration).
pub fn find_silence_gaps(cues: &[NormalizedCue], min_gap_sec: f64) -> Vec<(f64, f64, f64)> {
    let mut gaps = Vec::new();
    if cues.len() < 2 {
        return gaps;
    }

    for i in 0..cues.len() - 1 {
        let curr_end = cues[i].end_sec;
        let next_start = cues[i + 1].start_sec;
        let gap_duration = ((next_start - curr_end) * 1000.0).round() / 1000.0;
        if gap_duration >= min_gap_sec {
            gaps.push((curr_end, next_start, gap_duration));
        }
    }
    gaps
}

/// Formats cues into LLM-friendly editorial transcript annotated with timestamps and pause durations.
pub fn generate_editorial_transcript_text(cues: &[NormalizedCue], annotate_pauses: bool) -> String {
    let mut lines = Vec::new();

    for (i, cue) in cues.iter().enumerate() {
        let ts = seconds_to_timestamp(cue.start_sec, true);
        let speaker_prefix = if !cue.speaker.is_empty() {
            format!("[{}] ", cue.speaker)
        } else {
            String::new()
        };
        lines.push(format!("[{}] {}{}", ts, speaker_prefix, cue.text));

        if annotate_pauses && i < cues.len() - 1 {
            let gap = cues[i + 1].start_sec - cue.end_sec;
            if gap >= 1.5 {
                lines.push(format!("  --> [DEAD AIR / SILENCE: {:.1}s]", gap));
            }
        }
    }

    lines.join("\n")
}

/// Detects mechanical silence gaps and stutters directly from cues.
pub fn detect_mechanical_cuts(
    cues: &[NormalizedCue],
    min_silence_sec: f64,
    detect_stutters: bool,
) -> Vec<CutSegment> {
    let mut cuts = Vec::new();
    let mut cut_id = 1;

    // 1. Silence gaps between speech
    if cues.len() >= 2 {
        for i in 0..cues.len() - 1 {
            let curr_end = cues[i].end_sec;
            let next_start = cues[i + 1].start_sec;
            let gap_duration = ((next_start - curr_end) * 1000.0).round() / 1000.0;

            if gap_duration >= min_silence_sec {
                let prev_chars: Vec<char> = cues[i].text.chars().collect();
                let prev_snip: String = if prev_chars.len() > 30 {
                    prev_chars[prev_chars.len() - 30..].iter().collect()
                } else {
                    cues[i].text.clone()
                };
                let next_snip: String = cues[i + 1].text.chars().take(30).collect();

                cuts.push(CutSegment {
                    id: cut_id,
                    start_sec: curr_end,
                    end_sec: next_start,
                    duration_sec: gap_duration,
                    category: CutCategory::Technical,
                    reason: format!("Dead air / speech pause exceeding {:.1}s", min_silence_sec),
                    transcript_snippet: format!(
                        "...{} [SILENCE {:.1}s] {}...",
                        prev_snip, gap_duration, next_snip
                    ),
                    approved: true,
                });
                cut_id += 1;
            }
        }
    }

    // 2. Pure mechanical vocal stutters (short standalone stumbled cues only;
    //    contextual restarts inside longer sentences are handled semantically by Gemini)
    if detect_stutters {
        for cue in cues {
            if let Some(repetition) = find_consecutive_repeated_word(&cue.text) {
                let word_count = cue.text.split_whitespace().count();
                if word_count <= 4 && cue.duration_sec <= 2.5 {
                    cuts.push(CutSegment {
                        id: cut_id,
                        start_sec: cue.start_sec,
                        end_sec: cue.end_sec,
                        duration_sec: cue.duration_sec,
                        category: CutCategory::Technical,
                        reason: format!("Accidental vocal stutter ('{}')", repetition),
                        transcript_snippet: cue.text.clone(),
                        approved: true,
                    });
                    cut_id += 1;
                }
            }
        }
    }

    cuts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_timestamp_to_seconds() {
        assert_eq!(parse_timestamp_to_seconds("00:01:23.456").unwrap(), 83.456);
        assert_eq!(parse_timestamp_to_seconds("01:23.456").unwrap(), 83.456);
        assert_eq!(parse_timestamp_to_seconds("00:00:10,500").unwrap(), 10.5);
        assert_eq!(parse_timestamp_to_seconds("45.123").unwrap(), 45.123);
    }

    #[test]
    fn test_seconds_to_timestamp() {
        assert_eq!(seconds_to_timestamp(83.456, true), "00:01:23.456");
        assert_eq!(seconds_to_timestamp(83.456, false), "00:01:23");
        assert_eq!(seconds_to_timestamp(3661.0, false), "01:01:01");
    }

    #[test]
    fn test_clean_vtt_text() {
        let (speaker, text) = clean_vtt_text("<v Jane Doe>Hello everyone</v>");
        assert_eq!(speaker, "Jane Doe");
        assert_eq!(text, "Hello everyone");

        let (speaker2, text2) = clean_vtt_text("John Smith: Welcome to the presentation.");
        assert_eq!(speaker2, "John Smith");
        assert_eq!(text2, "Welcome to the presentation.");

        let (speaker3, text3) = clean_vtt_text("Just regular speech without speaker tag.");
        assert_eq!(speaker3, "");
        assert_eq!(text3, "Just regular speech without speaker tag.");
    }

    #[test]
    fn test_vtt_parsing() {
        let sample = "WEBVTT\n\n1\n00:00:01.000 --> 00:00:04.000\n<v Alice>Hello world</v>\n\n2\n00:00:08.000 --> 00:00:10.000\nBob: Welcome back\n";
        let cues = parse_vtt(sample).unwrap();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].speaker, "Alice");
        assert_eq!(cues[0].text, "Hello world");
        assert_eq!(cues[0].start_sec, 1.0);
        assert_eq!(cues[0].end_sec, 4.0);

        let gaps = find_silence_gaps(&cues, 2.0);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0], (4.0, 8.0, 4.0));
    }

    #[test]
    fn test_detect_stutters() {
        assert_eq!(
            find_consecutive_repeated_word("I think the the problem is clear"),
            Some("the the".to_string())
        );
        assert_eq!(
            find_consecutive_repeated_word("Wait, wait! That is amazing."),
            Some("Wait wait".to_string())
        );
        assert_eq!(
            find_consecutive_repeated_word("No repetition here"),
            None
        );
    }
}
