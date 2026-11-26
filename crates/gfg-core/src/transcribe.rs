use anyhow::{anyhow, Result};
use reqwest::multipart;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::error::Error as StdError;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tempfile::tempdir;
use tokio::process::Command;

use crate::media::{apply_no_window, probe_media, resolve_ffmpeg_bin};
use crate::models::TimedWord;
use crate::timeline::format_vtt;
use crate::vtt::NormalizedCue;

const GROQ_TRANSCRIBE_URL: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
const PRIMARY_MODEL: &str = "whisper-large-v3-turbo";
const FALLBACK_MODEL: &str = "whisper-large-v3";
// Keep individual uploads small (~2.7 MB per 15-min chunk at 24 kbps mono) so uploads
// succeed reliably even on slower or flaky internet connections.
const MAX_DIRECT_UPLOAD_BYTES: u64 = 6 * 1024 * 1024;
const CHUNK_DURATION_SEC: u64 = 900; // 15 minutes (~2.7 MB at 24 kbps mono)
const MAX_TRANSPORT_RETRIES: usize = 3;

#[derive(Debug, Deserialize)]
pub struct GroqSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Deserialize)]
pub struct GroqWord {
    pub word: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Deserialize)]
pub struct GroqVerboseResponse {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub segments: Vec<GroqSegment>,
    #[serde(default)]
    pub words: Vec<GroqWord>,
}

/// Returns the companion `.words.json` path for a given `.vtt` file.
pub fn words_sidecar_path(vtt_path: &Path) -> PathBuf {
    vtt_path.with_extension("words.json")
}

/// Loads cached word-level timestamps alongside a `.vtt` file if present.
pub fn load_word_timings_for_vtt<P: AsRef<Path>>(vtt_path: P) -> Option<Vec<TimedWord>> {
    let sidecar = words_sidecar_path(vtt_path.as_ref());
    let raw = fs::read_to_string(sidecar).ok()?;
    let words: Vec<TimedWord> = serde_json::from_str(&raw).ok()?;
    if words.is_empty() {
        None
    } else {
        Some(words)
    }
}

pub struct GroqTranscriber {
    pub api_key: String,
    pub ffmpeg_bin: String,
    pub cache_dir: PathBuf,
}

fn format_error_chain(err: &dyn StdError) -> String {
    let mut parts = vec![err.to_string()];
    let mut current = err.source();
    while let Some(src) = current {
        parts.push(src.to_string());
        current = src.source();
    }
    parts.join(" -> ")
}

fn build_groq_http_client() -> Result<reqwest::Client> {
    // Use HTTP/1.1 + explicit User-Agent + TCP keepalive to avoid Cloudflare HTTP/2
    // RST_STREAM / broken-pipe resets on multipart audio uploads.
    let client = reqwest::Client::builder()
        .http1_only()
        .user_agent("gfg-video-pipeline/0.1 (Rust; Desktop)")
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(300))
        .tcp_keepalive(Duration::from_secs(30))
        .pool_max_idle_per_host(0)
        .build()?;
    Ok(client)
}

impl GroqTranscriber {
    pub fn new(api_key: String, cache_dir: Option<PathBuf>) -> Self {
        Self {
            api_key,
            ffmpeg_bin: resolve_ffmpeg_bin(),
            cache_dir: cache_dir.unwrap_or_else(|| PathBuf::from("cache/transcripts")),
        }
    }

    pub fn cache_path_for_media(&self, media_path: &Path) -> PathBuf {
        let meta = fs::metadata(media_path).ok();
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let canonical = fs::canonicalize(media_path).unwrap_or_else(|_| media_path.to_path_buf());

        let mut hasher = Sha256::new();
        hasher.update(format!("{}:{}:{}", canonical.to_string_lossy(), len, mtime).as_bytes());
        let hash = format!("{:x}", hasher.finalize());
        self.cache_dir.join(format!("tr_{}.vtt", &hash[..16]))
    }

