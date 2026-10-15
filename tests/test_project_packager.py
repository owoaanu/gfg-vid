import tempfile
import zipfile
from pathlib import Path
from core.models import EpisodeReviewState, CutSegment, CutCategory, YouTubeChapter, SpeakerIntro
from core.project_packager import ProjectPackager


def test_project_packager_bundle():
    state = EpisodeReviewState(
        episode_id=1,
        title="Test Packager Episode",
        series_name="Test Series",
        video_file="fake_video.mp4",
        vtt_file="fake_transcript.vtt",
        total_duration_sec=60.0,
        padding_sec=0.25,
        cuts=[
            CutSegment(
                id=1,
                start_sec=10.0,
                end_sec=15.0,
                duration_sec=5.0,
                category=CutCategory.TECHNICAL,
                reason="Long silence pause",
                approved=True
            )
        ],
        chapters=[
            YouTubeChapter(time_str="00:00", seconds=0.0, title="Introduction"),
            YouTubeChapter(time_str="00:15", seconds=15.0, title="Main Discussion")
        ],
        speakers=[
            SpeakerIntro(
                speaker_name="Jane Doe",
                speaker_title="Lead Architect",
                timestamp_sec=5.0,
                duration_sec=4.0
            )
        ],
        summary="A test episode for self-contained project packaging."
    )

    with tempfile.TemporaryDirectory() as tmpdir:
        output_dir = Path(tmpdir)
        
        # Create a fake video file and fake asset
        fake_video = output_dir / "my_webinar.mp4"
        fake_video.write_bytes(b"mock_video_bytes_12345")

        fake_png = output_dir / "jane_doe_lt.png"
        fake_png.write_bytes(b"mock_png_bytes_67890")

        packager = ProjectPackager(fps=30.0)
        result = packager.create_bundle(
            state=state,
            output_dir=output_dir,
            project_title="Test Project Bundle",
            project_slug="test_bundle",
            video_source_path=str(fake_video),
            lower_thirds=[(state.speakers[0], str(fake_png))],
            formats=["kdenlive", "fcpxml", "otio"],
            punch_in=True,
            bundle_mode="full"
        )

        assert result["status"] == "success"
        zip_path = Path(result["zip_path"])
        assert zip_path.exists()
        assert zip_path.stat().st_size > 0

        # Verify zip contents
        with zipfile.ZipFile(zip_path, "r") as z:
            names = z.namelist()
            assert any(n.endswith("test_bundle.kdenlive") for n in names)
            assert any(n.endswith("test_bundle.fcpxml") for n in names)
            assert any(n.endswith("test_bundle.otio") for n in names)
            assert any(n.endswith("media/my_webinar.mp4") for n in names)
            assert any(n.endswith("assets/jane_doe_lt.png") for n in names)
            assert any(n.endswith("metadata/youtube_chapters.txt") for n in names)
            assert any(n.endswith("metadata/review_state.json") for n in names)
            assert any(n.endswith("README_FOR_EDITORS.md") for n in names)

        # Check that kdenlive uses relative resource
        kdenlive_content = (Path(result["bundle_dir"]) / "test_bundle.kdenlive").read_text(encoding="utf-8")
        assert 'media/my_webinar.mp4' in kdenlive_content
        assert 'assets/jane_doe_lt.png' in kdenlive_content

        # Check that fcpxml uses relative pathurl
        fcpxml_content = (Path(result["bundle_dir"]) / "test_bundle.fcpxml").read_text(encoding="utf-8")
        assert 'media/my_webinar.mp4' in fcpxml_content


def test_project_packager_moves_upload_without_duplicates():
    """Verifies that uploaded files in input/uploads are moved into the package, leaving no duplicates."""
    with tempfile.TemporaryDirectory() as tmpdir:
        base_dir = Path(tmpdir)
        uploads_dir = base_dir / "input" / "uploads"
        uploads_dir.mkdir(parents=True)
        output_dir = base_dir / "output"
        output_dir.mkdir()

        uploaded_vid = uploads_dir / "uploaded_recording.mp4"
        uploaded_vid.write_bytes(b"recording_data_456")

        uploaded_vtt = uploads_dir / "uploaded_recording.vtt"
        uploaded_vtt.write_text("WEBVTT\n\n00:00:01.000 --> 00:00:05.000\nHello", encoding="utf-8")

        state = EpisodeReviewState(
            episode_id=5,
            title="Ingested Upload Webinar",
            video_file=str(uploaded_vid),
            vtt_file=str(uploaded_vtt),
            total_duration_sec=30.0,
            cuts=[],
            chapters=[]
        )

        packager = ProjectPackager(fps=30.0)
        res = packager.create_bundle(
            state=state,
            output_dir=output_dir,
            project_title="Ingested Webinar",
            project_slug="episode_05",
            bundle_mode="full"
        )

        assert res["status"] == "success"

        # The uploaded video in input/uploads must be moved (NOT duplicated separately)
        assert not uploaded_vid.exists(), "Original upload in input/uploads must not be kept separately as a duplicate"
        assert not uploaded_vtt.exists(), "Original transcript upload in input/uploads must not be kept separately"

        # The files must be inside the self-contained package
        packaged_video = Path(res["bundle_dir"]) / "media" / "uploaded_recording.mp4"
        assert packaged_video.exists()
        assert packaged_video.read_bytes() == b"recording_data_456"

        packaged_vtt = Path(res["bundle_dir"]) / "metadata" / "uploaded_recording.vtt"
        assert packaged_vtt.exists()

        # State video_file and vtt_file must now point directly inside the self-contained package
        assert state.video_file == str(packaged_video)
        assert state.vtt_file == str(packaged_vtt)
