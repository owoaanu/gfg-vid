use anyhow::{anyhow, Result};
use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::LazyLock;
use tokio::process::Command;

use crate::media::{apply_no_window, resolve_ffmpeg_bin};
use crate::models::{CutCategory, CutSegment};
use crate::vtt::{seconds_to_timestamp, NormalizedCue};

static SILENCE_START_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"silence_start:\s*([\d\.]+)").expect("Valid silence start regex")
});

static SILENCE_END_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"silence_end:\s*([\d\.]+)\s*\|\s*silence_duration:\s*([\d\.]+)")
        .expect("Valid silence end regex")
});

// Only match pure standalone vocal hesitations mechanically.
// Contextual phrases like "kind of", "sort of", "you know" are left to Gemini
// so valid speech like "this kind of closeness" is never falsely cut.
static FILLER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(um+|uh+|uhm+|er+|erm+|ah+|hmm+)\b")
        .expect("Valid filler regex")
});

pub struct AudioAnalyzer {
    pub ffmpeg_bin: String,
}

impl Default for AudioAnalyzer {
    fn default() -> Self {
        Self {
            ffmpeg_bin: resolve_ffmpeg_bin(),
        }
    }
}

impl AudioAnalyzer {
    pub fn new(ffmpeg_bin: &str) -> Self {
        Self {
            ffmpeg_bin: ffmpeg_bin.to_string(),
        }
    }

