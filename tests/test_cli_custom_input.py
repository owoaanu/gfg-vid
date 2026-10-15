import tempfile
from pathlib import Path
from unittest.mock import patch, MagicMock
from cli import main
from core.models import EditorialAnalysis, CutSegment, CutCategory, YouTubeChapter


SAMPLE_VTT = """WEBVTT

00:00:01.000 --> 00:00:04.000
Hello everyone and welcome to our webinar.

00:00:04.500 --> 00:00:07.000
Um, today we are discussing system architecture.

00:00:10.000 --> 00:00:15.000
Let's dive into the core concepts right away.
"""


def test_cli_analyze_custom_files_and_bundle():
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp_path = Path(tmpdir)
        video_file = tmp_path / "custom_meet.mp4"
        video_file.write_bytes(b"dummy_mp4_bytes")

        vtt_file = tmp_path / "custom_meet.vtt"
        vtt_file.write_text(SAMPLE_VTT, encoding="utf-8")

        mock_analysis = EditorialAnalysis(
            cuts=[
                CutSegment(
                    id=1,
                    start_sec=4.0,
                    end_sec=4.5,
                    duration_sec=0.5,
                    category=CutCategory.TECHNICAL,
                    reason="Silence gap"
                )
            ],
            chapters=[
                YouTubeChapter(time_str="00:01", seconds=1.0, title="Intro")
            ],
            summary="Custom session summary."
        )

        # Test CLI analyze with custom media arguments
        with patch("sys.argv", [
            "cli.py", "analyze",
            "--video", str(video_file),
            "--vtt", str(vtt_file),
            "--episode", "99",
            "--title", "Custom Architecture Workshop",
            "--no-acoustic"
        ]), patch("core.gemini_analyzer.GeminiAnalyzer.analyze_transcript", return_value=mock_analysis):
            main()

        # Check review state was saved
        state_file = Path("cache/episodes") / "ep_99_review_state.json"
        assert state_file.exists()

        # Test CLI build with --bundle
        output_dir = tmp_path / "output"
        with patch("sys.argv", [
            "cli.py", "build",
            "--episode", "99",
            "--format", "all",
            "--output-dir", str(output_dir),
            "--bundle",
            "--bundle-mode", "full",
            "--skip-assets"
        ]):
            main()

        zip_bundle = output_dir / "episode_99_project_bundle.zip"
        assert zip_bundle.exists()
        assert zip_bundle.stat().st_size > 0

        # Clean up cache file
        if state_file.exists():
            state_file.unlink()
