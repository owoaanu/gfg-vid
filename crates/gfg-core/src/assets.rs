use anyhow::{anyhow, Result};
use base64::Engine as _;
use resvg::tiny_skia;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use usvg::{fontdb, Options, Tree};

use crate::media::read_image_file_as_data_url;
use crate::models::TextStyleConfig;
use std::collections::BTreeSet;

// Embedded official blank GFG transparent PNG templates (compiled right into the binary!)
const BLANK_SPEAKER_LT_PNG: &[u8] = include_bytes!("../assets/gfg_speaker_lower_third_blank.png");
const BLANK_CALLOUT_BANNER_PNG: &[u8] = include_bytes!("../assets/gfg_callout_banner_blank.png");

// Embedded DejaVu Sans family (Bitstream Vera / permissive license) so Windows & minimal Linux
// builds always render identical broadcast typography in both `resvg` and FFmpeg/libass.
const FONT_DEJAVU_REGULAR: &[u8] = include_bytes!("../assets/fonts/DejaVuSans.ttf");
const FONT_DEJAVU_BOLD: &[u8] = include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf");
const FONT_DEJAVU_OBLIQUE: &[u8] = include_bytes!("../assets/fonts/DejaVuSans-Oblique.ttf");
const FONT_DEJAVU_BOLD_OBLIQUE: &[u8] = include_bytes!("../assets/fonts/DejaVuSans-BoldOblique.ttf");

static BLANK_SPEAKER_LT_DATA_URI: LazyLock<String> = LazyLock::new(|| {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(BLANK_SPEAKER_LT_PNG)
    )
});

static BLANK_CALLOUT_BANNER_DATA_URI: LazyLock<String> = LazyLock::new(|| {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(BLANK_CALLOUT_BANNER_PNG)
    )
});

// Cached system + embedded font database — avoids ~10s font reload on every PNG render!
static FONT_DB: LazyLock<fontdb::Database> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    db.load_font_data(FONT_DEJAVU_REGULAR.to_vec());
    db.load_font_data(FONT_DEJAVU_BOLD.to_vec());
    db.load_font_data(FONT_DEJAVU_OBLIQUE.to_vec());
    db.load_font_data(FONT_DEJAVU_BOLD_OBLIQUE.to_vec());
    db.load_system_fonts();
    db
});

/// Materializes the embedded DejaVu Sans font files into the writable fonts cache directory once,
/// returning the folder path so FFmpeg's `ass=filename='...':fontsdir='...'` always finds them
/// even on fresh Windows machines without DejaVu Sans installed.
pub fn ensure_bundled_fonts_dir() -> Option<PathBuf> {
    let dir = crate::paths::fonts_cache_dir();
    if fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let files: [(&str, &[u8]); 4] = [
        ("DejaVuSans.ttf", FONT_DEJAVU_REGULAR),
        ("DejaVuSans-Bold.ttf", FONT_DEJAVU_BOLD),
        ("DejaVuSans-Oblique.ttf", FONT_DEJAVU_OBLIQUE),
        ("DejaVuSans-BoldOblique.ttf", FONT_DEJAVU_BOLD_OBLIQUE),
    ];
    for (name, bytes) in files {
        let p = dir.join(name);
        let needs_write = fs::metadata(&p)
            .map(|m| m.len() != bytes.len() as u64)
            .unwrap_or(true);
        if needs_write && fs::write(&p, bytes).is_err() {
            return None;
        }
    }
    Some(dir)
}

