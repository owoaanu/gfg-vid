use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crate::models::{
    CutCategory, CutSegment, EditorialAnalysis, InfoCallout, SpeakerIntro, YouTubeChapter,
};
use crate::vtt::{
    generate_editorial_transcript_text, parse_timestamp_to_seconds, seconds_to_timestamp,
    NormalizedCue,
};

pub const DEFAULT_GEMINI_MODEL: &str = "gemini-flash-latest";
pub const GEMINI_FALLBACK_MODELS: &[&str] = &[
    "gemini-3.8-flash",
    "gemini-3.7-flash",
    "gemini-3.6-flash",
    "gemini-3.5-flash",
    "gemini-flash-lite-latest",
    "gemini-3.5-flash-lite",
];

pub const PROFILE_GFG_CONVENER_PRAYER: &str = "gfg_convener_prayer";
pub const PROFILE_GENERAL_WEBINAR: &str = "general_webinar";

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
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub content_start: Option<String>,
    #[serde(default)]
    pub content_end: Option<String>,
    #[serde(default)]
    pub content_start_reason: Option<String>,
    #[serde(default)]
    pub content_end_reason: Option<String>,
    #[serde(default)]
    pub cuts: Vec<GeminiCutItem>,
    #[serde(default)]
    pub chapters: Vec<GeminiChapterItem>,
    #[serde(default)]
    pub speakers: Vec<GeminiSpeakerItem>,
}

/// Calls Google Gemini REST API expecting a JSON text response, with hardened HTTP/1.1
/// transport, transient retry backoff, and automatic model fallback across latest Flash models.
pub async fn call_gemini_json(
    api_key: &str,
    primary_model: &str,
    prompt: &str,
    temperature: f64,
) -> Result<String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(anyhow!(
            "GEMINI_API_KEY is not set in environment or Studio Settings."
        ));
    }

    let client = reqwest::Client::builder()
        .http1_only()
        .user_agent("gfg-video-pipeline/0.1 (Rust; Desktop)")
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(180))
        .tcp_keepalive(Duration::from_secs(30))
        .pool_max_idle_per_host(0)
        .build()?;

    let mut candidate_models: Vec<String> = Vec::new();
    let trimmed_primary = primary_model.trim();
    if !trimmed_primary.is_empty() {
        candidate_models.push(trimmed_primary.to_string());
    }
    if !candidate_models.iter().any(|m| m == DEFAULT_GEMINI_MODEL) {
        candidate_models.push(DEFAULT_GEMINI_MODEL.to_string());
    }
    for fb in GEMINI_FALLBACK_MODELS {
        if !candidate_models.iter().any(|m| m == fb) {
            candidate_models.push((*fb).to_string());
        }
    }

    let req_body = serde_json::json!({
        "contents": [
            {
                "parts": [{ "text": prompt }]
            }
        ],
        "generationConfig": {
            "responseMimeType": "application/json",
            "temperature": temperature
        }
    });

    let mut last_error = String::new();

    for model in &candidate_models {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
            model, key
        );

        for attempt in 1..=2 {
            match client.post(&url).json(&req_body).send().await {
                Ok(res) => {
                    let status = res.status();
                    let body = res.text().await.unwrap_or_default();
                    if status.is_success() {
                        let resp_json: Value = serde_json::from_str(&body).map_err(|e| {
                            anyhow!("Failed to parse Gemini envelope JSON: {}", e)
                        })?;
                        if let Some(text) =
                            resp_json["candidates"][0]["content"]["parts"][0]["text"].as_str()
                        {
                            return Ok(text.to_string());
                        }
                        last_error = format!(
                            "Model '{}' returned no candidate text: {}",
                            model,
                            &body[..body.len().min(300)]
                        );
                        break;
                    }

                    let code = status.as_u16();
                    last_error = format!(
                        "Model '{}' failed ({}): {}",
                        model,
                        status,
                        &body[..body.len().min(300)]
                    );
                    eprintln!("[GEMINI] Attempt {}/2 — {}", attempt, last_error);

                    if code == 404 || code == 503 || code == 429 {
                        // Deprecated, rate-limited, or temporarily congested model — move immediately to next fallback model
                        break;
                    }
                    if status.is_server_error() && attempt < 2 {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        continue;
                    }
                    if code == 400 || code == 401 || code == 403 {
                        return Err(anyhow!("Gemini API error ({}): {}", status, body));
                    }
                    break;
                }
                Err(e) => {
                    last_error = format!("Model '{}' network error: {}", model, e);
                    eprintln!("[GEMINI] Attempt {}/2 — {}", attempt, last_error);
                    if attempt < 2 {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        continue;
                    }
                    break;
                }
            }
        }
    }

    Err(anyhow!(
        "All Gemini models failed. Last error: {}",
        last_error
    ))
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
            .ok()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());
        Self {
            api_key,
            model_name,
            cache_dir: crate::paths::episodes_cache_dir(),
        }
    }
}