    /// Extracts lightweight 16kHz mono 24kbps MP3 audio from the video, transcribes via
    /// Groq Whisper Large v3 Turbo (with automatic fallback to whisper-large-v3 on HTTP 429
    /// and automatic retry on transient network drops), and caches a clean WebVTT file on disk.
    pub async fn transcribe_media<P: AsRef<Path>, F>(
        &self,
        media_path: P,
        language: Option<&str>,
        force_refresh: bool,
        mut on_stage: F,
    ) -> Result<PathBuf>
    where
        F: FnMut(&str),
    {
        let path = media_path.as_ref();
        if !path.exists() {
            return Err(anyhow!("Media file not found: {:?}", path));
        }
        if self.api_key.trim().is_empty() {
            return Err(anyhow!(
                "Groq API key is not configured. Add your free key from console.groq.com in Studio Settings, or attach a .vtt transcript file."
            ));
        }

        let cache_file = self.cache_path_for_media(path);
        if !force_refresh && cache_file.exists() {
            if let Ok(meta) = fs::metadata(&cache_file) {
                if meta.len() > 20 {
                    on_stage("Using cached Groq Whisper transcript...");
                    return Ok(cache_file);
                }
            }
        }

        fs::create_dir_all(&self.cache_dir)?;
        let tmp = tempdir()?;
        let mp3_path = tmp.path().join("extracted_audio.mp3");

        on_stage("Extracting lightweight 16kHz mono audio via FFmpeg...");
        let mut extract_cmd = Command::new(&self.ffmpeg_bin);
        apply_no_window(&mut extract_cmd);
        let extract = extract_cmd
            .args([
                "-y",
                "-v",
                "error",
                "-i",
                path.to_str().unwrap_or_default(),
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-b:a",
                "24k",
                mp3_path.to_str().unwrap_or_default(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|e| anyhow!("Failed to run FFmpeg audio extraction: {}", e))?;

        if !extract.status.success() || !mp3_path.exists() {
            let stderr = String::from_utf8_lossy(&extract.stderr);
            return Err(anyhow!("FFmpeg audio extraction failed: {}", stderr));
        }

        let mp3_size = fs::metadata(&mp3_path)?.len();
        let client = build_groq_http_client()?;
        let mut all_cues: Vec<NormalizedCue> = Vec::new();
        let mut all_words: Vec<TimedWord> = Vec::new();

        if mp3_size <= MAX_DIRECT_UPLOAD_BYTES {
            let mb = mp3_size as f64 / (1024.0 * 1024.0);
            on_stage(&format!(
                "Uploading {:.1} MB audio to Groq Whisper Large v3 Turbo...",
                mb
            ));
            let resp = self
                .transcribe_chunk_with_fallback(&client, &mp3_path, language, &mut on_stage)
                .await?;
            append_segments_as_cues(&mut all_cues, &resp.segments, 0.0);
            append_words_with_offset(&mut all_words, &resp.words, 0.0);
        } else {
            on_stage("Splitting audio into fast ~2.7 MB chunks for reliable upload...");
            let chunk_pattern = tmp.path().join("chunk_%03d.mp3");
            let mut split_cmd = Command::new(&self.ffmpeg_bin);
            apply_no_window(&mut split_cmd);
            let split = split_cmd
                .args([
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    mp3_path.to_str().unwrap_or_default(),
                    "-f",
                    "segment",
                    "-segment_time",
                    &CHUNK_DURATION_SEC.to_string(),
                    "-c",
                    "copy",
                    chunk_pattern.to_str().unwrap_or_default(),
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()
                .await?;

            if !split.status.success() {
                let stderr = String::from_utf8_lossy(&split.stderr);
                return Err(anyhow!("FFmpeg audio chunking failed: {}", stderr));
            }

            let mut chunks: Vec<PathBuf> = fs::read_dir(tmp.path())?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("chunk_") && n.ends_with(".mp3"))
                        .unwrap_or(false)
                })
                .collect();
            chunks.sort();

            let total_chunks = chunks.len();
            let mut offset_sec = 0.0;

            for (idx, chunk_path) in chunks.iter().enumerate() {
                let mb = fs::metadata(chunk_path).map(|m| m.len()).unwrap_or(0) as f64
                    / (1024.0 * 1024.0);
                let msg = format!(
                    "Transcribing chunk {}/{} ({:.1} MB) via Groq Whisper...",
                    idx + 1,
                    total_chunks,
                    mb
                );
                on_stage(&msg);

                let resp = self
                    .transcribe_chunk_with_fallback(&client, chunk_path, language, &mut on_stage)
                    .await?;
                append_segments_as_cues(&mut all_cues, &resp.segments, offset_sec);
                append_words_with_offset(&mut all_words, &resp.words, offset_sec);

                let chunk_dur = probe_media(chunk_path)
                    .await
                    .map(|m| m.duration_sec)
                    .unwrap_or(CHUNK_DURATION_SEC as f64);
                offset_sec += chunk_dur;
            }
        }

        if all_cues.is_empty() {
            return Err(anyhow!(
                "Groq Whisper returned an empty transcript (no speech segments detected)."
            ));
        }

        let vtt_content = format_vtt(&all_cues);
        fs::write(&cache_file, vtt_content)?;
        if !all_words.is_empty() {
            let sidecar = words_sidecar_path(&cache_file);
            if let Ok(json) = serde_json::to_string(&all_words) {
                let _ = fs::write(sidecar, json);
            }
        }
        on_stage("Transcript cached as WebVTT (with word-level timings).");
        Ok(cache_file)
    }

    async fn transcribe_chunk_with_fallback<F>(
        &self,
        client: &reqwest::Client,
        audio_path: &Path,
        language: Option<&str>,
        on_stage: &mut F,
    ) -> Result<GroqVerboseResponse>
    where
        F: FnMut(&str),
    {
        match self
            .send_with_retries(client, audio_path, PRIMARY_MODEL, language, on_stage)
            .await
        {
            Ok(resp) => Ok(resp),
            Err(GroqCallError::RateLimited(msg)) => {
                on_stage("Turbo quota hit (429) — falling back automatically to whisper-large-v3...");
                eprintln!(
                    "[GROQ TRANSCRIBE] Rate limit on {}: {}. Retrying with {}.",
                    PRIMARY_MODEL, msg, FALLBACK_MODEL
                );
                self.send_with_retries(client, audio_path, FALLBACK_MODEL, language, on_stage)
                    .await
                    .map_err(|e| anyhow!("{}", e))
            }
            Err(e) => Err(anyhow!("{}", e)),
        }
    }

    async fn send_with_retries<F>(
        &self,
        client: &reqwest::Client,
        audio_path: &Path,
        model: &str,
        language: Option<&str>,
        on_stage: &mut F,
    ) -> std::result::Result<GroqVerboseResponse, GroqCallError>
    where
        F: FnMut(&str),
    {
        let mut last_err: Option<GroqCallError> = None;
        for attempt in 1..=MAX_TRANSPORT_RETRIES {
            match self
                .send_groq_request(client, audio_path, model, language)
                .await
            {
                Ok(resp) => return Ok(resp),
                Err(GroqCallError::RateLimited(msg)) => return Err(GroqCallError::RateLimited(msg)),
                Err(GroqCallError::Transient(msg)) => {
                    eprintln!(
                        "[GROQ TRANSCRIBE] Attempt {}/{} failed ({}): {}",
                        attempt, MAX_TRANSPORT_RETRIES, model, msg
                    );
                    last_err = Some(GroqCallError::Transient(msg));
                    if attempt < MAX_TRANSPORT_RETRIES {
                        on_stage(&format!(
                            "Network hiccup — retrying Groq upload ({}/{})...",
                            attempt + 1,
                            MAX_TRANSPORT_RETRIES
                        ));
                        tokio::time::sleep(Duration::from_secs((attempt * 2) as u64)).await;
                    }
                }
                Err(other) => return Err(other),
            }
        }
        Err(last_err.unwrap_or_else(|| GroqCallError::Other("Groq request failed".to_string())))
    }

    async fn send_groq_request(
        &self,
        client: &reqwest::Client,
        audio_path: &Path,
        model: &str,
        language: Option<&str>,
    ) -> std::result::Result<GroqVerboseResponse, GroqCallError> {
        let bytes = fs::read(audio_path)
            .map_err(|e| GroqCallError::Other(format!("Failed to read audio chunk: {}", e)))?;
        let filename = audio_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("audio.mp3")
            .to_string();

        let file_part = multipart::Part::bytes(bytes)
            .file_name(filename)
            .mime_str("audio/mpeg")
            .map_err(|e| GroqCallError::Other(e.to_string()))?;

        let mut form = multipart::Form::new()
            .part("file", file_part)
            .text("model", model.to_string())
            .text("temperature", "0")
            .text("response_format", "verbose_json")
            .text("timestamp_granularities[]", "segment")
            .text("timestamp_granularities[]", "word");

        if let Some(lang) = language {
            if !lang.trim().is_empty() {
                form = form.text("language", lang.trim().to_string());
            }
        }

        let response = client
            .post(GROQ_TRANSCRIBE_URL)
            .bearer_auth(self.api_key.trim())
            .multipart(form)
            .send()
            .await
            .map_err(|e| {
                GroqCallError::Transient(format!(
                    "Groq HTTP request failed: {}",
                    format_error_chain(&e)
                ))
            })?;

        let status = response.status();
        let body = response.text().await.map_err(|e| {
            GroqCallError::Transient(format!(
                "Failed to read Groq response: {}",
                format_error_chain(&e)
            ))
        })?;

        if status.as_u16() == 429 {
            return Err(GroqCallError::RateLimited(body));
        }
        if status.is_server_error() {
            return Err(GroqCallError::Transient(format!(
                "Groq server error ({}): {}",
                status, body
            )));
        }
        if !status.is_success() {
            return Err(GroqCallError::Other(format!(
                "Groq API error ({}): {}",
                status, body
            )));
        }

        serde_json::from_str::<GroqVerboseResponse>(&body).map_err(|e| {
            GroqCallError::Other(format!(
                "Failed to parse Groq verbose_json response: {} — raw: {}",
                e,
                &body[..body.len().min(300)]
            ))
        })
    }
}

#[derive(Debug)]
enum GroqCallError {
    RateLimited(String),
    Transient(String),
    Other(String),
}

impl std::fmt::Display for GroqCallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GroqCallError::RateLimited(s) => write!(f, "Groq rate limit exceeded (429): {}", s),
            GroqCallError::Transient(s) => write!(f, "{}", s),
            GroqCallError::Other(s) => write!(f, "{}", s),
        }
    }
}