/// Returns deduplicated system font family names actually installed on this machine,
/// placing clean, broadcast-friendly defaults first so any selected font renders identically
/// in `resvg`, FFmpeg/libass, and the live UI preview.
pub fn list_available_font_families() -> Vec<String> {
    let mut all = BTreeSet::new();
    for face in FONT_DB.faces() {
        for (family, _) in &face.families {
            let trimmed = family.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('.') {
                all.insert(trimmed.to_string());
            }
        }
    }

    let preferred = [
        "DejaVu Sans",
        "Montserrat",
        "Poppins",
        "Inter",
        "Roboto",
        "Open Sans",
        "Lato",
        "Segoe UI",
        "Ubuntu",
        "Liberation Sans",
        "Noto Sans",
        "Arial",
        "Calibri",
        "Georgia",
        "DejaVu Serif",
        "Liberation Serif",
    ];

    let mut out = Vec::with_capacity(all.len());
    for p in preferred {
        if all.remove(p) {
            out.push(p.to_string());
        }
    }
    out.extend(all);
    if out.is_empty() {
        out.push("DejaVu Sans".to_string());
    }
    out
}

// Canonical 9:16 Branded Short Card geometry (1080 x 1920), matched to GFG sample proportions
pub const CARD_WIDTH: u32 = 1080;
pub const CARD_HEIGHT: u32 = 1920;
pub const CARD_OUTER_X: u32 = 56;
pub const CARD_OUTER_Y: u32 = 554;
pub const CARD_OUTER_W: u32 = 968;
pub const CARD_OUTER_H: u32 = 925;
pub const VIDEO_SLOT_X: u32 = 78;
pub const VIDEO_SLOT_Y: u32 = 576;
pub const VIDEO_SLOT_W: u32 = 924;
pub const VIDEO_SLOT_H: u32 = 520;
pub const SUB_BOX_TOP: u32 = 1096;
pub const SUB_BOX_BOTTOM: u32 = 1479;
pub const SUB_CENTER_X: u32 = 540;
pub const SUB_CENTER_Y: u32 = 1288;

fn default_logo_scale_pct() -> u32 {
    100
}

fn default_tag_style() -> TextStyleConfig {
    TextStyleConfig::new("DejaVu Sans", 64, "bold_italic")
}