impl GeminiAnalyzer {
    pub fn new(
        api_key: Option<String>,
        model_name: Option<String>,
        cache_dir: Option<PathBuf>,
    ) -> Self {
        let key = api_key
            .filter(|k| !k.trim().is_empty())
            .or_else(|| std::env::var("GEMINI_API_KEY").ok());
        let model = model_name
            .filter(|m| !m.trim().is_empty())
            .or_else(|| std::env::var("GEMINI_MODEL").ok().filter(|m| !m.trim().is_empty()))
            .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());
        let dir = cache_dir.unwrap_or_else(crate::paths::episodes_cache_dir);
        Self {
            api_key: key,
            model_name: model,
            cache_dir: dir,
        }
    }

    pub fn get_cache_path(&self, episode_id: usize) -> PathBuf {
        self.cache_dir
            .join(format!("ep_{:02}_analysis.json", episode_id))
    }

    /// Backwards-compatible wrapper using the default GFG Convener Prayer-to-Prayer profile.
    #[allow(clippy::too_many_arguments)]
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
        self.analyze_transcript_with_profile(
            episode_id,
            formatted_transcript,
            series_title,
            episode_title,
            editorial_mode,
            PROFILE_GFG_CONVENER_PRAYER,
            0.0,
            mechanical_cuts,
            force_refresh,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn analyze_transcript_with_profile(
        &self,
        episode_id: usize,
        formatted_transcript: &str,
        series_title: &str,
        episode_title: &str,
        editorial_mode: &str,
        editorial_profile: &str,
        total_duration_sec: f64,
        mechanical_cuts: Option<&[CutSegment]>,
        force_refresh: bool,
    ) -> Result<EditorialAnalysis> {
        let cache_path = self.get_cache_path(episode_id);

        let mut hasher = Sha256::new();
        hasher.update(
            format!(
                "v2_{}_{}_{}",
                formatted_transcript, editorial_mode, editorial_profile
            )
            .as_bytes(),
        );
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

        let key = self.api_key.as_deref().ok_or_else(|| {
            anyhow!("GEMINI_API_KEY is not set in environment or Studio Settings.")
        })?;

        let prompt = build_editorial_prompt(
            formatted_transcript,
            series_title,
            episode_title,
            editorial_mode,
            editorial_profile,
        );

        let text_content = call_gemini_json(key, &self.model_name, &prompt, 0.15).await?;
        let raw_parsed: GeminiEditorialResponse = serde_json::from_str(&text_content)
            .map_err(|e| anyhow!("Failed to parse Gemini editorial JSON: {} — raw: {}", e, &text_content[..text_content.len().min(300)]))?;

        let analysis = build_editorial_analysis(
            raw_parsed,
            editorial_profile,
            total_duration_sec,
            mechanical_cuts,
        );

        // Save to disk cache
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let cache_payload = serde_json::json!({
            "episode_id": episode_id,
            "transcript_hash": current_hash,
            "editorial_mode": editorial_mode,
            "editorial_profile": editorial_profile,
            "analysis": analysis,
        });
        let _ = fs::write(&cache_path, serde_json::to_string_pretty(&cache_payload)?);

        Ok(analysis)
    }
}

