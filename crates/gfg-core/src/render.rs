use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::media::{apply_no_window, resolve_ffmpeg_bin};
use crate::models::{CutSegment, SpeakerIntro};
use crate::timeline::{calculate_keep_ranges, map_source_time_to_timeline};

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
                format!("ass='{}'", escaped)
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
}