fn default_title_style() -> TextStyleConfig {
    TextStyleConfig::new("DejaVu Sans", 50, "bold_italic")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandedCardConfig {
    pub org_name: String,
    pub logo_path: Option<String>,
    pub bg_image_path: Option<String>,
    pub bg_color: String,
    pub bg_wave_color: String,
    pub tag_text: String,
    pub episode_title: String,
    pub accent_color: String,
    #[serde(default = "default_logo_scale_pct")]
    pub logo_scale_pct: u32,
    #[serde(default = "default_tag_style")]
    pub tag_style: TextStyleConfig,
    #[serde(default = "default_title_style")]
    pub title_style: TextStyleConfig,
}

impl Default for BrandedCardConfig {
    fn default() -> Self {
        Self {
            org_name: "God-First Generation".to_string(),
            logo_path: None,
            bg_image_path: None,
            bg_color: "#12601F".to_string(),
            bg_wave_color: "#0C4816".to_string(),
            tag_text: "#MRG1010 - EPISODE 1".to_string(),
            episode_title: "EPISODE TITLE".to_string(),
            accent_color: "#12601F".to_string(),
            logo_scale_pct: default_logo_scale_pct(),
            tag_style: default_tag_style(),
            title_style: default_title_style(),
        }
    }
}

pub const DEFAULT_SVG_TEMPLATE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
  <defs>
    <linearGradient id="primaryGradient" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#1A1B26" stop-opacity="0.95"/>
      <stop offset="100%" stop-color="#13141F" stop-opacity="0.98"/>
    </linearGradient>
    <linearGradient id="accentGradient" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="#4F46E5"/>
      <stop offset="50%" stop-color="#06B6D4"/>
      <stop offset="100%" stop-color="#10B981"/>
    </linearGradient>
    <filter id="shadow" x="-5%" y="-5%" width="115%" height="120%" filterUnits="userSpaceOnUse">
      <feDropShadow dx="0" dy="12" stdDeviation="16" flood-color="#000000" flood-opacity="0.45"/>
    </filter>
  </defs>

  <!-- Lower Third Container (Bottom-Left Broadcast Alignment) -->
  <g transform="translate(120, 840)" filter="url(#shadow)">
    <!-- Accent Color Glow Bar -->
    <rect x="0" y="0" width="6" height="120" rx="3" fill="url(#accentGradient)"/>

    <!-- Main Card Body -->
    <rect x="14" y="0" width="680" height="120" rx="12" fill="url(#primaryGradient)" stroke="#2E3048" stroke-width="1.5"/>

    <!-- Series Pill Tag -->
    <rect x="36" y="16" width="160" height="24" rx="6" fill="#24283B"/>
    <text x="46" y="32" font-family="DejaVu Sans, Segoe UI, Roboto, Helvetica, Arial, sans-serif" font-size="11" font-weight="700" fill="#38BDF8" letter-spacing="1.5">
      {{SERIES_NAME}}
    </text>

    <!-- Speaker Name -->
    <text x="36" y="74" font-family="DejaVu Sans, Segoe UI, Roboto, Helvetica, Arial, sans-serif" font-size="30" font-weight="800" fill="#FFFFFF" letter-spacing="0.5">
      {{SPEAKER_NAME}}
    </text>

    <!-- Speaker Title / Role -->
    <text x="36" y="102" font-family="DejaVu Sans, Segoe UI, Roboto, Helvetica, Arial, sans-serif" font-size="16" font-weight="500" fill="#94A3B8">
      {{SPEAKER_TITLE}}
    </text>

    <!-- Right-side Accent Geometric Element -->
    <circle cx="650" cy="60" r="18" fill="#1E293B" opacity="0.8"/>
    <circle cx="650" cy="60" r="8" fill="url(#accentGradient)"/>
  </g>
</svg>
"##;

pub struct AssetGenerator {
    pub template_path: Option<PathBuf>,
}

impl Default for AssetGenerator {
    fn default() -> Self {
        Self {
            template_path: Some(PathBuf::from("templates/lower_third_template.svg")),
        }
    }
}

impl AssetGenerator {
    pub fn new<P: AsRef<Path>>(template_path: Option<P>) -> Self {
        Self {
            template_path: template_path.map(|p| p.as_ref().to_path_buf()),
        }
    }

    pub fn get_template_content(&self) -> String {
        if let Some(ref path) = self.template_path {
            if path.exists() {
                if let Ok(content) = fs::read_to_string(path) {
                    return content;
                }
            }
        }
        DEFAULT_SVG_TEMPLATE.to_string()
    }

    pub fn render_lower_third<P: AsRef<Path>>(
        &self,
        speaker_name: &str,
        speaker_title: &str,
        output_png_path: P,
        series_name: &str,
        episode_title: &str,
    ) -> Result<PathBuf> {
        let svg_template = self.get_template_content();

        let populated_svg = svg_template
            .replace("{{SPEAKER_NAME}}", &html_escape(speaker_name))
            .replace("{{SPEAKER_TITLE}}", &html_escape(speaker_title))
            .replace("{{SERIES_NAME}}", &html_escape(&series_name.to_uppercase()))
            .replace("{{EPISODE_TITLE}}", &html_escape(episode_title));

        render_svg_to_png(&populated_svg, 1920, 1080, output_png_path)
    }
}

/// Renders an SVG string to a PNG file using cached system fonts.
pub fn render_svg_to_png<P: AsRef<Path>>(
    svg_content: &str,
    width: u32,
    height: u32,
    output_png_path: P,
) -> Result<PathBuf> {
    let out_path = output_png_path.as_ref().to_path_buf();
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let opt = Options::default();
    let rtree = Tree::from_str(svg_content, &opt, &FONT_DB)
        .map_err(|e| anyhow!("SVG parse error: {}", e))?;

    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| anyhow!("Failed to allocate Pixmap {}x{}", width, height))?;

    let tree_size = rtree.size();
    let sx = width as f32 / tree_size.width();
    let sy = height as f32 / tree_size.height();
    let transform = tiny_skia::Transform::from_scale(sx, sy);

    resvg::render(&rtree, transform, &mut pixmap.as_mut());

    pixmap.save_png(&out_path)?;
    Ok(out_path)
}

