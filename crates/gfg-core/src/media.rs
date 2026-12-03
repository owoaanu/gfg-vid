use anyhow::{anyhow, Result};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

static BUNDLED_RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Registers the Tauri app's bundled resource directory on startup so bundled
/// `ffmpeg` / `ffprobe` executables are found on Windows, Linux `.deb`, and `.AppImage`.
pub fn set_bundled_resource_dir(dir: PathBuf) {
    let _ = BUNDLED_RESOURCE_DIR.set(dir);
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaInfo {
    pub duration_sec: f64,
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub audio_sample_rate: u32,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            duration_sec: 0.0,
            fps: 30.0,
            width: 1920,
            height: 1080,
            has_audio: true,
            audio_sample_rate: 48000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveformData {
    pub bins_per_sec: f64,
    pub duration_sec: f64,
    pub peaks: Vec<f32>,
}

/// Parses FFprobe rational frame rate strings like "30000/1001", "25/1", or "30".
pub fn parse_rational_fps(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "0/0" {
        return None;
    }
    if let Some((num_s, den_s)) = trimmed.split_once('/') {
        let num: f64 = num_s.parse().ok()?;
        let den: f64 = den_s.parse().ok()?;
        if den > 0.0 && num > 0.0 {
            let fps = num / den;
            if fps.is_finite() && fps > 1.0 && fps <= 240.0 {
                return Some((fps * 1000.0).round() / 1000.0);
            }
        }
        None
    } else {
        let fps: f64 = trimmed.parse().ok()?;
        if fps.is_finite() && fps > 1.0 && fps <= 240.0 {
            Some((fps * 1000.0).round() / 1000.0)
        } else {
            None
        }
    }
}

/// Prevents flashing console windows on Windows when spawning background FFmpeg/FFprobe processes.
#[allow(unused_variables)]
pub fn apply_no_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Resolves an external binary (`ffmpeg` or `ffprobe`), preferring a bundled executable
/// inside Tauri's resource directory or beside the application binary before falling
/// back to system PATH.
pub fn resolve_binary(name: &str) -> String {
    let exe_name = if cfg!(target_os = "windows") && !name.ends_with(".exe") {
        format!("{}.exe", name)
    } else {
        name.to_string()
    };

    // 1. Tauri runtime resource_dir (works across Windows NSIS/MSI, Linux .deb, and .AppImage)
    if let Some(res_dir) = BUNDLED_RESOURCE_DIR.get() {
        let res_candidates = [
            res_dir.join("resources").join("bin").join(&exe_name),
            res_dir.join("bin").join(&exe_name),
            res_dir.join(&exe_name),
        ];
        for cand in res_candidates {
            if cand.is_file() {
                return cand.to_string_lossy().to_string();
            }
        }
    }

    // 2. Locations relative to the running binary (Windows install dir, Linux /usr/bin + /usr/lib, AppImage)
    if let Ok(curr_exe) = std::env::current_exe() {
        if let Some(dir) = curr_exe.parent() {
            let candidates = [
                dir.join(&exe_name),
                dir.join("bin").join(&exe_name),
                dir.join("resources").join("bin").join(&exe_name),
                dir.join("..").join("resources").join("bin").join(&exe_name),
                dir.join("..")
                    .join("lib")
                    .join("GFG Video Pipeline Studio")
                    .join("resources")
                    .join("bin")
                    .join(&exe_name),
                dir.join("..")
                    .join("lib")
                    .join("gfg-video-pipeline")
                    .join("resources")
                    .join("bin")
                    .join(&exe_name),
            ];
            for cand in candidates {
                if cand.is_file() {
                    return cand.to_string_lossy().to_string();
                }
            }
        }
    }

    // 3. Local dev workspace resources/bin/
    let dev_cand = PathBuf::from("crates/gfg-desktop/resources/bin").join(&exe_name);
    if dev_cand.is_file() {
        return dev_cand.to_string_lossy().to_string();
    }

    exe_name
}

pub fn resolve_ffmpeg_bin() -> String {
    resolve_binary("ffmpeg")
}

pub fn resolve_ffprobe_bin() -> String {
    resolve_binary("ffprobe")
}

/// Probes media metadata (true duration, FPS, resolution, audio sample rate) using ffprobe.
pub async fn probe_media<P: AsRef<Path>>(path: P) -> Result<MediaInfo> {
    let bin = resolve_ffprobe_bin();
    probe_media_with_bin(path, &bin).await
}

pub async fn probe_media_with_bin<P: AsRef<Path>>(path: P, ffprobe_bin: &str) -> Result<MediaInfo> {
    let media_path = path.as_ref();
    if !media_path.exists() {
        return Err(anyhow!("Media file not found: {:?}", media_path));
    }

    let mut cmd = Command::new(ffprobe_bin);
    apply_no_window(&mut cmd);
    let output = cmd
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            media_path.to_str().unwrap_or_default(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| anyhow!("Failed to execute ffprobe: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("ffprobe exited with error: {}", stderr));
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let mut info = MediaInfo::default();
    info.has_audio = false;

    if let Some(dur_str) = json["format"]["duration"].as_str() {
        if let Ok(d) = dur_str.parse::<f64>() {
            if d.is_finite() && d > 0.0 {
                info.duration_sec = (d * 1000.0).round() / 1000.0;
            }
        }
    }

    if let Some(streams) = json["streams"].as_array() {
        for stream in streams {
            let codec_type = stream["codec_type"].as_str().unwrap_or("");
            if codec_type == "video" {
                if let Some(w) = stream["width"].as_u64() {
                    if w > 0 {
                        info.width = w as u32;
                    }
                }
                if let Some(h) = stream["height"].as_u64() {
                    if h > 0 {
                        info.height = h as u32;
                    }
                }
                let fps_opt = stream["avg_frame_rate"]
                    .as_str()
                    .and_then(parse_rational_fps)
                    .or_else(|| stream["r_frame_rate"].as_str().and_then(parse_rational_fps));
                if let Some(fps) = fps_opt {
                    info.fps = fps;
                }
                if info.duration_sec <= 0.0 {
                    if let Some(d_str) = stream["duration"].as_str() {
                        if let Ok(d) = d_str.parse::<f64>() {
                            if d.is_finite() && d > 0.0 {
                                info.duration_sec = (d * 1000.0).round() / 1000.0;
                            }
                        }
                    }
                }
            } else if codec_type == "audio" {
                info.has_audio = true;
                if let Some(sr_str) = stream["sample_rate"].as_str() {
                    if let Ok(sr) = sr_str.parse::<u32>() {
                        if sr > 0 {
                            info.audio_sample_rate = sr;
                        }
                    }
                }
            }
        }
    }

    Ok(info)
}

/// Downsamples raw mono f32 PCM samples into normalized [0.0, 1.0] peak bins.
pub fn compute_peaks_from_samples(samples: &[f32], samples_per_bin: usize) -> Vec<f32> {
    if samples.is_empty() || samples_per_bin == 0 {
        return Vec::new();
    }

    let mut raw_peaks = Vec::with_capacity(samples.len().div_ceil(samples_per_bin));
    let mut max_global: f32 = 0.0;

    for chunk in samples.chunks(samples_per_bin) {
        let mut peak: f32 = 0.0;
        for &s in chunk {
            let a = s.abs();
            if a.is_finite() && a > peak {
                peak = a;
            }
        }
        if peak > max_global {
            max_global = peak;
        }
        raw_peaks.push(peak);
    }

    if max_global > 1e-6 {
        for p in &mut raw_peaks {
            *p = ((*p / max_global).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
        }
    }

    raw_peaks
}

fn waveform_cache_path(media_path: &Path, bins_per_sec: f64, cache_dir: &Path) -> PathBuf {
    let meta = fs::metadata(media_path).ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let canonical = fs::canonicalize(media_path).unwrap_or_else(|_| media_path.to_path_buf());

    let mut hasher = Sha256::new();
    hasher.update(
        format!(
            "{}:{}:{}:{:.2}",
            canonical.to_string_lossy(),
            len,
            mtime,
            bins_per_sec
        )
        .as_bytes(),
    );
    let hash = format!("{:x}", hasher.finalize());
    cache_dir.join(format!("wf_{}.json", &hash[..16]))
}

/// Extracts a normalized audio waveform peak array using streaming FFmpeg PCM output.
/// Uses a disk cache to make repeat loads instantaneous.
pub async fn extract_waveform_peaks<P: AsRef<Path>>(
    media_path: P,
    bins_per_sec: f64,
    cache_dir: Option<&Path>,
) -> Result<WaveformData> {
    let bin = resolve_ffmpeg_bin();
    extract_waveform_peaks_with_bin(media_path, bins_per_sec, cache_dir, &bin).await
}

pub async fn extract_waveform_peaks_with_bin<P: AsRef<Path>>(
    media_path: P,
    bins_per_sec: f64,
    cache_dir: Option<&Path>,
    ffmpeg_bin: &str,
) -> Result<WaveformData> {
    let path = media_path.as_ref();
    if !path.exists() {
        return Err(anyhow!("Media file not found: {:?}", path));
    }

    let safe_bps = bins_per_sec.clamp(1.0, 100.0);
    let default_cache = crate::paths::waveforms_cache_dir();
    let cache_root = cache_dir.unwrap_or(&default_cache);
    let cache_file = waveform_cache_path(path, safe_bps, cache_root);

    if cache_file.exists() {
        if let Ok(raw) = fs::read_to_string(&cache_file) {
            if let Ok(cached) = serde_json::from_str::<WaveformData>(&raw) {
                return Ok(cached);
            }
        }
    }

    // 4000 Hz mono float32 PCM is very fast to decode and accurate for visual waveform peaks
    let sample_rate: u32 = 4000;
    let samples_per_bin = ((sample_rate as f64) / safe_bps).round().max(1.0) as usize;

    let mut cmd = Command::new(ffmpeg_bin);
    apply_no_window(&mut cmd);
    let mut child = cmd
        .args([
            "-v",
            "error",
            "-i",
            path.to_str().unwrap_or_default(),
            "-vn",
            "-ac",
            "1",
            "-ar",
            &sample_rate.to_string(),
            "-f",
            "f32le",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| anyhow!("Failed to spawn ffmpeg for waveform: {}", e))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("Failed to capture ffmpeg stdout"))?;

    let mut peaks: Vec<f32> = Vec::new();
    let mut max_global: f32 = 0.0;
    let mut bin_peak: f32 = 0.0;
    let mut bin_count: usize = 0;
    let mut total_samples: u64 = 0;

    let mut buf = vec![0u8; 64 * 1024];
    let mut leftover = Vec::<u8>::with_capacity(4);

    loop {
        let n = stdout.read(&mut buf).await?;
        if n == 0 {
            break;
        }

        let mut offset = 0usize;
        if !leftover.is_empty() {
            let need = 4 - leftover.len();
            if n < need {
                leftover.extend_from_slice(&buf[..n]);
                continue;
            }
            leftover.extend_from_slice(&buf[..need]);
            let sample = f32::from_le_bytes([leftover[0], leftover[1], leftover[2], leftover[3]]);
            let a = sample.abs();
            if a.is_finite() && a > bin_peak {
                bin_peak = a;
            }
            bin_count += 1;
            total_samples += 1;
            if bin_count >= samples_per_bin {
                if bin_peak > max_global {
                    max_global = bin_peak;
                }
                peaks.push(bin_peak);
                bin_peak = 0.0;
                bin_count = 0;
            }
            leftover.clear();
            offset = need;
        }

        let aligned_end = offset + ((n - offset) / 4) * 4;
        for chunk in buf[offset..aligned_end].chunks_exact(4) {
            let sample = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let a = sample.abs();
            if a.is_finite() && a > bin_peak {
                bin_peak = a;
            }
            bin_count += 1;
            total_samples += 1;
            if bin_count >= samples_per_bin {
                if bin_peak > max_global {
                    max_global = bin_peak;
                }
                peaks.push(bin_peak);
                bin_peak = 0.0;
                bin_count = 0;
            }
        }

        if aligned_end < n {
            leftover.extend_from_slice(&buf[aligned_end..n]);
        }
    }

    if bin_count > 0 {
        if bin_peak > max_global {
            max_global = bin_peak;
        }
        peaks.push(bin_peak);
    }

    let status = child.wait().await?;
    if !status.success() && peaks.is_empty() {
        return Err(anyhow!("ffmpeg waveform extraction failed"));
    }

    if max_global > 1e-6 {
        for p in &mut peaks {
            *p = ((*p / max_global).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
        }
    }

    let duration_sec = (total_samples as f64) / (sample_rate as f64);
    let data = WaveformData {
        bins_per_sec: safe_bps,
        duration_sec: (duration_sec * 1000.0).round() / 1000.0,
        peaks,
    };

    if fs::create_dir_all(cache_root).is_ok() {
        if let Ok(json) = serde_json::to_string(&data) {
            let _ = fs::write(&cache_file, json);
        }
    }

    Ok(data)
}

/// Extracts a single JPEG preview frame from a video at `timestamp_sec` and returns it
/// as a `data:image/jpeg;base64,...` data URI for interactive cropping and live card previews.
pub async fn extract_preview_frame_data_url<P: AsRef<Path>>(
    media_path: P,
    timestamp_sec: f64,
) -> Result<String> {
    let path = media_path.as_ref();
    if !path.exists() {
        return Err(anyhow!("Media file not found: {:?}", path));
    }

    let ts = timestamp_sec.max(0.0);
    let mut cmd = Command::new(resolve_ffmpeg_bin());
    apply_no_window(&mut cmd);
    let output = cmd
        .args([
            "-v",
            "error",
            "-ss",
            &format!("{:.3}", ts),
            "-i",
            path.to_str().unwrap_or_default(),
            "-vframes",
            "1",
            "-vf",
            "scale=960:-2",
            "-q:v",
            "3",
            "-f",
            "image2pipe",
            "-vcodec",
            "mjpeg",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| anyhow!("Failed to run FFmpeg frame extraction: {}", e))?;

    if !output.status.success() || output.stdout.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("FFmpeg frame extraction failed: {}", stderr));
    }

    let b64 = base64::engine::general_purpose::STANDARD.encode(&output.stdout);
    Ok(format!("data:image/jpeg;base64,{}", b64))
}

/// Reads an image file (PNG, JPG, WebP, SVG) from disk as a `data:<mime>;base64,...` URI.
pub fn read_image_file_as_data_url<P: AsRef<Path>>(path: P) -> Result<String> {
    let p = path.as_ref();
    if !p.exists() {
        return Err(anyhow!("Image file not found: {:?}", p));
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    let bytes = fs::read(p)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{};base64,{}", mime, b64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_rational_fps() {
        assert_eq!(parse_rational_fps("30000/1001"), Some(29.97));
        assert_eq!(parse_rational_fps("25/1"), Some(25.0));
        assert_eq!(parse_rational_fps("60"), Some(60.0));
        assert_eq!(parse_rational_fps("0/0"), None);
        assert_eq!(parse_rational_fps("invalid"), None);
    }

    #[test]
    fn test_compute_peaks_from_samples() {
        let samples = vec![0.0, 0.25, -0.5, 0.1, 0.0, 0.0, 1.0, -0.2];
        let peaks = compute_peaks_from_samples(&samples, 4);
        assert_eq!(peaks, vec![0.5, 1.0]);
    }
}
