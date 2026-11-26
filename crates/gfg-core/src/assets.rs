use anyhow::{anyhow, Result};
use resvg::tiny_skia;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use usvg::{fontdb, Options, Tree};

use crate::media::read_image_file_as_data_url;

// Cached system font database — avoids ~10s font reload on every PNG render!
static FONT_DB: LazyLock<fontdb::Database> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    db
});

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

    // Episode tag (`#MRG1010 - EPISODE 4`) — matched to sample (y=437..484, bold italic mint-white #D4EFD4)
    let tag_upper = config.tag_text.trim().to_uppercase();
    let tag_font_size = if tag_upper.chars().count() > 26 { 54 } else { 64 };

    // Bottom Episode Title (auto-wrapped to 1 or 2 crisp lines, positioned ~87px below card bottom y=1479)
    let title_lines = wrap_title_lines(&config.episode_title, 30);
    let title_font_size = if title_lines.len() == 1 {
        if title_lines[0].chars().count() > 26 {
            46
        } else {
            50
        }
    } else {
        42
    };
    let title_svg = if title_lines.len() == 1 {
        format!(
            r##"<text x="540" y="1600" text-anchor="middle" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="{fs}" font-weight="700" font-style="italic" fill="#D4EFD4" letter-spacing="1.8">{t}</text>"##,
            fs = title_font_size,
            t = html_escape(&title_lines[0])
        )
    } else {
        format!(
            r##"<text x="540" y="1586" text-anchor="middle" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="{fs}" font-weight="700" font-style="italic" fill="#D4EFD4" letter-spacing="1.6">{t1}</text>
  <text x="540" y="1640" text-anchor="middle" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="{fs}" font-weight="700" font-style="italic" fill="#D4EFD4" letter-spacing="1.6">{t2}</text>"##,
            fs = title_font_size,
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
  <text x="540" y="482" text-anchor="middle" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="{tag_fs}" font-weight="700" font-style="italic" fill="#D4EFD4" letter-spacing="2.2">{tag}</text>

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
        tag_fs = tag_font_size,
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

/// Builds a transparent 1920x1080 SVG for the GFG gold-and-green Speaker Lower-Third
/// (matching Attachment 1: circular gold-ringed tree badge + sweeping curved white banner + forest-green role pill).
pub fn build_gfg_speaker_lower_third_svg(
    speaker_name: &str,
    speaker_role: &str,
    logo_path: Option<&str>,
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

    let name_len = name.chars().count();
    let name_fs: u32 = if name_len > 26 {
        38
    } else if name_len > 20 {
        44
    } else {
        50
    };
    // Dynamically size banner width to comfortably hold the name with generous right sweep
    let bar_w: f64 = ((245.0 + (name_len as f64) * (name_fs as f64) * 0.62) + 210.0).clamp(900.0, 1320.0);
    let role_w: f64 = ((role.chars().count() as f64) * 30.0 + 310.0).clamp(540.0, bar_w - 140.0);

    // Optional embedded logo inside the circular badge (fallback: crisp white GFG tree)
    let badge_inner = if let Some(lp) = logo_path {
        if !lp.trim().is_empty() && Path::new(lp).exists() {
            if let Ok(uri) = read_image_file_as_data_url(lp) {
                format!(
                    r##"<clipPath id="badgeClip"><circle cx="84" cy="84" r="65"/></clipPath>
    <image href="{uri}" x="19" y="19" width="130" height="130" clip-path="url(#badgeClip)" preserveAspectRatio="xMidYMid slice"/>"##,
                    uri = uri
                )
            } else {
                gfg_tree_emblem_svg()
            }
        } else {
            gfg_tree_emblem_svg()
        }
    } else {
        gfg_tree_emblem_svg()
    };

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
  <g transform="translate(88, 842)">
    <!-- Bottom forest-green role pill with layered metallic gold sweep -->
    <path d="M 122 114 L {r_out} 114 C {r_out_c} 114, {r_out_c2} 162, {r_out_b} 162 L 122 162 Z" fill="#C59D47"/>
    <path d="M 122 114 L {r_mid} 114 C {r_mid_c} 114, {r_mid_c2} 162, {r_mid_b} 162 L 122 162 Z" fill="#8A6A28"/>
    <path d="M 122 114 L {r_in} 114 C {r_in_c} 114, {r_in_c2} 162, {r_in_b} 162 L 122 162 Z" fill="#185A2A"/>

    <!-- Sleek black horizontal accent rail below white banner -->
    <rect x="128" y="113" width="{rail_w}" height="10" fill="#111111"/>
    <rect x="{rail_cap}" y="113" width="18" height="10" fill="#8A6A28"/>
    <rect x="{rail_cap2}" y="113" width="8" height="10" fill="#C59D47"/>

    <!-- Main sweeping white banner with layered metallic gold borders -->
    <path d="M 134 14 L {b_out} 14 C {b_out_c1} 14, {b_out_c2} 114, {b_out_b} 114 L 134 114 Z" fill="#C59D47"/>
    <path d="M 134 14 L {b_mid} 14 C {b_mid_c1} 14, {b_mid_c2} 114, {b_mid_b} 114 L 134 114 Z" fill="#7D5E20"/>
    <path d="M 134 21 L {b_in} 21 C {b_in_c1} 21, {b_in_c2} 107, {b_in_b} 107 L 134 107 Z" fill="#FFFFFF"/>

    <!-- Inner gold accent rule inside white banner -->
    <rect x="172" y="92" width="{inner_rule}" height="6" rx="3" fill="#C89F48"/>

    <!-- Speaker Name & Role -->
    <text x="206" y="76" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="{name_fs}" font-weight="700" fill="#111111" letter-spacing="0.8">{name}</text>
    <text x="208" y="150" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="27" font-weight="600" fill="#FFFFFF" letter-spacing="5.5">{role}</text>

    <!-- Left Circular Gold-Ringed Emblem -->
    <circle cx="84" cy="84" r="82" fill="#C59D47"/>
    <circle cx="84" cy="84" r="66" fill="#185A2A"/>
    {badge_inner}
  </g>
</svg>
"##,
        r_out = role_w + 18.0,
        r_out_c = role_w + 12.0,
        r_out_c2 = role_w - 6.0,
        r_out_b = role_w - 32.0,
        r_mid = role_w + 8.0,
        r_mid_c = role_w + 2.0,
        r_mid_c2 = role_w - 16.0,
        r_mid_b = role_w - 42.0,
        r_in = role_w - 4.0,
        r_in_c = role_w - 10.0,
        r_in_c2 = role_w - 28.0,
        r_in_b = role_w - 52.0,
        rail_w = (bar_w - 220.0).max(480.0),
        rail_cap = (128.0 + (bar_w - 220.0).max(480.0)),
        rail_cap2 = (128.0 + (bar_w - 220.0).max(480.0) + 18.0),
        b_out = bar_w,
        b_out_c1 = bar_w + 16.0,
        b_out_c2 = bar_w - 30.0,
        b_out_b = bar_w - 108.0,
        b_mid = bar_w - 14.0,
        b_mid_c1 = bar_w + 2.0,
        b_mid_c2 = bar_w - 44.0,
        b_mid_b = bar_w - 122.0,
        b_in = bar_w - 30.0,
        b_in_c1 = bar_w - 18.0,
        b_in_c2 = bar_w - 56.0,
        b_in_b = bar_w - 130.0,
        inner_rule = (bar_w - 320.0).max(420.0),
        name_fs = name_fs,
        name = html_escape(name),
        role = html_escape(&role),
        badge_inner = badge_inner,
    )
}

fn gfg_tree_emblem_svg() -> String {
    r##"<g fill="none" stroke="#FFFFFF" stroke-linecap="round" stroke-linejoin="round">
      <!-- Trunk -->
      <path d="M84 120 L84 54" stroke-width="7"/>
      <!-- Roots -->
      <path d="M84 114 C75 124, 62 128, 48 130 M84 116 C78 128, 70 135, 62 139 M84 114 C93 124, 106 128, 120 130 M84 116 C90 128, 98 135, 106 139 M84 118 L84 142" stroke-width="3.6"/>
      <!-- Main branches -->
      <path d="M84 88 C68 82, 54 72, 44 58 M84 84 C100 78, 114 68, 124 54 M84 72 C70 62, 60 50, 56 38 M84 72 C98 62, 108 50, 112 38 M84 58 L74 36 M84 58 L94 36" stroke-width="4.2"/>
    </g>
    <g fill="#FFFFFF">
      <circle cx="84" cy="30" r="6"/><circle cx="67" cy="34" r="5.5"/><circle cx="101" cy="34" r="5.5"/>
      <circle cx="52" cy="44" r="5.5"/><circle cx="116" cy="44" r="5.5"/>
      <circle cx="40" cy="59" r="5"/><circle cx="128" cy="59" r="5"/>
      <circle cx="46" cy="74" r="4.8"/><circle cx="122" cy="74" r="4.8"/>
      <circle cx="63" cy="52" r="5"/><circle cx="105" cy="52" r="5"/>
      <circle cx="75" cy="45" r="4.8"/><circle cx="93" cy="45" r="4.8"/>
      <circle cx="56" cy="64" r="4.5"/><circle cx="112" cy="64" r="4.5"/>
    </g>"##
        .to_string()
}

/// Renders the GFG gold-and-green Speaker Lower-Third PNG (1920x1080 transparent).
pub fn render_gfg_speaker_lower_third_png<P: AsRef<Path>>(
    speaker_name: &str,
    speaker_role: &str,
    logo_path: Option<&str>,
    output_png_path: P,
) -> Result<PathBuf> {
    let svg = build_gfg_speaker_lower_third_svg(speaker_name, speaker_role, logo_path);
    render_svg_to_png(&svg, 1920, 1080, output_png_path)
}

/// Builds a transparent 1920x1080 SVG for the centered GFG gold-and-green Info / Link Callout Banner
/// (matching Attachment 3: symmetric curved white-and-gold bowl banner + centered forest-green bottom tab).
pub fn build_gfg_callout_banner_svg(callout_text: &str) -> String {
    let text = if callout_text.trim().is_empty() {
        "godfirstgeneration.org/community"
    } else {
        callout_text.trim()
    };
    let len = text.chars().count();
    let fs: u32 = if len > 46 {
        32
    } else if len > 36 {
        38
    } else {
        44
    };
    // Total symmetric banner width centered at x=960
    let w: f64 = ((len as f64) * (fs as f64) * 0.60 + 280.0).clamp(860.0, 1520.0);
    let left = (1920.0 - w) / 2.0;
    let right = left + w;
    let tab_w = (w * 0.42).clamp(380.0, 620.0);
    let tab_l = 960.0 - tab_w / 2.0;
    let tab_r = 960.0 + tab_w / 2.0;
    let rail_w = (w * 0.68).clamp(560.0, 1060.0);
    let rail_l = 960.0 - rail_w / 2.0;
    let rule_w = (w - 230.0).max(520.0);
    let rule_l = 960.0 - rule_w / 2.0;

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
  <g transform="translate(0, 868)">
    <!-- Bottom centered forest-green curved tab with layered metallic gold rim -->
    <path d="M {tl_o} 102 L {tr_o} 102 C {tr_o} 138, {tr_oi} 152, {tr_ob} 152 L {tl_ob} 152 C {tl_oi} 152, {tl_o} 138, {tl_o} 102 Z" fill="#C59D47"/>
    <path d="M {tl_m} 102 L {tr_m} 102 C {tr_m} 134, {tr_mi} 148, {tr_mb} 148 L {tl_mb} 148 C {tl_mi} 148, {tl_m} 134, {tl_m} 102 Z" fill="#8A6A28"/>
    <path d="M {tl_i} 102 L {tr_i} 102 C {tr_i} 130, {tr_ii} 144, {tr_ib} 144 L {tl_ib} 144 C {tl_ii} 144, {tl_i} 130, {tl_i} 102 Z" fill="#185A2A"/>

    <!-- Centered black accent rail with metallic gold tips -->
    <rect x="{rail_l}" y="100" width="{rail_w}" height="10" fill="#111111"/>
    <rect x="{rail_cap_l}" y="100" width="14" height="10" fill="#A88438"/>
    <rect x="{rail_cap_r}" y="100" width="14" height="10" fill="#A88438"/>

    <!-- Symmetric curved white banner with 3-tier metallic gold border -->
    <path d="M {l} 4 L {r} 4 C {r} 66, {r_c1} 102, {r_b} 102 L {l_b} 102 C {l_c1} 102, {l} 66, {l} 4 Z" fill="#C59D47"/>
    <path d="M {l2} 4 L {r2} 4 C {r2} 62, {r2_c1} 98, {r2_b} 98 L {l2_b} 98 C {l2_c1} 98, {l2} 62, {l2} 4 Z" fill="#7D5E20"/>
    <path d="M {l3} 10 L {r3} 10 C {r3} 58, {r3_c1} 92, {r3_b} 92 L {l3_b} 92 C {l3_c1} 92, {l3} 58, {l3} 10 Z" fill="#FFFFFF"/>

    <!-- Inner gold underline -->
    <rect x="{rule_l}" y="80" width="{rule_w}" height="5.5" rx="2.75" fill="#C89F48"/>

    <!-- Centered Callout / URL Text -->
    <text x="960" y="64" text-anchor="middle" font-family="DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif" font-size="{fs}" font-weight="700" fill="#111111" letter-spacing="0.6">{text}</text>
  </g>
</svg>
"##,
        tl_o = tab_l - 14.0,
        tr_o = tab_r + 14.0,
        tr_oi = tab_r - 2.0,
        tr_ob = tab_r - 30.0,
        tl_ob = tab_l + 30.0,
        tl_oi = tab_l + 2.0,
        tl_m = tab_l - 6.0,
        tr_m = tab_r + 6.0,
        tr_mi = tab_r - 8.0,
        tr_mb = tab_r - 34.0,
        tl_mb = tab_l + 34.0,
        tl_mi = tab_l + 8.0,
        tl_i = tab_l + 4.0,
        tr_i = tab_r - 4.0,
        tr_ii = tab_r - 16.0,
        tr_ib = tab_r - 40.0,
        tl_ib = tab_l + 40.0,
        tl_ii = tab_l + 16.0,
        rail_l = rail_l,
        rail_w = rail_w,
        rail_cap_l = rail_l - 14.0,
        rail_cap_r = rail_l + rail_w,
        l = left,
        r = right,
        r_c1 = right - 26.0,
        r_b = right - 96.0,
        l_b = left + 96.0,
        l_c1 = left + 26.0,
        l2 = left + 16.0,
        r2 = right - 16.0,
        r2_c1 = right - 38.0,
        r2_b = right - 104.0,
        l2_b = left + 104.0,
        l2_c1 = left + 38.0,
        l3 = left + 32.0,
        r3 = right - 32.0,
        r3_c1 = right - 50.0,
        r3_b = right - 110.0,
        l3_b = left + 110.0,
        l3_c1 = left + 50.0,
        rule_l = rule_l,
        rule_w = rule_w,
        fs = fs,
        text = html_escape(text),
    )
}

/// Renders the centered GFG gold-and-green Callout Banner PNG (1920x1080 transparent).
pub fn render_gfg_callout_banner_png<P: AsRef<Path>>(
    callout_text: &str,
    output_png_path: P,
) -> Result<PathBuf> {
    let svg = build_gfg_callout_banner_svg(callout_text);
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

        let rendered_lt =
            render_gfg_speaker_lower_third_png("Joseph Mayaki", "CONVENER", None, &lt_png).unwrap();
        assert!(rendered_lt.exists());
        assert!(fs::metadata(&rendered_lt).unwrap().len() > 5_000);

        let rendered_co =
            render_gfg_callout_banner_png("godfirstgeneration.org/community", &callout_png)
                .unwrap();
        assert!(rendered_co.exists());
        assert!(fs::metadata(&rendered_co).unwrap().len() > 5_000);
    }
}
