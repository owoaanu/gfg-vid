pub mod fcpxml;
pub mod kdenlive;
pub mod otio;

use crate::models::{CutSegment, YouTubeChapter};
use crate::vtt::{seconds_to_timestamp, NormalizedCue};

/// Applies boundary padding to approved cuts, merges overlapping intervals,
/// and inverts cuts into contiguous 'keep' intervals spanning 0.0 to total_duration_sec.
pub fn calculate_keep_ranges(
    cuts: &[CutSegment],
    total_duration_sec: f64,
    padding_sec: f64,
    min_clip_duration_sec: f64,
) -> Vec<(f64, f64)> {
    let mut padded_cuts: Vec<(f64, f64)> = Vec::new();

    for cut in cuts {
        if !cut.approved {
            continue;
        }
        // Padding delays cut start and pulls back cut end
        let c_start = (cut.start_sec + padding_sec).max(0.0);
        let c_end = (cut.end_sec - padding_sec).min(total_duration_sec);
        if c_end > c_start {
            padded_cuts.push((c_start, c_end));
        }
    }

    if padded_cuts.is_empty() {
        return vec![(0.0, total_duration_sec)];
    }

    // Sort cuts chronologically by start time
    padded_cuts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    // Merge overlapping or contiguous cuts
    let mut merged_cuts: Vec<(f64, f64)> = Vec::new();
    let (mut current_start, mut current_end) = padded_cuts[0];

    for (next_start, next_end) in padded_cuts.into_iter().skip(1) {
        if next_start <= current_end {
            current_end = current_end.max(next_end);
        } else {
            merged_cuts.push((current_start, current_end));
            current_start = next_start;
            current_end = next_end;
        }
    }
    merged_cuts.push((current_start, current_end));

    // Invert cuts to keeps
    let mut keeps: Vec<(f64, f64)> = Vec::new();
    let mut cursor = 0.0;

    for (cut_start, cut_end) in merged_cuts {
        if cut_start > cursor {
            let seg_duration = cut_start - cursor;
            if seg_duration >= min_clip_duration_sec {
                keeps.push((
                    (cursor * 1000.0).round() / 1000.0,
                    (cut_start * 1000.0).round() / 1000.0,
                ));
            }
        }
        cursor = cursor.max(cut_end);
    }

    if cursor < total_duration_sec {
        let seg_duration = total_duration_sec - cursor;
        if seg_duration >= min_clip_duration_sec {
            keeps.push((
                (cursor * 1000.0).round() / 1000.0,
                (total_duration_sec * 1000.0).round() / 1000.0,
            ));
        }
    }

    keeps
}

/// Maps a timestamp from the original raw video source into the timeline's cumulative playback time.
/// Returns None if the source timestamp falls within an edited-out cut segment.
pub fn map_source_time_to_timeline(source_time_sec: f64, keeps: &[(f64, f64)]) -> Option<f64> {
    let mut timeline_accum = 0.0;
    for &(keep_start, keep_end) in keeps {
        if source_time_sec < keep_start {
            return None;
        }
        if source_time_sec >= keep_start && source_time_sec <= keep_end {
            let offset_within_segment = source_time_sec - keep_start;
            return Some(((timeline_accum + offset_within_segment) * 1000.0).round() / 1000.0);
        }
        timeline_accum += keep_end - keep_start;
    }
    None
}

/// Maps source transcript cues onto the edited post-cut timeline, trimming cues
/// that partially overlap keep ranges and dropping cues fully inside cut ranges.
pub fn retime_cues_to_timeline(cues: &[NormalizedCue], keeps: &[(f64, f64)]) -> Vec<NormalizedCue> {
    let mut retimed = Vec::new();
    let mut index = 1usize;

    for cue in cues {
        let mut timeline_accum = 0.0;
        for &(k_start, k_end) in keeps {
            let overlap_start = cue.start_sec.max(k_start);
            let overlap_end = cue.end_sec.min(k_end);
            if overlap_end - overlap_start >= 0.05 {
                let new_start = ((timeline_accum + (overlap_start - k_start)) * 1000.0).round() / 1000.0;
                let new_end = ((timeline_accum + (overlap_end - k_start)) * 1000.0).round() / 1000.0;
                let dur = ((new_end - new_start) * 1000.0).round() / 1000.0;
                if dur >= 0.05 {
                    retimed.push(NormalizedCue {
                        index,
                        start_sec: new_start,
                        end_sec: new_end,
                        duration_sec: dur,
                        speaker: cue.speaker.clone(),
                        text: cue.text.clone(),
                    });
                    index += 1;
                }
            }
            timeline_accum += k_end - k_start;
        }
    }

    retimed
}