/// Converts Groq verbose_json segments into NormalizedCues with an optional time offset.
pub fn append_segments_as_cues(
    out: &mut Vec<NormalizedCue>,
    segments: &[GroqSegment],
    offset_sec: f64,
) {
    for seg in segments {
        let text = seg.text.trim();
        if text.is_empty() {
            continue;
        }
        let start = ((seg.start + offset_sec).max(0.0) * 1000.0).round() / 1000.0;
        let end = ((seg.end + offset_sec).max(start + 0.05) * 1000.0).round() / 1000.0;
        let dur = ((end - start) * 1000.0).round() / 1000.0;
        out.push(NormalizedCue {
            index: out.len() + 1,
            start_sec: start,
            end_sec: end,
            duration_sec: dur,
            speaker: String::new(),
            text: text.to_string(),
        });
    }
}

/// Converts Groq word-level timestamps into TimedWords with an optional chunk time offset.
pub fn append_words_with_offset(out: &mut Vec<TimedWord>, words: &[GroqWord], offset_sec: f64) {
    for w in words {
        let txt = w.word.trim();
        if txt.is_empty() {
            continue;
        }
        let start = ((w.start + offset_sec).max(0.0) * 1000.0).round() / 1000.0;
        let end = ((w.end + offset_sec).max(start + 0.02) * 1000.0).round() / 1000.0;
        out.push(TimedWord {
            word: txt.to_string(),
            start_sec: start,
            end_sec: end,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_groq_verbose_json_and_stitch_offset() {
        let json = r#"{
            "text": "Hello everyone. Welcome back.",
            "segments": [
                {"id": 0, "start": 0.12, "end": 2.45, "text": " Hello everyone. "},
                {"id": 1, "start": 3.00, "end": 5.20, "text": "Welcome back."}
            ]
        }"#;
        let parsed: GroqVerboseResponse = serde_json::from_str(json).unwrap();
        let mut cues = Vec::new();
        append_segments_as_cues(&mut cues, &parsed.segments, 0.0);
        append_segments_as_cues(&mut cues, &parsed.segments, 120.0);

        assert_eq!(cues.len(), 4);
        assert_eq!(cues[0].text, "Hello everyone.");
        assert_eq!(cues[0].start_sec, 0.12);
        assert_eq!(cues[2].start_sec, 120.12);
        assert_eq!(cues[3].end_sec, 125.2);

        let vtt = format_vtt(&cues);
        assert!(vtt.starts_with("WEBVTT"));
        assert!(vtt.contains("00:02:00.120 --> 00:02:02.450"));
    }

    #[test]
    fn test_build_groq_http_client() {
        assert!(build_groq_http_client().is_ok());
    }
}
