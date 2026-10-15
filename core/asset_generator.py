"""
Dynamic SVG Lower-Third and Branding Asset Generator.
Performs token substitution on vector templates and renders broadcast-grade transparent PNGs via CairoSVG.
"""

import html
from pathlib import Path
from typing import Optional
import cairosvg


DEFAULT_SVG_TEMPLATE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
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
    <text x="46" y="32" font-family="'Segoe UI', Roboto, Helvetica, Arial, sans-serif" font-size="11" font-weight="700" fill="#38BDF8" letter-spacing="1.5">
      {{SERIES_NAME}}
    </text>

    <!-- Speaker Name -->
    <text x="36" y="74" font-family="'Segoe UI', Roboto, Helvetica, Arial, sans-serif" font-size="30" font-weight="800" fill="#FFFFFF" letter-spacing="0.5">
      {{SPEAKER_NAME}}
    </text>

    <!-- Speaker Title / Role -->
    <text x="36" y="102" font-family="'Segoe UI', Roboto, Helvetica, Arial, sans-serif" font-size="16" font-weight="500" fill="#94A3B8">
      {{SPEAKER_TITLE}}
    </text>

    <!-- Right-side Accent Geometric Element -->
    <circle cx="650" cy="60" r="18" fill="#1E293B" opacity="0.8"/>
    <circle cx="650" cy="60" r="8" fill="url(#accentGradient)"/>
  </g>
</svg>
"""


class AssetGenerator:
    def __init__(self, template_path: Optional[str] = None):
        self.template_path = Path(template_path) if template_path else None

    def get_template_content(self) -> str:
        """Retrieves SVG template from disk, or falls back to built-in broadcast template."""
        if self.template_path and self.template_path.exists():
            with open(self.template_path, "r", encoding="utf-8") as f:
                return f.read()
        return DEFAULT_SVG_TEMPLATE

    def render_lower_third(
        self,
        speaker_name: str,
        speaker_title: str,
        output_png_path: str,
        series_name: str = "WEBINAR SERIES",
        episode_title: str = ""
    ) -> Path:
        """
        Renders a transparent broadcast lower-third PNG for the given speaker.
        """
        svg_content = self.get_template_content()

        # Substitute placeholder tokens with XML-safe escaped values
        populated_svg = (
            svg_content
            .replace("{{SPEAKER_NAME}}", html.escape(speaker_name))
            .replace("{{SPEAKER_TITLE}}", html.escape(speaker_title))
            .replace("{{SERIES_NAME}}", html.escape(series_name.upper()))
            .replace("{{EPISODE_TITLE}}", html.escape(episode_title))
        )

        out_path = Path(output_png_path)
        out_path.parent.mkdir(parents=True, exist_ok=True)

        # Rasterize vector SVG into high-res transparent PNG
        cairosvg.svg2png(
            bytestring=populated_svg.encode("utf-8"),
            write_to=str(out_path),
            output_width=1920,
            output_height=1080
        )

        return out_path