/// Splits a long title into 1 or 2 balanced uppercase lines so it stays inside 1080px cleanly.
fn wrap_title_lines(title: &str, max_chars: usize) -> Vec<String> {
    let upper = title.trim().to_uppercase();
    if upper.chars().count() <= max_chars {
        return vec![upper];
    }
    let words: Vec<&str> = upper.split_whitespace().collect();
    if words.len() <= 1 {
        return vec![upper];
    }
    let total_len: usize = upper.chars().count();
    let target = total_len / 2;
    let mut line1 = String::new();
    let mut split_idx = 0;
    for (i, w) in words.iter().enumerate() {
        if !line1.is_empty() && (line1.len() + 1 + w.len()) > target + 4 && i > 0 {
            split_idx = i;
            break;
        }
        if !line1.is_empty() {
            line1.push(' ');
        }
        line1.push_str(w);
        split_idx = i + 1;
    }
    let line2 = words[split_idx..].join(" ");
    if line2.is_empty() {
        vec![line1]
    } else {
        vec![line1, line2]
    }
}

/// Generates the 1080x1920 Branded Short Card SVG matching the GFG vertical card layout:
/// - Forest-green organic wave background (or custom uploaded background image)
/// - Organization logo (PNG/JPG/SVG) or fallback wordmark centered at top
/// - Bold italic episode tag (`#MRG1010 - EPISODE 4`) above the card
/// - Crisp white Polaroid card (thin border for video on top + generous white subtitle area below)
/// - Bold italic uppercase Episode Title centered below the card
pub fn build_branded_short_card_svg(config: &BrandedCardConfig) -> String {
    let bg_color = if config.bg_color.trim().is_empty() {
        "#12601F"
    } else {
        config.bg_color.trim()
    };
    let wave_color = if config.bg_wave_color.trim().is_empty() {
        "#0C4816"
    } else {
        config.bg_wave_color.trim()
    };

    // Background layer: custom image if valid path provided, else GFG organic wave vector pattern
    let bg_layer = if let Some(ref bg_p) = config.bg_image_path {
        if !bg_p.trim().is_empty() && Path::new(bg_p).exists() {
            if let Ok(data_uri) = read_image_file_as_data_url(bg_p) {
                format!(
                    r#"<rect width="1080" height="1920" fill="{bg}"/>
  <image href="{uri}" x="0" y="0" width="1080" height="1920" preserveAspectRatio="xMidYMid slice"/>"#,
                    bg = html_escape(bg_color),
                    uri = data_uri
                )
            } else {
                default_organic_wave_bg(bg_color, wave_color)
            }
        } else {
            default_organic_wave_bg(bg_color, wave_color)
        }
    } else {
        default_organic_wave_bg(bg_color, wave_color)
    };

    // Top logo layer: custom PNG/JPG/SVG file if provided, else clean white circular emblem + stacked org wordmark
    // Base footprint at 100% scale matches sample: 540x112 centered at (540, 247)
    let logo_scale = (config.logo_scale_pct.clamp(60, 150) as f64) / 100.0;
    let logo_w = 540.0 * logo_scale;
    let logo_h = 112.0 * logo_scale;
    let logo_x = 540.0 - logo_w / 2.0;
    let logo_y = 247.0 - logo_h / 2.0;

    let logo_layer = if let Some(ref logo_p) = config.logo_path {
        if !logo_p.trim().is_empty() && Path::new(logo_p).exists() {
            if let Ok(data_uri) = read_image_file_as_data_url(logo_p) {
                format!(
                    r#"<image href="{uri}" x="{lx:.1}" y="{ly:.1}" width="{lw:.1}" height="{lh:.1}" preserveAspectRatio="xMidYMid meet"/>"#,
                    uri = data_uri,
                    lx = logo_x,
                    ly = logo_y,
                    lw = logo_w,
                    lh = logo_h,
                )
            } else {
                default_org_wordmark(&config.org_name, logo_scale)
            }
        } else {
            default_org_wordmark(&config.org_name, logo_scale)
        }
    } else {
        default_org_wordmark(&config.org_name, logo_scale)
    };

    // Episode tag (`#MRG1010 - EPISODE 4`) — matched to sample (y=437..484, mint-white #D4EFD4)
    let tag_upper = config.tag_text.trim().to_uppercase();
    let tag_base_fs = config.tag_style.font_size.clamp(28, 92);
    let tag_font_size = if tag_upper.chars().count() > 26 {
        (tag_base_fs as f64 * 0.85).round() as u32
    } else {
        tag_base_fs
    };
    let tag_ff = html_escape(&config.tag_style.svg_font_family());
    let (tag_fw, tag_fs_style) = config.tag_style.svg_weight_and_style();

    // Bottom Episode Title (auto-wrapped to 1 or 2 crisp lines, positioned ~87px below card bottom y=1479)
    let title_lines = wrap_title_lines(&config.episode_title, 30);
    let title_base_fs = config.title_style.font_size.clamp(24, 76);
    let title_font_size = if title_lines.len() == 1 {
        if title_lines[0].chars().count() > 26 {
            (title_base_fs as f64 * 0.90).round() as u32
        } else {
            title_base_fs
        }
    } else {
        (title_base_fs as f64 * 0.84).round() as u32
    };
    let title_ff = html_escape(&config.title_style.svg_font_family());
    let (title_fw, title_fs_style) = config.title_style.svg_weight_and_style();

    let title_svg = if title_lines.len() == 1 {
        format!(
            r##"<text x="540" y="1600" text-anchor="middle" font-family="{ff}" font-size="{fs}" font-weight="{fw}" font-style="{fst}" fill="#D4EFD4" letter-spacing="1.8">{t}</text>"##,
            ff = title_ff,
            fs = title_font_size,
            fw = title_fw,
            fst = title_fs_style,
            t = html_escape(&title_lines[0])
        )
    } else {
        format!(
            r##"<text x="540" y="1586" text-anchor="middle" font-family="{ff}" font-size="{fs}" font-weight="{fw}" font-style="{fst}" fill="#D4EFD4" letter-spacing="1.6">{t1}</text>
  <text x="540" y="1640" text-anchor="middle" font-family="{ff}" font-size="{fs}" font-weight="{fw}" font-style="{fst}" fill="#D4EFD4" letter-spacing="1.6">{t2}</text>"##,
            ff = title_ff,
            fs = title_font_size,
            fw = title_fw,
            fst = title_fs_style,
            t1 = html_escape(&title_lines[0]),
            t2 = html_escape(&title_lines[1]),
        )
    };

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <!-- 1. Branded Background -->
  {bg_layer}

  <!-- 2. Top Organization Logo -->
  {logo_layer}

  <!-- 3. Top Episode Number Tag -->
  <text x="540" y="482" text-anchor="middle" font-family="{tag_ff}" font-size="{tag_fs}" font-weight="{tag_fw}" font-style="{tag_fst}" fill="#D4EFD4" letter-spacing="2.2">{tag}</text>

  <!-- 4. Seamless Center White Card (Thin Video Border + Generous Subtitle Box) -->
  <rect x="{cx}" y="{cy}" width="{cw}" height="{ch}" rx="2" fill="#F4F4F0"/>
  <!-- Video placeholder dark matte inside thin white border -->
  <rect x="{vx}" y="{vy}" width="{vw}" height="{vh}" fill="#14181F"/>

  <!-- 5. Bottom Episode Title -->
  {title_svg}
</svg>
"##,
        w = CARD_WIDTH,
        h = CARD_HEIGHT,
        bg_layer = bg_layer,
        logo_layer = logo_layer,
        tag_ff = tag_ff,
        tag_fs = tag_font_size,
        tag_fw = tag_fw,
        tag_fst = tag_fs_style,
        tag = html_escape(&tag_upper),
        cx = CARD_OUTER_X,
        cy = CARD_OUTER_Y,
        cw = CARD_OUTER_W,
        ch = CARD_OUTER_H,
        vx = VIDEO_SLOT_X,
        vy = VIDEO_SLOT_Y,
        vw = VIDEO_SLOT_W,
        vh = VIDEO_SLOT_H,
        title_svg = title_svg,
    )
}

