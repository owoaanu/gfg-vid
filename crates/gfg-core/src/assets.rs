use anyhow::{anyhow, Result};
use resvg::tiny_skia;
use std::fs;
use std::path::{Path, PathBuf};
use usvg::{fontdb, Options, Tree};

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
    <text x="46" y="32" font-family="Segoe UI, Roboto, Helvetica, Arial, sans-serif" font-size="11" font-weight="700" fill="#38BDF8" letter-spacing="1.5">
      {{SERIES_NAME}}
    </text>

    <!-- Speaker Name -->
    <text x="36" y="74" font-family="Segoe UI, Roboto, Helvetica, Arial, sans-serif" font-size="30" font-weight="800" fill="#FFFFFF" letter-spacing="0.5">
      {{SPEAKER_NAME}}
    </text>

    <!-- Speaker Title / Role -->
    <text x="36" y="102" font-family="Segoe UI, Roboto, Helvetica, Arial, sans-serif" font-size="16" font-weight="500" fill="#94A3B8">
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

        let out_path = output_png_path.as_ref().to_path_buf();
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        // Initialize font database
        let mut fontdb = fontdb::Database::new();
        fontdb.load_system_fonts();

        let opt = Options::default();

        let rtree = Tree::from_str(&populated_svg, &opt, &fontdb)
            .map_err(|e| anyhow!("SVG parse error: {}", e))?;

        let width = 1920;
        let height = 1080;
        let mut pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| anyhow!("Failed to allocate Pixmap 1920x1080"))?;

        let tree_size = rtree.size();
        let sx = width as f32 / tree_size.width();
        let sy = height as f32 / tree_size.height();
        let transform = tiny_skia::Transform::from_scale(sx, sy);

        resvg::render(&rtree, transform, &mut pixmap.as_mut());

        pixmap.save_png(&out_path)?;
        Ok(out_path)
    }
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
        assert!(rendered.metadata().unwrap().len() > 100);
    }
}
