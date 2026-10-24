use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

use crate::models::{CutSegment, SpeakerIntro};
use crate::timeline::{calculate_keep_ranges, map_source_time_to_timeline};

pub struct FFmpegRenderer {
    pub ffmpeg_bin: String,
}

impl Default for FFmpegRenderer {
    fn default() -> Self {
        Self {
            ffmpeg_bin: "ffmpeg".to_string(),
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
                    if let Some(timeline_t) = map_source_time_to_timeline(speaker.timestamp_sec, &active_keeps) {
                        let input_idx = inputs.len() / 2;
                        inputs.push("-i".to_string());
                        inputs.push(p.to_string_lossy().to_string());
                        lt_inputs_map.push((input_idx, timeline_t, timeline_t + speaker.duration_sec));
                    }
                }
            }
        }

        let mut filter_parts: Vec<String> = Vec::new();
        let n_segments = active_keeps.len();
        let fade_sec = (crossfade_ms / 1000.0).max(0.005);

        for (i, &(k_start, k_end)) in active_keeps.iter().enumerate() {
            filter_parts.push(format!(
                "[0:v]trim=start={}:end={},setpts=PTS-STARTPTS[v{}];",
                k_start, k_end, i
            ));
            let seg_dur = k_end - k_start;
            let out_fade_st = (seg_dur - fade_sec).max(0.0);
            filter_parts.push(format!(
                "[0:a]atrim=start={}:end={},asetpts=PTS-STARTPTS,afade=t=in:st=0:d={},afade=t=out:st={:.3}:d={}[a{}];",
                k_start, k_end, fade_sec, out_fade_st, fade_sec, i
            ));
        }

        let concat_inputs: String = (0..n_segments).map(|i| format!("[v{}][a{}]", i, i)).collect();
        if lt_inputs_map.is_empty() {
            filter_parts.push(format!("{concat_inputs}concat=n={n_segments}:v=1:a=1[v_cat][a_cat]"));
        } else {
            filter_parts.push(format!("{concat_inputs}concat=n={n_segments}:v=1:a=1[v_cat][a_cat];"));
        }

        let mut current_v = "[v_cat]".to_string();
        for (lt_idx, (inp_idx, t_start, t_end)) in lt_inputs_map.iter().enumerate() {
            let next_v = format!("[v_lt_{}]", lt_idx);
            let semi = if lt_idx == lt_inputs_map.len() - 1 { "" } else { ";" };
            filter_parts.push(format!(
                "{}[{}:v]overlay=0:0:enable=between(t\\,{:.2}\\,{:.2}){}{}",
                current_v, inp_idx, t_start, t_end, next_v, semi
            ));
            current_v = next_v;
        }

        let filter_complex = filter_parts.join("");
        let preset = if quality == "draft" { "ultrafast" } else { "medium" };
        let crf = if quality == "draft" { "23" } else { "19" };

        let mut cmd = Command::new(&self.ffmpeg_bin);
        cmd.arg("-y");
        for inp in inputs {
            cmd.arg(inp);
        }
        cmd.args([
            "-filter_complex",
            &filter_complex,
            "-map",
            &current_v,
            "-map",
            "[a_cat]",
            "-c:v",
            "libx264",
            "-preset",
            preset,
            "-crf",
            crf,
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            out_file.to_str().unwrap_or_default(),
        ]);

        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let res = cmd.output().await?;
        if !res.status.success() {
            let err = String::from_utf8_lossy(&res.stderr);
            let tail = if err.len() > 800 {
                &err[err.len() - 800..]
            } else {
                &err
            };
            return Err(anyhow!("FFmpeg rendering failed:\n{}", tail));
        }

        Ok(out_file)
    }
}