fn default_organic_wave_bg(bg_color: &str, wave_color: &str) -> String {
    format!(
        r#"<rect width="1080" height="1920" fill="{bg}"/>
  <g fill="none" stroke="{wave}" stroke-width="76" stroke-linecap="round" opacity="0.65">
    <path d="M -80 90 C 120 -40, 260 220, 460 110 S 780 -30, 1140 160"/>
    <path d="M -100 320 C 160 190, 310 430, 560 310 S 880 180, 1160 360"/>
    <path d="M -60 560 C 180 440, 360 680, 620 520 S 940 420, 1180 610"/>
    <path d="M -100 1560 C 140 1440, 300 1720, 560 1590 S 880 1460, 1160 1650"/>
    <path d="M -80 1810 C 160 1690, 360 1940, 640 1800 S 920 1680, 1160 1860"/>
  </g>
  <g fill="{wave}" opacity="0.45">
    <circle cx="130" cy="190" r="105"/>
    <circle cx="960" cy="270" r="130"/>
    <circle cx="920" cy="1720" r="145"/>
    <circle cx="170" cy="1760" r="120"/>
  </g>"#,
        bg = html_escape(bg_color),
        wave = html_escape(wave_color),
    )
}

fn default_org_wordmark(org_name: &str, scale: f64) -> String {
    let trimmed = if org_name.trim().is_empty() {
        "God-First Generation"
    } else {
        org_name.trim()
    };
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let (line1, line2) = if parts.len() >= 2 {
        let mid = parts.len() / 2;
        (parts[..mid].join(" "), parts[mid..].join(" "))
    } else {
        (trimmed.to_string(), String::new())
    };

    if line2.is_empty() {
        format!(
            r##"<g transform="translate(540, 247) scale({s:.3})">
    <text x="0" y="18" text-anchor="middle" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="56" font-weight="800" fill="#FFFFFF">{l1}</text>
  </g>"##,
            s = scale,
            l1 = html_escape(&line1)
        )
    } else {
        // Total visual footprint ~520x110 centered around (540, 247) at scale=1.0
        format!(
            r##"<g transform="translate(540, 247) scale({s:.3}) translate(-255, -55)">
    <circle cx="54" cy="55" r="53" fill="#FFFFFF"/>
    <circle cx="54" cy="55" r="44" fill="none" stroke="#12601F" stroke-width="5"/>
    <path d="M54 90 L54 38 M54 60 L34 44 M54 54 L74 38 M54 42 L41 29 M54 42 L67 29" stroke="#12601F" stroke-width="6" stroke-linecap="round"/>
    <text x="132" y="50" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="50" font-weight="800" fill="#FFFFFF">{l1}</text>
    <text x="132" y="100" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="50" font-weight="800" fill="#FFFFFF">{l2}</text>
  </g>"##,
            s = scale,
            l1 = html_escape(&line1),
            l2 = html_escape(&line2),
        )
    }
}