    /// Runs FFmpeg silencedetect to identify millisecond-accurate silence intervals directly from audio.
    pub async fn detect_acoustic_silences<P: AsRef<Path>>(
        &self,
        media_path: P,
        min_silence_sec: f64,
        noise_threshold_db: f64,
    ) -> Result<Vec<CutSegment>> {
        let path = media_path.as_ref();
        if !path.exists() {
            return Err(anyhow!("Media file not found: {:?}", path));
        }

        let af_filter = format!(
            "silencedetect=noise={}dB:d={}",
            noise_threshold_db, min_silence_sec
        );

        let mut cmd = Command::new(&self.ffmpeg_bin);
        apply_no_window(&mut cmd);
        let output = cmd
            .args([
                "-nostats",
                "-i",
                path.to_str().unwrap_or_default(),
                "-af",
                &af_filter,
                "-f",
                "null",
                "-",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .await?;

        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut silences = Vec::new();
        let mut current_start: Option<f64> = None;
        let mut cut_id = 1;

        for line in stderr.lines() {
            if let Some(caps) = SILENCE_START_RE.captures(line) {
                if let Ok(s) = caps[1].parse::<f64>() {
                    current_start = Some(s);
                }
            }

            if let Some(caps) = SILENCE_END_RE.captures(line) {
                if let Some(start_sec) = current_start {
                    if let (Ok(end_sec), Ok(duration)) = (caps[1].parse::<f64>(), caps[2].parse::<f64>()) {
                        if duration >= min_silence_sec {
                            silences.push(CutSegment {
                                id: cut_id,
                                start_sec: ((start_sec * 1000.0).round()) / 1000.0,
                                end_sec: ((end_sec * 1000.0).round()) / 1000.0,
                                duration_sec: ((duration * 1000.0).round()) / 1000.0,
                                category: CutCategory::Technical,
                                reason: format!("Acoustic silence / dead air ({:.1}s)", duration),
                                transcript_snippet: format!(
                                    "[ACOUSTIC SILENCE {:.1}s at {}]",
                                    duration,
                                    seconds_to_timestamp(start_sec, false)
                                ),
                                approved: true,
                            });
                            cut_id += 1;
                        }
                    }
                    current_start = None;
                }
            }
        }

        Ok(silences)
    }

    /// Fast audio-only FFmpeg `silencedetect` scoped to a specific `[window_start, window_end]` source window.
    /// Returns silence segments in absolute source-media timestamps (seconds).
    pub async fn detect_acoustic_silences_in_window<P: AsRef<Path>>(
        &self,
        media_path: P,
        window_start: f64,
        window_end: f64,
        min_silence_sec: f64,
        noise_threshold_db: f64,
    ) -> Result<Vec<CutSegment>> {
        let path = media_path.as_ref();
        if !path.exists() {
            return Err(anyhow!("Media file not found: {:?}", path));
        }
        let dur = (window_end - window_start).max(0.0);
        if dur < min_silence_sec {
            return Ok(Vec::new());
        }

        let af_filter = format!(
            "silencedetect=noise={}dB:d={:.2}",
            noise_threshold_db, min_silence_sec
        );
        let ss_arg = format!("{:.3}", window_start.max(0.0));
        let t_arg = format!("{:.3}", dur);

        let mut cmd = Command::new(&self.ffmpeg_bin);
        apply_no_window(&mut cmd);
        let output = cmd
            .args([
                "-nostats",
                "-ss",
                &ss_arg,
                "-t",
                &t_arg,
                "-i",
                path.to_str().unwrap_or_default(),
                "-vn",
                "-af",
                &af_filter,
                "-f",
                "null",
                "-",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .await?;

        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut silences = Vec::new();
        let mut current_start: Option<f64> = None;
        let mut cut_id = 1;

        for line in stderr.lines() {
            if let Some(caps) = SILENCE_START_RE.captures(line) {
                if let Ok(s) = caps[1].parse::<f64>() {
                    current_start = Some(s);
                }
            }
            if let Some(caps) = SILENCE_END_RE.captures(line) {
                if let Some(rel_start) = current_start {
                    if let (Ok(rel_end), Ok(duration)) =
                        (caps[1].parse::<f64>(), caps[2].parse::<f64>())
                    {
                        if duration >= min_silence_sec {
                            let abs_start = (window_start + rel_start).clamp(window_start, window_end);
                            let abs_end = (window_start + rel_end).clamp(abs_start, window_end);
                            if abs_end - abs_start >= min_silence_sec {
                                silences.push(CutSegment {
                                    id: cut_id,
                                    start_sec: (abs_start * 1000.0).round() / 1000.0,
                                    end_sec: (abs_end * 1000.0).round() / 1000.0,
                                    duration_sec: ((abs_end - abs_start) * 1000.0).round() / 1000.0,
                                    category: CutCategory::Technical,
                                    reason: format!("Short-mode tight silence ({:.2}s)", duration),
                                    transcript_snippet: format!(
                                        "[SHORT SILENCE {:.2}s at {}]",
                                        duration,
                                        seconds_to_timestamp(abs_start, false)
                                    ),
                                    approved: true,
                                });
                                cut_id += 1;
                            }
                        }
                    }
                    current_start = None;
                }
            }
        }

        Ok(silences)
    }

    /// Scans normalized cues for vocal filler tics (um, uh, you know, etc.)
    pub fn detect_filler_words(&self, cues: &[NormalizedCue]) -> Vec<CutSegment> {
        let mut cuts = Vec::new();
        let mut cut_id = 1;

        for cue in cues {
            let mut matches = Vec::new();
            for mat in FILLER_RE.find_iter(&cue.text) {
                matches.push(mat.as_str());
            }

            if !matches.is_empty() {
                // Only mechanically cut cues that are almost exclusively vocal hesitation
                let words: Vec<&str> = cue.text.split_whitespace().collect();
                if words.len() <= 2 && cue.duration_sec <= 2.0 {
                    cuts.push(CutSegment {
                        id: cut_id,
                        start_sec: cue.start_sec,
                        end_sec: cue.end_sec,
                        duration_sec: cue.duration_sec,
                        category: CutCategory::Technical,
                        reason: format!(
                            "Standalone vocal hesitation ({})",
                            matches.join(", ")
                        ),
                        transcript_snippet: cue.text.clone(),
                        approved: true,
                    });
                    cut_id += 1;
                }
            }
        }

        cuts
    }

    /// Merges VTT text-gap cuts with acoustic waveform silences, snapping boundaries
    /// to millisecond-precise acoustic intervals where overlapping.
    pub fn reconcile_cuts(
        &self,
        vtt_cuts: &[CutSegment],
        acoustic_silences: &[CutSegment],
        tolerance_sec: f64,
    ) -> Vec<CutSegment> {
        let mut merged = Vec::new();
        let mut used_acoustic = HashSet::new();

        for v_cut in vtt_cuts {
            let mut matched_acoustic = None;

            for (idx, a_cut) in acoustic_silences.iter().enumerate() {
                if used_acoustic.contains(&idx) {
                    continue;
                }

                // Check overlap or proximity
                let overlaps = (v_cut.start_sec - a_cut.start_sec).abs() <= tolerance_sec
                    || (v_cut.end_sec - a_cut.end_sec).abs() <= tolerance_sec
                    || (a_cut.start_sec <= v_cut.start_sec && v_cut.start_sec <= a_cut.end_sec);

                if overlaps {
                    matched_acoustic = Some((idx, a_cut));
                    used_acoustic.insert(idx);
                    break;
                }
            }

            let mut final_cut = v_cut.clone();
            if let Some((_, a_cut)) = matched_acoustic {
                final_cut.start_sec = a_cut.start_sec;
                final_cut.end_sec = a_cut.end_sec;
                final_cut.duration_sec = a_cut.duration_sec;
                final_cut.reason.push_str(" (Waveform verified)");
            }
            merged.push(final_cut);
        }

        // Append any acoustic silences not captured in VTT (if >= 2.0s)
        for (idx, a_cut) in acoustic_silences.iter().enumerate() {
            if !used_acoustic.contains(&idx) && a_cut.duration_sec >= 2.0 {
                merged.push(a_cut.clone());
            }
        }

        merged.sort_by(|a, b| a.start_sec.partial_cmp(&b.start_sec).unwrap_or(std::cmp::Ordering::Equal));

        // Re-assign sequential IDs
        for (idx, cut) in merged.iter_mut().enumerate() {
            cut.id = idx + 1;
        }

        merged
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_filler_words() {
        let analyzer = AudioAnalyzer::default();
        let cues = vec![
            NormalizedCue::new(1, 10.0, 11.2, "".into(), "Um, uh".into()),
            NormalizedCue::new(2, 11.5, 13.0, "".into(), "this kind of closeness,".into()),
            NormalizedCue::new(3, 14.0, 18.0, "".into(), "Here is a very long sentence that happens to say um once.".into()),
        ];

        let cuts = analyzer.detect_filler_words(&cues);
        assert_eq!(cuts.len(), 1);
        assert_eq!(cuts[0].start_sec, 10.0);
    }

    #[test]
    fn test_reconcile_cuts() {
        let analyzer = AudioAnalyzer::default();
        let vtt_cuts = vec![CutSegment {
            id: 1,
            start_sec: 10.1,
            end_sec: 15.2,
            duration_sec: 5.1,
            category: CutCategory::Technical,
            reason: "VTT gap".into(),
            transcript_snippet: "".into(),
            approved: true,
        }];

        let acoustic_silences = vec![CutSegment {
            id: 101,
            start_sec: 10.0,
            end_sec: 15.0,
            duration_sec: 5.0,
            category: CutCategory::Technical,
            reason: "Acoustic dead air".into(),
            transcript_snippet: "".into(),
            approved: true,
        }];

        let merged = analyzer.reconcile_cuts(&vtt_cuts, &acoustic_silences, 1.0);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].start_sec, 10.0);
        assert_eq!(merged[0].end_sec, 15.0);
        assert!(merged[0].reason.contains("Waveform verified"));
    }
}