pub fn build_editorial_prompt(
    formatted_transcript: &str,
    series_title: &str,
    episode_title: &str,
    editorial_mode: &str,
    editorial_profile: &str,
) -> String {
    let boundary_rules = if editorial_profile == PROFILE_GFG_CONVENER_PRAYER {
        r#"
=== STEP 1: IDENTIFY THE CONVENER'S TEACHING WINDOW (`content_start` to `content_end`) ===
This webinar features a main teacher / Convener (often Dr. Joseph Mayaki). Sometimes a moderator/facilitator opens the call first; sometimes the Convener starts the call directly himself.

1. `content_start` (WHERE THE KEPT EPISODE MUST BEGIN):
   - Target the EXACT start timestamp of the **Convener's own opening prayer** right before he begins teaching the episode (e.g., "Before we start, let's pray. Father...", "Welcome to today. Let us pray. Father...").
   - CRITICAL DISTINCTION: Many recordings have TWO opening prayers:
     * A **Moderator's prayer** near the very start (praying in 3rd person "for the speaker/teacher/servant you will use tonight"), followed by welcoming people in chat ("joining from Edo State..."), reading names, or handing over to the Convener. -> DO NOT start at the moderator's prayer! Everything before the Convener's own opening prayer (moderator intro, moderator prayer, chat roll-call, muted mic checks, screen-sharing fumbles, pre-prayer WhatsApp/table-of-contents housekeeping) must be BEFORE `content_start` so it gets trimmed cleanly.
     * The **Convener's own opening prayer** right after he finishes setting up his slides/mic and immediately before he dives into the episode's lesson. -> THIS is `content_start`!
   - EDGE CASE (Late Recording Start): If the recording started AFTER the opening prayer (no Convener opening prayer exists in the first 35% of the transcript), set `content_start` to the exact timestamp where the Convener cleanly begins introducing today's episode topic (after any initial tech/connection apology).

2. `content_end` (WHERE THE KEPT EPISODE MUST END):
   - Target the EXACT end timestamp right after `"Amen"` of the **Convener's closing prayer** at the end of his teaching/declarations (e.g., "Thank you for your attention, let us pray... In Jesus' name we pray. Amen.").
   - Everything AFTER that `"Amen"` (post-prayer announcements about the website/Ask Dr. Mayaki box, WhatsApp channel, email registration, study notes, thanking attendees, "over to you", and moderator wrap-up) must be AFTER `content_end` so it gets trimmed cleanly.
   - EDGE CASE (No Convener Closing Prayer): If the Convener ends his lesson without leading a closing prayer (e.g., says "thank you for your attention", takes Q&A, hands over to a moderator who later prays), set `content_end` right after the Convener's final teaching closing remark BEFORE Q&A/announcements/moderator handover.
"#
    } else {
        r#"
=== STEP 1: IDENTIFY CLEAN START & END BOUNDARIES (`content_start` to `content_end`) ===
- Set `content_start` to the beginning of the main presentation (skipping pre-show dead air, "this call is now being recorded", mic checks, and waiting-room small talk).
- Set `content_end` to the clean end of the presentation (skipping post-show logistics and awkward goodbye chatter).
"#
    };

    let mode_rules = if editorial_mode == "descript_aggressive" {
        r#"
- AGGRESSIVE POLISH MODE: Be thorough and surgical inside `[content_start, content_end]`. Catch every screen/slide navigation fumble, accidental word restart, standalone filler hesitation, and dead chat-waiting loop.
"#
    } else {
        r#"
- STANDARD MODE: Inside `[content_start, content_end]`, focus on clear technical glitches, slide/mic fumbles, major accidental restarts, and dead chat-waiting loops without over-cutting natural conversational pacing.
"#
    };

    format!(
        r#"You are a senior broadcast video editor preparing a clean, high-retention YouTube teaching episode.
Series: "{series_title}"
Episode: "{episode_title}"
Editing Style: {mode}
Editorial Profile: {profile}
{boundary_rules}
=== STEP 2: SURGICAL CUTS INSIDE `[content_start, content_end]` ONLY ===
Do NOT output micro-cuts before `content_start` or after `content_end` (those outer regions are trimmed automatically using `content_start` and `content_end`).
Inside `[content_start, content_end]`, return ONLY genuine cuts:

A. MUST CUT (`category: "TECHNICAL"`):
   1. Slide / screen / camera / mic fumbles & navigation delays:
      - e.g. "I'm trying to share my screen", "can you see my screen?", "let me navigate back to my first slide", "sorry, is my video on?", "your mic is muted", "I lost control of my slide", "hold on, let me open the next slide", "this call is now being recorded".
   2. Accidental stumbles, word-searching & abandoned false starts:
      - Where the speaker mistakenly repeats/mispronounces a word, forgets a word mid-sentence, or abandons a broken sentence to restart cleanly (e.g., "third... what is that term now?", "you live, you leave your father", "I'd like to make this— I'd like you to...").
      - Cut ONLY the stumbled/abandoned false-start fragment, keeping the clean corrected delivery!
   3. Standalone vocal filler hesitations ("um", "uh", "now let me see") and prolonged dead air (`[DEAD AIR / SILENCE]`) that breaks flow.

B. MUST CUT (`category: "SEMANTIC"`):
   1. Waiting for live chat responses / dead-interaction loops:
      - e.g. "Do we have any response?", "No response yet, sir", "Okay, let me see if there is at least one response", "Still waiting...", dead pauses while checking chat.
      - KEEP the Convener's original question AND his teaching follow-up — cut ONLY the waiting/no-response filler in between!
   2. Mid-lesson technical/administrative interruptions:
      - e.g. "please mute your mic", "I got a signal that people might be removed", "someone is trying to join the lobby".

C. STRICT PROTECT LIST — NEVER CUT THESE:
   1. **Deliberate rhetorical emphasis & teaching repetition**: Teachers intentionally repeat key thesis lines, slide titles, acronyms, or reflection questions twice so viewers can absorb or write them down (e.g., repeating "Friendship should broaden perspective before feelings narrow your world" twice, or "Favor and beauty. Favor and beauty.", or "What environment have I kept too close?"). NEVER cut intentional emphasis!
   2. **Intentional prayer cadence / anaphora**: e.g., "Give them the courage to come out. Give them the power to come out. Give them the grace to come out." NEVER cut prayer lines!
   3. **Natural English idioms**: NEVER cut normal phrases like "this kind of closeness", "sort of person", "you know what the Bible says", "very, very important".
   4. **The Convener's opening prayer and closing prayer themselves**: Keep them completely intact!
{mode_rules}
=== STEP 3: CHAPTERS, SPEAKERS & SUMMARY ===
- Generate clean, descriptive YouTube chapters strictly INSIDE `[content_start, content_end]`. The first chapter's `timecode` MUST equal `content_start` (e.g., "Opening Prayer & Introduction").
- Detect speaker introductions (especially the main Convener) with timestamp inside `[content_start, content_end]`.
- Provide a concise 2-3 sentence summary of the teaching.

Return STRICT JSON matching this schema:
{{
  "summary": "Concise 2-3 sentence summary of the core teaching...",
  "content_start": "00:10:45.025",
  "content_start_reason": "Convener begins his opening prayer right before the lesson",
  "content_end": "00:39:35.000",
  "content_end_reason": "End of Convener's closing prayer ('Amen') before WhatsApp/registration announcements",
  "cuts": [
    {{
      "start": "00:24:22.000",
      "end": "00:25:12.000",
      "category": "SEMANTIC",
      "reason": "Waiting for live chat responses ('No response yet, sir... Still waiting')",
      "context_snippet": "Do we have any response? No response yet, sir..."
    }}
  ],
  "chapters": [
    {{ "timecode": "00:10:45", "title": "Opening Prayer & Introduction" }}
  ],
  "speakers": [
    {{ "name": "Dr. Joseph Mayaki", "title": "Convener, GFG", "intro_timecode": "00:10:53" }}
  ]
}}

Transcript:
{formatted_transcript}
"#,
        mode = editorial_mode.to_uppercase(),
        profile = editorial_profile,
    )
}