/// Renders the 1080x1920 Branded Short Card background PNG to disk via pure-Rust `resvg`.
pub fn render_branded_short_card_png<P: AsRef<Path>>(
    config: &BrandedCardConfig,
    output_png_path: P,
) -> Result<PathBuf> {
    let svg = build_branded_short_card_svg(config);
    render_svg_to_png(&svg, CARD_WIDTH, CARD_HEIGHT, output_png_path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayPlacement {
    SpeakerLowerLeft,
    CenteredCallout,
}

/// Builds a transparent 1920x1080 SVG using the official blank GFG Speaker Lower-Third PNG
/// (`768x144`) scaled cleanly into the broadcast lower-left safe zone with adjustable typography.
pub fn build_gfg_speaker_lower_third_svg(
    speaker_name: &str,
    speaker_role: &str,
    name_style: Option<&TextStyleConfig>,
    role_style: Option<&TextStyleConfig>,
) -> String {
    let name = if speaker_name.trim().is_empty() {
        "Joseph Mayaki"
    } else {
        speaker_name.trim()
    };
    let role = if speaker_role.trim().is_empty() {
        "CONVENER".to_string()
    } else {
        speaker_role.trim().to_uppercase()
    };

    let def_name = TextStyleConfig::new("DejaVu Sans", 38, "bold");
    let def_role = TextStyleConfig::new("DejaVu Sans", 19, "bold");
    let ns = name_style.unwrap_or(&def_name);
    let rs = role_style.unwrap_or(&def_role);

    let name_fs = ns.font_size.clamp(18, 56);
    let role_fs = rs.font_size.clamp(11, 28);
    let (n_fw, n_fst) = ns.svg_weight_and_style();
    let (r_fw, r_fst) = rs.svg_weight_and_style();

    // Official blank PNG is 768x144 -> scaled 1.25x = 960x180 placed at (84, 842)
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
  <g transform="translate(84, 842) scale(1.25)">
    <image href="{bg_uri}" x="0" y="0" width="768" height="144"/>
    <text x="176" y="68" font-family="{n_ff}" font-size="{name_fs}" font-weight="{n_fw}" font-style="{n_fst}" fill="#0A0A0A" letter-spacing="0.5">{name}</text>
    <text x="176" y="130" font-family="{r_ff}" font-size="{role_fs}" font-weight="{r_fw}" font-style="{r_fst}" fill="#FFFFFF" letter-spacing="4.0">{role}</text>
  </g>
</svg>
"##,
        bg_uri = BLANK_SPEAKER_LT_DATA_URI.as_str(),
        n_ff = html_escape(&ns.svg_font_family()),
        name_fs = name_fs,
        n_fw = n_fw,
        n_fst = n_fst,
        r_ff = html_escape(&rs.svg_font_family()),
        role_fs = role_fs,
        r_fw = r_fw,
        r_fst = r_fst,
        name = html_escape(name),
        role = html_escape(&role),
    )
}

/// Renders the GFG Speaker Lower-Third PNG (1920x1080 transparent) using the official blank template.
pub fn render_gfg_speaker_lower_third_png<P: AsRef<Path>>(
    speaker_name: &str,
    speaker_role: &str,
    name_style: Option<&TextStyleConfig>,
    role_style: Option<&TextStyleConfig>,
    output_png_path: P,
) -> Result<PathBuf> {
    let svg = build_gfg_speaker_lower_third_svg(speaker_name, speaker_role, name_style, role_style);
    render_svg_to_png(&svg, 1920, 1080, output_png_path)
}

/// Builds a transparent 1920x1080 SVG using the official blank GFG Centered Callout Banner PNG
/// (`906x120`) scaled cleanly into the bottom-center safe zone with adjustable typography.
pub fn build_gfg_callout_banner_svg(
    callout_text: &str,
    text_style: Option<&TextStyleConfig>,
) -> String {
    let text = if callout_text.trim().is_empty() {
        "godfirstgeneration.org/community"
    } else {
        callout_text.trim()
    };
    let def_co = TextStyleConfig::new("DejaVu Sans", 35, "bold");
    let cs = text_style.unwrap_or(&def_co);
    let fs = cs.font_size.clamp(16, 52);
    let (fw, fst) = cs.svg_weight_and_style();

    // Official blank PNG is 906x120 -> scaled 1.25x = 1132.5x150, centered at x=393.75, y=866
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
  <g transform="translate(393.75, 866) scale(1.25)">
    <image href="{bg_uri}" x="0" y="0" width="906" height="120"/>
    <text x="453" y="49" text-anchor="middle" font-family="{ff}" font-size="{fs}" font-weight="{fw}" font-style="{fst}" fill="#0A0A0A" letter-spacing="0.4">{text}</text>
  </g>
</svg>
"##,
        bg_uri = BLANK_CALLOUT_BANNER_DATA_URI.as_str(),
        ff = html_escape(&cs.svg_font_family()),
        fs = fs,
        fw = fw,
        fst = fst,
        text = html_escape(text),
    )
}

