use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;

use crate::models::{
    CutCategory, CutSegment, EditorialAnalysis, SpeakerIntro, YouTubeChapter,
};
use crate::vtt::{parse_timestamp_to_seconds, seconds_to_timestamp};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiCutItem {
    pub start: String,
    pub end: String,
    pub category: String,
    pub reason: String,
    #[serde(default)]
    pub context_snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiChapterItem {
    pub timecode: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiSpeakerItem {
    pub name: String,
    #[serde(default)]
    pub title: String,
    pub intro_timecode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiEditorialResponse {
    pub summary: String,
    pub cuts: Vec<GeminiCutItem>,
    pub chapters: Vec<GeminiChapterItem>,
    #[serde(default)]
    pub speakers: Vec<GeminiSpeakerItem>,
}

pub struct GeminiAnalyzer {
    pub api_key: Option<String>,
    pub model_name: String,
    pub cache_dir: PathBuf,
}

impl Default for GeminiAnalyzer {
    fn default() -> Self {
        let api_key = std::env::var("GEMINI_API_KEY").ok();
        let model_name = std::env::var("GEMINI_MODEL")
            .unwrap_or_else(|_| "gemini-2.5-flash".to_string());
        Self {
            api_key,
            model_name,
            cache_dir: PathBuf::from("cache/episodes"),
        }
    }
}

impl GeminiAnalyzer {
    pub fn new(api_key: Option<String>, model_name: Option<String>, cache_dir: Option<PathBuf>) -> Self {
        let key = api_key.or_else(|| std::env::var("GEMINI_API_KEY").ok());
        let model = model_name
            .or_else(|| std::env::var("GEMINI_MODEL").ok())
            .unwrap_or_else(|| "gemini-2.5-flash".to_string());
        let dir = cache_dir.unwrap_or_else(|| PathBuf::from("cache/episodes"));
        Self {
            api_key: key,
            model_name: model,
            cache_dir: dir,
        }
    }

    pub fn get_cache_path(&self, episode_id: usize) -> PathBuf {
        self.cache_dir.join(format!("ep_{:02}_analysis.json", episode_id))
    }

    pub async fn analyze_transcript(
        &self,
        episode_id: usize,
        formatted_transcript: &str,
        series_title: &str,
        episode_title: &str,
        editorial_mode: &str,
        mechanical_cuts: Option<&[CutSegment]>,
        force_refresh: bool,
    ) -> Result<EditorialAnalysis> {
        let cache_path = self.get_cache_path(episode_id);

        let mut hasher = Sha256::new();
        hasher.update(format!("{}_{}", formatted_transcript, editorial_mode).as_bytes());
        let current_hash = format!("{:x}", hasher.finalize());

        // Check cache
        if cache_path.exists() && !force_refresh {
            if let Ok(content) = fs::read_to_string(&cache_path) {
                if let Ok(cached_json) = serde_json::from_str::<Value>(&content) {
                    if cached_json["transcript_hash"].as_str() == Some(&current_hash) {
                        if let Ok(analysis) = serde_json::from_value::<EditorialAnalysis>(
                            cached_json["analysis"].clone(),
                        ) {
                            return Ok(analysis);
                        }
                    }
                }
            }
        }

        let key = self
            .api_key
            .as_deref()
            .ok_or_else(|| anyhow!("GEMINI_API_KEY is not set in environment or configuration."))?;

        let aggressive_instructions = if editorial_mode == "descript_aggressive" {
            r#"
   - AGGRESSIVE DESCRIPT-STYLE PRUNING:
     * Be exceptionally thorough and tight. Identify all filler hesitations, 'um', 'uh', 'you know', 'now let me see'.
     * Trim rhetorical restarts where the speaker restarts a sentence or stumbles over words.
     * Trim dead air, slide navigation delays, and conversational pauses where the speaker searches for words.
     * Cut administrative invites (e.g. asking people to snap slides, checking chat, waiting for lobby attendees).
     * Aim to make the presentation punchy, broadcast-ready, and fast-paced like an edited YouTube masterclass.
            "#
        } else {
            ""
        };

        let prompt = format!(
            r#"You are a principal video editor and broadcast producer preparing an enterprise-grade YouTube episode.
Series: "{series_title}"
Episode: "{episode_title}"
Editing Style: {}

Analyze the following timestamped Google Meet transcript with high editorial precision.

Your objectives:
1. Identify all segments that should be CUT out of the final video:
   - TECHNICAL cuts:
     * Dead air and prolonged silence gaps (> 1.5 seconds).
     * Audio glitches, speaker being muted, stutters, throat-clearing, or false starts.
     * Screen sharing fumbles (e.g. "Can you see my screen?", "Wait, wrong window").
   - SEMANTIC cuts:
     * Tangents completely off-topic from the core webinar subject.
     * Repetitive circular explanations, verbal padding, or filler phrases.
     * Administrative pre-webinar small talk.
{aggressive_instructions}

2. Generate YouTube Chapters:
   - Provide clean, engaging chapter markers covering key conceptual shifts.
   - The first chapter MUST start at 00:00:00.

3. Detect Speaker Introductions:
   - Identify when the primary presenter and any co-hosts/guests introduce themselves or begin speaking.
   - Note the timestamp for scheduling their lower-third graphic.

4. Provide an executive summary of the episode content.

Format your response strictly as a JSON object matching this schema:
{{
  "summary": "Executive summary...",
  "cuts": [
    {{
      "start": "00:01:23.456",
      "end": "00:01:30.000",
      "category": "TECHNICAL or SEMANTIC",
      "reason": "Clear explanation",
      "context_snippet": "Quote..."
    }}
  ],
  "chapters": [
    {{ "timecode": "00:00:00", "title": "Introduction" }}
  ],
  "speakers": [
    {{ "name": "Speaker Name", "title": "Role/Title", "intro_timecode": "00:00:15" }}
  ]
}}

Transcript:
{formatted_transcript}
"#,
            editorial_mode.to_uppercase()
        );

        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
            self.model_name, key
        );

        let req_body = serde_json::json!({
            "contents": [
                {
                    "parts": [{ "text": prompt }]
                }
            ],
            "generationConfig": {
                "responseMimeType": "application/json",
                "temperature": 0.2
            }
        });

        let client = reqwest::Client::new();
        let res = client.post(&url).json(&req_body).send().await?;

        if !res.status().is_success() {
            let err_text = res.text().await.unwrap_or_default();
            return Err(anyhow!("Gemini API error ({}): {}", err_text, err_text));
        }

        let resp_json: Value = res.json().await?;
        let text_content = resp_json["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .ok_or_else(|| anyhow!("Missing text in Gemini response"))?;

        let raw_parsed: GeminiEditorialResponse = serde_json::from_str(text_content)?;

        // Map cuts
        let mut cuts: Vec<CutSegment> = Vec::new();
        for (idx, c) in raw_parsed.cuts.into_iter().enumerate() {
            if let (Ok(start_sec), Ok(end_sec)) = (
                parse_timestamp_to_seconds(&c.start),
                parse_timestamp_to_seconds(&c.end),
            ) {
                let duration_sec = ((end_sec - start_sec).max(0.0) * 1000.0).round() / 1000.0;
                let category = if c.category.to_uppercase() == "TECHNICAL" {
                    CutCategory::Technical
                } else {
                    CutCategory::Semantic
                };

                cuts.push(CutSegment {
                    id: idx + 1,
                    start_sec,
                    end_sec,
                    duration_sec,
                    category,
                    reason: c.reason,
                    transcript_snippet: c.context_snippet,
                    approved: true,
                });
            }
        }

        // Merge mechanical cuts
        if let Some(mechs) = mechanical_cuts {
            for m in mechs {
                let is_covered = cuts.iter().any(|c| {
                    (c.start_sec <= m.start_sec && c.end_sec >= m.end_sec)
                        || ((c.start_sec - m.start_sec).abs() < 1.0
                            && (c.end_sec - m.end_sec).abs() < 1.0)
                });
                if !is_covered {
                    cuts.push(m.clone());
                }
            }
        }

        cuts.sort_by(|a, b| a.start_sec.partial_cmp(&b.start_sec).unwrap_or(std::cmp::Ordering::Equal));
        for (i, c) in cuts.iter_mut().enumerate() {
            c.id = i + 1;
        }

        // Map chapters
        let mut chapters: Vec<YouTubeChapter> = Vec::new();
        for ch in raw_parsed.chapters {
            if let Ok(ch_sec) = parse_timestamp_to_seconds(&ch.timecode) {
                chapters.push(YouTubeChapter {
                    time_str: seconds_to_timestamp(ch_sec, false),
                    seconds: ch_sec,
                    title: ch.title,
                });
            }
        }

        // Map speakers
        let mut speakers: Vec<SpeakerIntro> = Vec::new();
        for sp in raw_parsed.speakers {
            if let Ok(ts_sec) = parse_timestamp_to_seconds(&sp.intro_timecode) {
                speakers.push(SpeakerIntro {
                    speaker_name: sp.name,
                    speaker_title: sp.title,
                    timestamp_sec: ts_sec,
                    duration_sec: 6.0,
                });
            }
        }

        let analysis = EditorialAnalysis {
            cuts,
            chapters,
            summary: raw_parsed.summary,
            speakers,
        };

        // Cache result
        if let Some(parent) = cache_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let cache_payload = serde_json::json!({
            "transcript_hash": current_hash,
            "analysis": analysis
        });
        fs::write(&cache_path, serde_json::to_string_pretty(&cache_payload)?)?;

        Ok(analysis)
    }
}