/// Maps YouTube chapters onto the edited post-cut timeline.
/// If a chapter timestamp falls inside a cut, snaps it to the start of the next surviving keep segment.
pub fn retime_chapters_to_timeline(
    chapters: &[YouTubeChapter],
    keeps: &[(f64, f64)],
) -> Vec<YouTubeChapter> {
    if keeps.is_empty() {
        return chapters.to_vec();
    }

    let mut result: Vec<YouTubeChapter> = Vec::new();

    for ch in chapters {
        let mapped = if let Some(t) = map_source_time_to_timeline(ch.seconds, keeps) {
            Some(t)
        } else {
            // Snap forward to the start of the next keep segment after ch.seconds
            let mut accum: f64 = 0.0;
            let mut snapped = None;
            for &(k_start, k_end) in keeps {
                if ch.seconds < k_start {
                    snapped = Some((accum * 1000.0).round() / 1000.0);
                    break;
                }
                accum += k_end - k_start;
            }
            snapped
        };

        if let Some(new_sec) = mapped {
            let time_str = seconds_to_timestamp(new_sec, false);
            // Avoid duplicate timestamps if two chapters collapsed onto the exact same second
            if let Some(last) = result.last() {
                if (new_sec - last.seconds).abs() < 0.5 && last.title == ch.title {
                    continue;
                }
            }
            result.push(YouTubeChapter {
                time_str,
                seconds: new_sec,
                title: ch.title.clone(),
            });
        }
    }

    result
}

fn format_srt_timestamp(seconds: f64) -> String {
    let ts = seconds_to_timestamp(seconds.max(0.0), true);
    ts.replace('.', ",")
}

fn format_ass_timestamp(seconds: f64) -> String {
    let total_cs = (seconds.max(0.0) * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_sec = total_cs / 100;
    let s = total_sec % 60;
    let m = (total_sec / 60) % 60;
    let h = total_sec / 3600;
    format!("{}:{:02}:{:02}.{:02}", h, m, s, cs)
}

/// Formats normalized cues into a standard SubRip (.srt) file.
pub fn format_srt(cues: &[NormalizedCue]) -> String {
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            format_srt_timestamp(cue.start_sec),
            format_srt_timestamp(cue.end_sec),
            cue.text.trim()
        ));
    }
    out
}

/// Formats normalized cues into a standard WebVTT (.vtt) file.
pub fn format_vtt(cues: &[NormalizedCue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        let line = if !cue.speaker.trim().is_empty() {
            format!("<v {}>{}</v>", cue.speaker.trim(), cue.text.trim())
        } else {
            cue.text.trim().to_string()
        };
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            seconds_to_timestamp(cue.start_sec, true),
            seconds_to_timestamp(cue.end_sec, true),
            line
        ));
    }
    out
}