/// Renders the centered GFG Callout Banner PNG (1920x1080 transparent) using the official blank template.
pub fn render_gfg_callout_banner_png<P: AsRef<Path>>(
    callout_text: &str,
    text_style: Option<&TextStyleConfig>,
    output_png_path: P,
) -> Result<PathBuf> {
    let svg = build_gfg_callout_banner_svg(callout_text, text_style);
    render_svg_to_png(&svg, 1920, 1080, output_png_path)
}

/// Positions any user-supplied transparent PNG overlay cleanly onto a 1920x1080 transparent canvas
/// in either the Lower-Left speaker safe zone or Bottom-Center callout safe zone.
pub fn render_custom_overlay_png<P: AsRef<Path>>(
    custom_image_path: &str,
    placement: OverlayPlacement,
    output_png_path: P,
) -> Result<PathBuf> {
    let data_uri = read_image_file_as_data_url(custom_image_path)?;
    let (x, y, w, h, preserve) = match placement {
        OverlayPlacement::SpeakerLowerLeft => (78, 825, 1140, 195, "xMinYMid meet"),
        OverlayPlacement::CenteredCallout => (240, 845, 1440, 175, "xMidYMid meet"),
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
  <image href="{uri}" x="{x}" y="{y}" width="{w}" height="{h}" preserveAspectRatio="{preserve}"/>
</svg>"##,
        uri = data_uri,
        x = x,
        y = y,
        w = w,
        h = h,
        preserve = preserve,
    );
    render_svg_to_png(&svg, 1920, 1080, output_png_path)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_asset_generator_render_png() {
        let tmp = tempdir().unwrap();
        let out_png = tmp.path().join("lower_third.png");

        let gen = AssetGenerator::default();
        let rendered = gen
            .render_lower_third(
                "Dr. John Doe",
                "Senior AI Engineer",
                &out_png,
                "Webinar Series",
                "Deep Learning 101",
            )
            .unwrap();

        assert!(rendered.exists());
        assert!(fs::metadata(&rendered).unwrap().len() > 1000);
    }

    #[test]
    fn test_render_branded_short_card_png() {
        let tmp = tempdir().unwrap();
        let out_png = tmp.path().join("branded_card.png");

        let cfg = BrandedCardConfig {
            org_name: "God-First Generation".into(),
            tag_text: "#MRG1010 - EPISODE 4".into(),
            episode_title: "LEARNING WITHOUT COMMITMENT".into(),
            ..Default::default()
        };

        let rendered = render_branded_short_card_png(&cfg, &out_png).unwrap();
        assert!(rendered.exists());
        assert!(fs::metadata(&rendered).unwrap().len() > 10_000);
    }

    #[test]
    fn test_render_gfg_speaker_lower_third_and_callout_png() {
        let tmp = tempdir().unwrap();
        let lt_png = tmp.path().join("speaker_lt.png");
        let callout_png = tmp.path().join("callout.png");

        let custom_name = TextStyleConfig::new("DejaVu Sans", 42, "bold_italic");
        let custom_role = TextStyleConfig::new("DejaVu Sans", 20, "normal");
        let rendered_lt = render_gfg_speaker_lower_third_png(
            "Joseph Mayaki",
            "CONVENER",
            Some(&custom_name),
            Some(&custom_role),
            &lt_png,
        )
        .unwrap();
        assert!(rendered_lt.exists());
        assert!(fs::metadata(&rendered_lt).unwrap().len() > 5_000);

        let custom_co = TextStyleConfig::new("DejaVu Sans", 34, "italic");
        let rendered_co = render_gfg_callout_banner_png(
            "godfirstgeneration.org/community",
            Some(&custom_co),
            &callout_png,
        )
        .unwrap();
        assert!(rendered_co.exists());
        assert!(fs::metadata(&rendered_co).unwrap().len() > 5_000);
        assert!(!list_available_font_families().is_empty());
    }
}
