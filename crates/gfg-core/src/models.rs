use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CutCategory {
    Technical,
    Semantic,
    Custom,
}

impl std::fmt::Display for CutCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CutCategory::Technical => write!(f, "TECHNICAL"),
            CutCategory::Semantic => write!(f, "SEMANTIC"),
            CutCategory::Custom => write!(f, "CUSTOM"),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_speaker_duration() -> f64 {
    6.0
}

fn default_series() -> String {
    "Webinar Series".to_string()
}

fn default_output_dir() -> String {
    "output".to_string()
}

fn default_padding() -> f64 {
    0.25
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CutSegment {
    pub id: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub category: CutCategory,
    pub reason: String,
    #[serde(default)]
    pub transcript_snippet: String,
    #[serde(default = "default_true")]
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct YouTubeChapter {
    pub time_str: String,
    pub seconds: f64,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpeakerIntro {
    pub speaker_name: String,
    #[serde(default)]
    pub speaker_title: String,
    pub timestamp_sec: f64,
    #[serde(default = "default_speaker_duration")]
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct EditorialAnalysis {
    #[serde(default)]
    pub cuts: Vec<CutSegment>,
    #[serde(default)]
    pub chapters: Vec<YouTubeChapter>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub speakers: Vec<SpeakerIntro>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EpisodeConfig {
    pub episode_id: usize,
    pub title: String,
    #[serde(default = "default_series")]
    pub series_name: String,
    #[serde(default)]
    pub primary_speaker: String,
    #[serde(default)]
    pub primary_speaker_title: String,
    pub video_file: String,
    pub vtt_file: String,
    #[serde(default = "default_output_dir")]
    pub output_dir: String,
    #[serde(default = "default_padding")]
    pub default_padding_sec: f64,
    #[serde(default)]
    pub skip_asset_generation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SeriesConfig {
    #[serde(default = "default_series")]
    pub series_name: String,
    #[serde(default = "default_template_svg")]
    pub default_template_svg: String,
    #[serde(default)]
    pub episodes: Vec<EpisodeConfig>,
}

fn default_template_svg() -> String {
    "templates/lower_third_template.svg".to_string()
}

impl Default for SeriesConfig {
    fn default() -> Self {
        Self {
            series_name: default_series(),
            default_template_svg: default_template_svg(),
            episodes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct CropRect {
    /// Normalized [0.0..=1.0] left offset
    pub x: f64,
    /// Normalized [0.0..=1.0] top offset
    pub y: f64,
    /// Normalized (0.0..=1.0] width
    pub w: f64,
    /// Normalized (0.0..=1.0] height
    pub h: f64,
}

impl Default for CropRect {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }
}

impl CropRect {
    pub fn clamped(self) -> Self {
        let x = self.x.clamp(0.0, 0.95);
        let y = self.y.clamp(0.0, 0.95);
        let w = self.w.clamp(0.05, 1.0 - x);
        let h = self.h.clamp(0.05, 1.0 - y);
        Self { x, y, w, h }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TimedWord {
    pub word: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ShortSegment {
    pub start_sec: f64,
    pub end_sec: f64,
    #[serde(default)]
    pub source_start_sec: Option<f64>,
    #[serde(default)]
    pub source_end_sec: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ShortCaptionCue {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ShortClip {
    pub id: usize,
    pub title: String,
    #[serde(default)]
    pub hook: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub narrative_arc: String,
    #[serde(default)]
    pub action_point: String,
    #[serde(default)]
    pub editing_tips: String,
    #[serde(default)]
    pub score: u8,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    /// Optional source-video anchor bounds so subsequent edits to main-video cuts
    /// never shift this Short clip to the wrong moment of the episode.
    #[serde(default)]
    pub source_start_sec: Option<f64>,
    #[serde(default)]
    pub source_end_sec: Option<f64>,
    /// Optional 2-3 stitched segments (if empty, treated as a single continuous clip using start_sec..end_sec)
    #[serde(default)]
    pub segments: Vec<ShortSegment>,
    /// Optional user-proofread captions overriding auto-extracted captions when rendering
    #[serde(default)]
    pub custom_captions: Option<Vec<ShortCaptionCue>>,
    #[serde(default = "default_true")]
    pub selected: bool,
}

fn default_callout_duration() -> f64 {
    6.0
}

fn default_thumbnail_hold_sec() -> f64 {
    3.0
}

fn default_outro_hold_sec() -> f64 {
    6.0
}

fn default_bg_music_volume_db() -> f64 {
    -16.0
}

fn default_lt_start_sec() -> f64 {
    4.0
}

fn default_lt_duration_sec() -> f64 {
    7.0
}

fn default_font_family() -> String {
    "DejaVu Sans".to_string()
}

fn default_font_style_bold() -> String {
    "bold".to_string()
}

fn default_speaker_name_style() -> TextStyleConfig {
    TextStyleConfig {
        font_family: default_font_family(),
        font_size: 38,
        font_style: "bold".to_string(),
    }
}

fn default_speaker_role_style() -> TextStyleConfig {
    TextStyleConfig {
        font_family: default_font_family(),
        font_size: 19,
        font_style: "bold".to_string(),
    }
}

fn default_callout_text_style() -> TextStyleConfig {
    TextStyleConfig {
        font_family: default_font_family(),
        font_size: 35,
        font_style: "bold".to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TextStyleConfig {
    #[serde(default = "default_font_family")]
    pub font_family: String,
    pub font_size: u32,
    /// One of: "normal" | "bold" | "italic" | "bold_italic"
    #[serde(default = "default_font_style_bold")]
    pub font_style: String,
}

impl TextStyleConfig {
    pub fn new(font_family: &str, font_size: u32, font_style: &str) -> Self {
        Self {
            font_family: font_family.to_string(),
            font_size,
            font_style: font_style.to_string(),
        }
    }

    pub fn svg_font_family(&self) -> String {
        let fam = self.font_family.trim();
        if fam.is_empty() {
            "DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif".to_string()
        } else {
            format!("{fam}, DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif")
        }
    }

    pub fn ass_font_family(&self) -> String {
        let fam = self.font_family.trim();
        if fam.is_empty() {
            "DejaVu Sans".to_string()
        } else {
            fam.replace(',', " ")
        }
    }

    pub fn svg_weight_and_style(&self) -> (&'static str, &'static str) {
        match self.font_style.trim().to_lowercase().as_str() {
            "normal" | "regular" => ("400", "normal"),
            "italic" => ("400", "italic"),
            "bold_italic" | "bold-italic" | "bold italic" => ("700", "italic"),
            _ => ("700", "normal"),
        }
    }

    pub fn ass_bold_italic(&self) -> (i32, i32) {
        match self.font_style.trim().to_lowercase().as_str() {
            "normal" | "regular" => (0, 0),
            "italic" => (0, -1),
            "bold_italic" | "bold-italic" | "bold italic" => (-1, -1),
            _ => (-1, 0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InfoCallout {
    pub id: usize,
    /// Edited-timeline timestamp (seconds from start of cleaned teaching, before intro/thumbnail offset)
    pub time_sec: f64,
    #[serde(default = "default_callout_duration")]
    pub duration_sec: f64,
    /// Displayed text or URL inside the centered gold-and-green GFG banner (e.g., "godfirstgeneration.org/community")
    pub text: String,
    /// Optional custom transparent PNG path overriding the built-in GFG centered banner
    #[serde(default)]
    pub custom_png_path: Option<String>,
    #[serde(default)]
    pub reason: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EpisodeFinishingConfig {
    /// Optional intro video (.mp4/.mov) — falls back to AppSettings.default_intro_video_path
    #[serde(default)]
    pub intro_video_path: Option<String>,
    /// Optional episode thumbnail image (.jpg/.png) held right after intro, before opening prayer
    #[serde(default)]
    pub thumbnail_image_path: Option<String>,
    #[serde(default = "default_thumbnail_hold_sec")]
    pub thumbnail_hold_sec: f64,
    /// Optional static outro card image (.jpg/.png) — falls back to AppSettings.default_outro_image_path
    #[serde(default)]
    pub outro_image_path: Option<String>,
    #[serde(default = "default_outro_hold_sec")]
    pub outro_hold_sec: f64,
    /// Optional intro/outro background music file — falls back to AppSettings.default_bg_music_path
    #[serde(default)]
    pub bg_music_path: Option<String>,
    #[serde(default = "default_bg_music_volume_db")]
    pub bg_music_volume_db: f64,
    /// Speaker lower-third overlay (gold-and-green GFG style or custom PNG)
    #[serde(default = "default_true")]
    pub show_speaker_lower_third: bool,
    #[serde(default)]
    pub speaker_name: String,
    #[serde(default)]
    pub speaker_role: String,
    #[serde(default = "default_lt_start_sec")]
    pub speaker_lt_start_sec: f64,
    #[serde(default = "default_lt_duration_sec")]
    pub speaker_lt_duration_sec: f64,
    #[serde(default)]
    pub custom_speaker_lt_png: Option<String>,
    /// Adjustable typography for Speaker Lower-Third Name, Role, and Centered Callouts
    #[serde(default = "default_speaker_name_style")]
    pub speaker_name_style: TextStyleConfig,
    #[serde(default = "default_speaker_role_style")]
    pub speaker_role_style: TextStyleConfig,
    #[serde(default = "default_callout_text_style")]
    pub callout_text_style: TextStyleConfig,
    /// Centered info / link callout banners placed on the edited timeline
    #[serde(default)]
    pub callouts: Vec<InfoCallout>,
    /// Ready-to-publish YouTube SEO metadata
    #[serde(default)]
    pub youtube_title: String,
    #[serde(default)]
    pub youtube_description: String,
    #[serde(default)]
    pub youtube_tags: Vec<String>,
}

impl Default for EpisodeFinishingConfig {
    fn default() -> Self {
        Self {
            intro_video_path: None,
            thumbnail_image_path: None,
            thumbnail_hold_sec: default_thumbnail_hold_sec(),
            outro_image_path: None,
            outro_hold_sec: default_outro_hold_sec(),
            bg_music_path: None,
            bg_music_volume_db: default_bg_music_volume_db(),
            show_speaker_lower_third: true,
            speaker_name: String::new(),
            speaker_role: "CONVENER".to_string(),
            speaker_lt_start_sec: default_lt_start_sec(),
            speaker_lt_duration_sec: default_lt_duration_sec(),
            custom_speaker_lt_png: None,
            speaker_name_style: default_speaker_name_style(),
            speaker_role_style: default_speaker_role_style(),
            callout_text_style: default_callout_text_style(),
            callouts: Vec::new(),
            youtube_title: String::new(),
            youtube_description: String::new(),
            youtube_tags: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EpisodeReviewState {
    pub episode_id: usize,
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_series")]
    pub series_name: String,
    pub video_file: String,
    pub vtt_file: String,
    pub total_duration_sec: f64,
    #[serde(default = "default_padding")]
    pub padding_sec: f64,
    #[serde(default)]
    pub skip_asset_generation: bool,
    #[serde(default)]
    pub cuts: Vec<CutSegment>,
    #[serde(default)]
    pub chapters: Vec<YouTubeChapter>,
    #[serde(default)]
    pub speakers: Vec<SpeakerIntro>,
    #[serde(default)]
    pub shorts: Vec<ShortClip>,
    #[serde(default)]
    pub short_crop: Option<CropRect>,
    #[serde(default)]
    pub finishing: EpisodeFinishingConfig,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub is_finalized: bool,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewMetrics {
    pub total_duration_sec: f64,
    pub effective_cut_sec: f64,
    pub final_duration_sec: f64,
    pub total_cuts: usize,
    pub approved_cuts: usize,
    pub technical_cuts: usize,
    pub semantic_cuts: usize,
    pub custom_cuts: usize,
    pub padding_sec: f64,
    pub skip_asset_generation: bool,
    pub is_finalized: bool,
}