/// Formats normalized cues into a clean, bold, high-contrast ASS subtitle file
/// suitable for both 16:9 episodes and 9:16 short-form vertical clips.
pub fn format_ass(cues: &[NormalizedCue], video_width: u32, video_height: u32) -> String {
    let is_vertical = video_height > video_width;
    let font_size = if is_vertical { 62 } else { 44 };
    let margin_v = if is_vertical { 260 } else { 70 };
    let margin_lr = if is_vertical { 80 } else { 120 };

    let mut out = format!(
        "[Script Info]\n\
ScriptType: v4.00+\n\
PlayResX: {w}\n\
PlayResY: {h}\n\
WrapStyle: 0\n\
ScaledBorderAndShadow: yes\n\n\
[V4+ Styles]\n\
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Default,DejaVu Sans,{fs},&H00FFFFFF,&H0000FFFF,&H00101010,&H80000000,-1,0,0,0,100,100,0,0,1,3.5,1.5,2,{mlr},{mlr},{mv},1\n\n\
[Events]\n\
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        w = video_width,
        h = video_height,
        fs = font_size,
        mlr = margin_lr,
        mv = margin_v,
    );

    for cue in cues {
        let clean = cue
            .text
            .trim()
            .replace('\\', "")
            .replace('{', "(")
            .replace('}', ")")
            .replace('\n', "\\N");
        if clean.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            format_ass_timestamp(cue.start_sec),
            format_ass_timestamp(cue.end_sec),
            clean
        ));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::CutCategory;

    #[test]
    fn test_calculate_keep_ranges_no_cuts() {
        let keeps = calculate_keep_ranges(&[], 100.0, 0.25, 0.15);
        assert_eq!(keeps, vec![(0.0, 100.0)]);
    }

    #[test]
    fn test_calculate_keep_ranges_with_padding() {
        let cuts = vec![CutSegment {
            id: 1,
            start_sec: 10.0,
            end_sec: 20.0,
            duration_sec: 10.0,
            category: CutCategory::Technical,
            reason: "Dead air".into(),
            transcript_snippet: "".into(),
            approved: true,
        }];

        // Padding = 0.25 -> cut starts at 10.25 and ends at 19.75
        // Keeps: [0.0, 10.25] and [19.75, 100.0]
        let keeps = calculate_keep_ranges(&cuts, 100.0, 0.25, 0.15);
        assert_eq!(keeps, vec![(0.0, 10.25), (19.75, 100.0)]);
    }

    #[test]
    fn test_map_source_time_to_timeline() {
        let keeps = vec![(0.0, 10.0), (20.0, 50.0)];
        assert_eq!(map_source_time_to_timeline(5.0, &keeps), Some(5.0));
        assert_eq!(map_source_time_to_timeline(15.0, &keeps), None); // In cut
        assert_eq!(map_source_time_to_timeline(25.0, &keeps), Some(15.0)); // 10.0 + 5.0
    }

    #[test]
    fn test_retime_cues_and_chapters() {
        let keeps = vec![(0.0, 10.0), (20.0, 50.0)];
        let cues = vec![
            NormalizedCue {
                index: 1,
                start_sec: 2.0,
                end_sec: 5.0,
                duration_sec: 3.0,
                speaker: "Host".into(),
                text: "Welcome".into(),
            },
            NormalizedCue {
                index: 2,
                start_sec: 12.0,
                end_sec: 18.0,
                duration_sec: 6.0,
                speaker: "".into(),
                text: "Dead air glitch".into(),
            },
            NormalizedCue {
                index: 3,
                start_sec: 25.0,
                end_sec: 30.0,
                duration_sec: 5.0,
                speaker: "Host".into(),
                text: "Main topic".into(),
            },
        ];

        let retimed = retime_cues_to_timeline(&cues, &keeps);
        assert_eq!(retimed.len(), 2);
        assert_eq!(retimed[0].start_sec, 2.0);
        assert_eq!(retimed[0].end_sec, 5.0);
        assert_eq!(retimed[1].start_sec, 15.0);
        assert_eq!(retimed[1].end_sec, 20.0);

        let srt = format_srt(&retimed);
        assert!(srt.contains("00:00:15,000 --> 00:00:20,000"));
        assert!(srt.contains("Main topic"));

        let vtt = format_vtt(&retimed);
        assert!(vtt.starts_with("WEBVTT"));
        assert!(vtt.contains("<v Host>Main topic</v>"));

        let chapters = vec![
            YouTubeChapter { time_str: "00:00:00".into(), seconds: 0.0, title: "Intro".into() },
            YouTubeChapter { time_str: "00:00:15".into(), seconds: 15.0, title: "Snapped".into() },
            YouTubeChapter { time_str: "00:00:30".into(), seconds: 30.0, title: "Deep Dive".into() },
        ];
        let shifted = retime_chapters_to_timeline(&chapters, &keeps);
        assert_eq!(shifted.len(), 3);
        assert_eq!(shifted[0].seconds, 0.0);
        assert_eq!(shifted[1].seconds, 10.0);
        assert_eq!(shifted[2].seconds, 20.0);
        assert_eq!(shifted[2].time_str, "00:00:20");
    }
}