/// Converts Gemini's parsed editorial response + mechanical cuts into a clean,
/// de-duplicated, boundary-aware `EditorialAnalysis`.
pub fn build_editorial_analysis(
    raw_parsed: GeminiEditorialResponse,
    editorial_profile: &str,
    total_duration_sec: f64,
    mechanical_cuts: Option<&[CutSegment]>,
) -> EditorialAnalysis {
    let mut cuts: Vec<CutSegment> = Vec::new();

    // 1. Parse optional outer content boundaries (`content_start` -> `content_end`)
    let content_start_sec = raw_parsed
        .content_start
        .as_deref()
        .and_then(|s| parse_timestamp_to_seconds(s).ok())
        .map(|s| s.max(0.0));

    let content_end_sec = raw_parsed
        .content_end
        .as_deref()
        .and_then(|s| parse_timestamp_to_seconds(s).ok())
        .map(|e| {
            if total_duration_sec > 0.0 {
                e.min(total_duration_sec)
            } else {
                e
            }
        });

    let valid_window = match (content_start_sec, content_end_sec) {
        (Some(s), Some(e)) if e > s + 30.0 => Some((s, e)),
        (Some(s), None) if total_duration_sec == 0.0 || total_duration_sec > s + 30.0 => {
            Some((s, total_duration_sec))
        }
        (None, Some(e)) if e > 30.0 => Some((0.0, e)),
        _ => None,
    };

    if let Some((win_start, win_end)) = valid_window {
        if win_start >= 1.5 {
            let reason = raw_parsed
                .content_start_reason
                .as_deref()
                .filter(|r| !r.trim().is_empty())
                .map(|r| format!("Opening Trim — {}", r.trim()))
                .unwrap_or_else(|| {
                    if editorial_profile == PROFILE_GFG_CONVENER_PRAYER {
                        "Opening Trim — Pre-teaching intro, moderator welcome & setup before Convener's opening prayer".to_string()
                    } else {
                        "Opening Trim — Pre-show setup & intro".to_string()
                    }
                });
            cuts.push(CutSegment {
                id: 0,
                start_sec: 0.0,
                end_sec: (win_start * 1000.0).round() / 1000.0,
                duration_sec: (win_start * 1000.0).round() / 1000.0,
                category: CutCategory::Technical,
                reason,
                transcript_snippet: format!(
                    "[TRIM INTRO 00:00:00 → {}]",
                    seconds_to_timestamp(win_start, false)
                ),
                approved: true,
            });
        }

        if total_duration_sec > 0.0 && (total_duration_sec - win_end) >= 1.5 {
            let dur = ((total_duration_sec - win_end) * 1000.0).round() / 1000.0;
            let reason = raw_parsed
                .content_end_reason
                .as_deref()
                .filter(|r| !r.trim().is_empty())
                .map(|r| format!("Closing Trim — {}", r.trim()))
                .unwrap_or_else(|| {
                    if editorial_profile == PROFILE_GFG_CONVENER_PRAYER {
                        "Closing Trim — Post-prayer announcements, housekeeping & moderator wrap-up".to_string()
                    } else {
                        "Closing Trim — Post-session announcements & outro".to_string()
                    }
                });
            cuts.push(CutSegment {
                id: 0,
                start_sec: (win_end * 1000.0).round() / 1000.0,
                end_sec: (total_duration_sec * 1000.0).round() / 1000.0,
                duration_sec: dur,
                category: CutCategory::Semantic,
                reason,
                transcript_snippet: format!(
                    "[TRIM OUTRO {} → {}]",
                    seconds_to_timestamp(win_end, false),
                    seconds_to_timestamp(total_duration_sec, false)
                ),
                approved: true,
            });
        }
    }

    let is_inside_outer_trim = |start: f64, end: f64| -> bool {
        if let Some((win_start, win_end)) = valid_window {
            if win_start >= 1.5 && end <= win_start + 0.5 {
                return true;
            }
            if total_duration_sec > 0.0
                && (total_duration_sec - win_end) >= 1.5
                && start >= win_end - 0.5
            {
                return true;
            }
        }
        false
    };

    // 2. Add Gemini's inner cuts (skipping any redundant cuts already covered by outer trims)
    for c in raw_parsed.cuts {
        if let (Ok(start_sec), Ok(end_sec)) = (
            parse_timestamp_to_seconds(&c.start),
            parse_timestamp_to_seconds(&c.end),
        ) {
            if end_sec <= start_sec || is_inside_outer_trim(start_sec, end_sec) {
                continue;
            }
            let duration_sec = ((end_sec - start_sec).max(0.0) * 1000.0).round() / 1000.0;
            let category = if c.category.to_uppercase() == "TECHNICAL" {
                CutCategory::Technical
            } else {
                CutCategory::Semantic
            };

            cuts.push(CutSegment {
                id: 0,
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

    // 3. Merge mechanical/acoustic cuts ONLY inside the active content window
    if let Some(mechs) = mechanical_cuts {
        for m in mechs {
            if is_inside_outer_trim(m.start_sec, m.end_sec) {
                continue;
            }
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

    // Sort chronologically & re-index
    cuts.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (idx, c) in cuts.iter_mut().enumerate() {
        c.id = idx + 1;
    }

    // 4. Map chapters
    let mut chapters: Vec<YouTubeChapter> = Vec::new();
    for ch in raw_parsed.chapters {
        if let Ok(sec) = parse_timestamp_to_seconds(&ch.timecode) {
            chapters.push(YouTubeChapter {
                time_str: seconds_to_timestamp(sec, false),
                seconds: sec,
                title: ch.title,
            });
        }
    }
    chapters.sort_by(|a, b| {
        a.seconds
            .partial_cmp(&b.seconds)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // 5. Map speakers
    let mut speakers: Vec<SpeakerIntro> = Vec::new();
    for sp in raw_parsed.speakers {
        let sec = parse_timestamp_to_seconds(&sp.intro_timecode).unwrap_or(10.0);
        speakers.push(SpeakerIntro {
            speaker_name: sp.name,
            speaker_title: sp.title,
            timestamp_sec: sec,
            duration_sec: 6.0,
        });
    }

    EditorialAnalysis {
        cuts,
        chapters,
        summary: raw_parsed.summary,
        speakers,
    }
}

#[derive(Debug, Deserialize)]
struct GeminiCalloutItem {
    timecode: String,
    text: String,
    #[serde(default)]
    reason: String,
    #[serde(default = "default_callout_dur")]
    duration_sec: f64,
}

fn default_callout_dur() -> f64 {
    6.0
}

#[derive(Debug, Deserialize)]
struct GeminiCalloutsResponse {
    #[serde(default)]
    callouts: Vec<GeminiCalloutItem>,
}

/// Uses Gemini (free AI Studio tier) to scan the cleaned post-cut transcript for moments
/// where the Convener mentions community links, website resources, past episodes, devotionals,
/// or key on-screen calls-to-action that deserve a centered lower-third banner.
pub async fn detect_callouts_with_gemini(
    api_key: &str,
    model_name: Option<&str>,
    retimed_cues: &[NormalizedCue],
    episode_title: &str,
    org_domain: &str,
) -> Result<Vec<InfoCallout>> {
    if api_key.trim().is_empty() {
        return Err(anyhow!(
            "GEMINI_API_KEY is required to auto-detect link callouts. Configure it in Studio Settings."
        ));
    }
    if retimed_cues.is_empty() {
        return Err(anyhow!("Cleaned post-cut transcript is empty."));
    }

    let model = model_name
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());

    let domain = if org_domain.trim().is_empty() {
        "godfirstgeneration.org"
    } else {
        org_domain.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/')
    };

    let max_sec = retimed_cues.last().map(|c| c.end_sec).unwrap_or(0.0);
    let formatted_tx = generate_editorial_transcript_text(retimed_cues, false);

    let prompt = format!(
        r#"You are a broadcast graphics producer for God-First Generation ({domain}).
Below is the CLEANED post-cut transcript of "{episode_title}".

Your task: Identify up to 6 key moments where the speaker explicitly mentions a website, community, past/previous episodes, devotional, resource, WhatsApp/social group, or clear call-to-action that should display a centered on-screen lower-third banner.

Mapping guidelines (use clean, short, readable URLs or labels max 45 chars):
- Mentioning joining the community / mentorship group -> "{domain}/community"
- Mentioning the devotional / daily reading -> "{domain}/devotional"
- Mentioning watching previous episodes / replays / series -> "{domain}/episodes"
- Mentioning visiting the website / general resources -> "{domain}"
- Any other explicit URL, handle, or resource named by the speaker -> format cleanly (no "https://")

Strict Rules:
1. Only place a callout where the speaker ACTUALLY mentions it in the transcript. If none are mentioned, return an empty list `[]`.
2. Space callouts at least 20 seconds apart (no overlapping banners).
3. Use exact timecodes (`HH:MM:SS.mmm` or `MM:SS`) from the transcript below.

Return STRICT JSON:
{{
  "callouts": [
    {{
      "timecode": "00:08:15.000",
      "text": "{domain}/community",
      "duration_sec": 6.0,
      "reason": "Convener invites listeners to join the community"
    }}
  ]
}}

Cleaned Post-Cut Transcript:
{formatted_tx}
"#
    );

    let text_content = call_gemini_json(api_key, &model, &prompt, 0.2).await?;
    let parsed: GeminiCalloutsResponse = serde_json::from_str(&text_content)?;

    let mut out = Vec::new();
    for item in parsed.callouts {
        if let Ok(raw_t) = parse_timestamp_to_seconds(&item.timecode) {
            let t = raw_t.clamp(0.0, max_sec);
            let txt = item.text.trim().to_string();
            if !txt.is_empty() {
                out.push(InfoCallout {
                    id: out.len() + 1,
                    time_sec: (t * 1000.0).round() / 1000.0,
                    duration_sec: item.duration_sec.clamp(3.0, 12.0),
                    text: txt,
                    custom_png_path: None,
                    reason: item.reason.trim().to_string(),
                    enabled: true,
                });
            }
        }
    }
    out.sort_by(|a, b| a.time_sec.partial_cmp(&b.time_sec).unwrap_or(std::cmp::Ordering::Equal));
    for (idx, c) in out.iter_mut().enumerate() {
        c.id = idx + 1;
    }

    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YouTubePublishingKit {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
}

/// Generates a polished, ready-to-paste YouTube Title, Description (embedding exact offset-shifted
/// chapters accounting for Intro + Thumbnail duration), and SEO Tags via Gemini.
#[allow(clippy::too_many_arguments)]
pub async fn generate_youtube_kit_with_gemini(
    api_key: &str,
    model_name: Option<&str>,
    retimed_cues: &[NormalizedCue],
    episode_id: usize,
    episode_title: &str,
    series_name: &str,
    series_hashtag: &str,
    shifted_chapters: &[YouTubeChapter],
    org_domain: &str,
) -> Result<YouTubePublishingKit> {
    if api_key.trim().is_empty() {
        return Err(anyhow!(
            "GEMINI_API_KEY is required to generate the YouTube Publishing Kit."
        ));
    }

    let model = model_name
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());

    let domain = if org_domain.trim().is_empty() {
        "https://godfirstgeneration.org".to_string()
    } else if org_domain.starts_with("http") {
        org_domain.trim().to_string()
    } else {
        format!("https://{}", org_domain.trim())
    };

    let chapters_block = if shifted_chapters.is_empty() {
        "00:00 Opening Prayer & Teaching".to_string()
    } else {
        shifted_chapters
            .iter()
            .map(|c| format!("{} {}", c.time_str, c.title))
            .collect::<Vec<_>>()
            .join("\n")
    };

    // Keep prompt compact for long transcripts (first 12,000 chars + summary context)
    let full_tx = generate_editorial_transcript_text(retimed_cues, false);
    let tx_sample: String = full_tx.chars().take(14_000).collect();

    let prompt = format!(
        r#"You are a YouTube growth & ministry content strategist for {series_name} ({domain}).

Episode #{episode_id}: "{episode_title}"
Series Hashtag: {series_hashtag}

Exact Final YouTube Chapters (already shifted for Intro + Thumbnail — include these VERBATIM in the description under a "Chapters:" heading):
{chapters_block}

Create a complete, high-converting, respectful YouTube Publishing Kit:
1. "title": Clear, compelling YouTube title (max 85 chars) including the topic and "{series_hashtag} Ep {episode_id}".
2. "description": Well-formatted YouTube description with:
   - 2-sentence compelling hook summarizing the episode
   - 3-5 bullet-point key takeaways
   - The exact "Chapters:" block provided above (do NOT change any timestamp!)
   - Clean "Connect with Us" links ({domain}, {domain}/community, {domain}/devotional)
   - 3-5 relevant hashtags at the bottom
3. "tags": Array of 12 to 16 crisp YouTube SEO tags (plain strings, no `#`).

Return STRICT JSON:
{{
  "title": "...",
  "description": "...",
  "tags": ["tag1", "tag2"]
}}

Episode Transcript Excerpt:
{tx_sample}
"#
    );

    let text_content = call_gemini_json(api_key, &model, &prompt, 0.35).await?;
    let mut parsed: YouTubePublishingKit = serde_json::from_str(&text_content)?;
    parsed.title = parsed.title.trim().to_string();
    parsed.description = parsed.description.trim().to_string();
    parsed.tags = parsed
        .tags
        .into_iter()
        .map(|t| t.trim().trim_start_matches('#').to_string())
        .filter(|t| !t.is_empty())
        .collect();

    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_boundary_trims_absorb_outer_mechanical_cuts() {
        let raw = GeminiEditorialResponse {
            summary: "Teaching on healthy friendship".into(),
            content_start: Some("00:10:45.000".into()),
            content_end: Some("00:39:35.000".into()),
            content_start_reason: Some("Convener opening prayer".into()),
            content_end_reason: Some("Convener closing prayer Amen".into()),
            cuts: vec![GeminiCutItem {
                start: "00:24:22.000".into(),
                end: "00:25:12.000".into(),
                category: "SEMANTIC".into(),
                reason: "Waiting for chat responses".into(),
                context_snippet: "No response yet".into(),
            }],
            chapters: vec![GeminiChapterItem {
                timecode: "00:10:45".into(),
                title: "Opening Prayer".into(),
            }],
            speakers: vec![],
        };

        let mechs = vec![
            CutSegment {
                id: 1,
                start_sec: 120.0,
                end_sec: 135.0,
                duration_sec: 15.0,
                category: CutCategory::Technical,
                reason: "Intro silence".into(),
                transcript_snippet: "".into(),
                approved: true,
            },
            CutSegment {
                id: 2,
                start_sec: 1000.0,
                end_sec: 1004.0,
                duration_sec: 4.0,
                category: CutCategory::Technical,
                reason: "Mid-lesson silence".into(),
                transcript_snippet: "".into(),
                approved: true,
            },
            CutSegment {
                id: 3,
                start_sec: 2400.0,
                end_sec: 2410.0,
                duration_sec: 10.0,
                category: CutCategory::Technical,
                reason: "Outro silence".into(),
                transcript_snippet: "".into(),
                approved: true,
            },
        ];

        let analysis = build_editorial_analysis(
            raw,
            PROFILE_GFG_CONVENER_PRAYER,
            2450.0,
            Some(&mechs),
        );

        // Expect: 1 Opening Trim (0..645), 1 Mid-lesson silence (1000..1004),
        // 1 Semantic chat wait (1462..1512), 1 Closing Trim (2375..2450).
        // Intro silence (120..135) and outro silence (2400..2410) are cleanly absorbed!
        assert_eq!(analysis.cuts.len(), 4);
        assert_eq!(analysis.cuts[0].start_sec, 0.0);
        assert_eq!(analysis.cuts[0].end_sec, 645.0);
        assert_eq!(analysis.cuts[1].start_sec, 1000.0);
        assert_eq!(analysis.cuts[2].start_sec, 1462.0);
        assert_eq!(analysis.cuts[3].start_sec, 2375.0);
        assert_eq!(analysis.cuts[3].end_sec, 2450.0);
    }
}
