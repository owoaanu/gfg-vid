"""
Unit tests for Asset Generator and CairoSVG rasterization.
"""

from pathlib import Path
from core.asset_generator import AssetGenerator


def test_asset_generator_render_png(tmp_path):
    gen = AssetGenerator(template_path=None)  # Uses built-in template
    out_png = tmp_path / "test_lt.png"

    result_path = gen.render_lower_third(
        speaker_name="Alex Rivera",
        speaker_title="Principal Infrastructure Architect",
        output_png_path=str(out_png),
        series_name="Masterclass",
        episode_title="Episode 1"
    )

    assert result_path.exists()
    assert result_path.stat().st_size > 1000  # Valid PNG has size


def test_asset_generator_handles_xml_special_characters(tmp_path):
    gen = AssetGenerator(template_path=None)
    out_png = tmp_path / "special_chars_lt.png"

    result_path = gen.render_lower_third(
        speaker_name="Dr. Jane & John Doe",
        speaker_title="Founder & Lead Architect <Cloud>",
        output_png_path=str(out_png),
        series_name="Tech & Innovation Series",
        episode_title="Episode 5: Bits & Bytes"
    )

    assert result_path.exists()
    assert result_path.stat().st_size > 1000
