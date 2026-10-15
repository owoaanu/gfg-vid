"""
Integration tests for the Web GUI FastAPI Server and REST API.
"""

from pathlib import Path
import pytest
from fastapi.testclient import TestClient
from core.models import EpisodeReviewState, CutSegment, CutCategory, YouTubeChapter, SpeakerIntro
from core.state_store import StateStore
from gui.web.server import create_app


@pytest.fixture
def mock_session_app(tmp_path, monkeypatch):
    store = StateStore(base_dir=str(tmp_path / "cache"))
    test_out = tmp_path / "output"
    test_out.mkdir()

    # Ensure tests write to temporary directory, not project output/
    from core.config_manager import ConfigManager, EpisodeConfig
    monkeypatch.setattr(
        ConfigManager,
        "get_episode_config",
        lambda self, ep_id: EpisodeConfig(
            episode_id=ep_id,
            title="Test Episode",
            video_file="input/episode_01.mp4",
            vtt_file="input/episode_01.vtt",
            output_dir=str(test_out),
            default_padding_sec=0.25,
            skip_asset_generation=False
        )
    )
    state = EpisodeReviewState(
        episode_id=1,
        video_file="input/episode_01.mp4",
        vtt_file="input/episode_01.vtt",
        total_duration_sec=60.0,
        padding_sec=0.25,
        skip_asset_generation=False,
        cuts=[
            CutSegment(
                id=1,
                start_sec=10.0,
                end_sec=20.0,
                duration_sec=10.0,
                category=CutCategory.TECHNICAL,
                reason="Glitch",
                approved=True
            ),
            CutSegment(
                id=2,
                start_sec=30.0,
                end_sec=40.0,
                duration_sec=10.0,
                category=CutCategory.SEMANTIC,
                reason="Fluff",
                approved=True
            )
        ],
        chapters=[
            YouTubeChapter(time_str="00:00:00", seconds=0.0, title="Intro")
        ],
        speakers=[
            SpeakerIntro(
                speaker_name="Alex Rivera",
                speaker_title="Architect",
                timestamp_sec=5.0,
                duration_sec=6.0
            )
        ]
    )
    store.save_state(state)
    app = create_app(episode_id=1, state_store=store)
    return app, store


def test_web_gui_api_endpoints(mock_session_app):
    app, store = mock_session_app
    client = TestClient(app)

    # 1. GET /
    res_index = client.get("/")
    assert res_index.status_code == 200
    assert "Video Pipeline Review" in res_index.text

    # 2. GET /api/session
    res_session = client.get("/api/session")
    assert res_session.status_code == 200
    data = res_session.json()
    assert data["episode_id"] == 1
    assert data["metrics"]["total_cuts"] == 2
    assert data["metrics"]["approved_cuts"] == 2

    # 3. POST /api/cuts/toggle (toggle cut 1 off)
    res_toggle = client.post("/api/cuts/toggle", json={"cut_id": 1, "approved": False})
    assert res_toggle.status_code == 200
    toggle_data = res_toggle.json()
    assert toggle_data["approved"] is False
    assert toggle_data["metrics"]["approved_cuts"] == 1

    # 3b. POST /api/cuts/add (add a user CUSTOM cut)
    res_add_cut = client.post(
        "/api/cuts/add",
        json={"start_sec": 22.0, "end_sec": 28.0, "category": "CUSTOM", "reason": "My interactive cut"}
    )
    assert res_add_cut.status_code == 200
    add_data = res_add_cut.json()
    assert add_data["status"] == "success"
    assert add_data["cut"]["category"] == "CUSTOM"
    assert add_data["metrics"]["custom_cuts"] == 1
    new_cut_id = add_data["cut"]["id"]

    # 3c. POST /api/cuts/delete (delete the newly added cut)
    res_del_cut = client.post("/api/cuts/delete", json={"cut_id": new_cut_id})
    assert res_del_cut.status_code == 200
    assert res_del_cut.json()["status"] == "success"
    assert res_del_cut.json()["metrics"]["custom_cuts"] == 0

    # 4. POST /api/settings (change padding and toggle skip_asset_generation)
    res_settings = client.post("/api/settings", json={"padding_sec": 0.30, "skip_asset_generation": True})
    assert res_settings.status_code == 200
    assert res_settings.json()["settings"]["skip_asset_generation"] is True
    assert res_settings.json()["settings"]["padding_sec"] == 0.30

    # 5. POST /api/finalize (kdenlive format)
    res_finalize = client.post("/api/finalize?format=kdenlive")
    assert res_finalize.status_code == 200
    fin_data = res_finalize.json()
    assert fin_data["status"] == "success"
    assert fin_data["format"] == "kdenlive"
    assert fin_data["kdenlive_file"] is not None
    assert fin_data["kdenlive_file"].endswith(".kdenlive")

    # 6. POST /api/finalize (both format)
    res_finalize_both = client.post("/api/finalize?format=both")
    assert res_finalize_both.status_code == 200
    fin_both = res_finalize_both.json()
    assert fin_both["status"] == "success"
    assert fin_both["kdenlive_file"].endswith(".kdenlive")
    assert fin_both["otio_file"].endswith(".otio")

    # 7. GET /api/video/stream (Full file response)
    res_video_full = client.get("/api/video/stream/1")
    assert res_video_full.status_code == 200
    assert res_video_full.headers["content-type"] == "video/mp4"

    # 8. GET /api/video/stream (Byte-range HTTP 206 Partial Content)
    res_video_range = client.get("/api/video/stream/1", headers={"Range": "bytes=0-1023"})
    assert res_video_range.status_code == 206
    assert "Content-Range" in res_video_range.headers
    assert res_video_range.headers["Content-Length"] == "1024"
    assert res_video_range.headers["Accept-Ranges"] == "bytes"

    # 9. POST /api/upload
    fake_file_content = b"WEBVTT\n\n00:00:00.000 --> 00:00:05.000\nHello world\n"
    res_upload = client.post(
        "/api/upload",
        files={"file": ("test_upload.vtt", fake_file_content, "text/vtt")}
    )
    assert res_upload.status_code == 200
    upload_data = res_upload.json()
    assert upload_data["status"] == "success"
    assert "test_upload.vtt" in upload_data["filename"]
    assert Path(upload_data["filepath"]).exists()

    # 10. POST /api/finalize with bundle=True
    res_bundle = client.post("/api/finalize?format=all&bundle=true&bundle_mode=lightweight")
    assert res_bundle.status_code == 200
    bundle_data = res_bundle.json()
    assert bundle_data["status"] == "success"
    assert bundle_data["bundle_file"] is not None
    assert bundle_data["bundle_file"].endswith(".zip")
    assert bundle_data["bundle_download_url"] is not None

    # 11. GET /api/download (download the bundle)
    res_download = client.get(bundle_data["bundle_download_url"])
    assert res_download.status_code == 200
    assert res_download.headers["content-type"] == "application/zip"


def test_episode_zero_and_custom_video_resolution(tmp_path, monkeypatch):
    """Verifies that episode 0 is preserved and does not fallback to episode 1."""
    store = StateStore(base_dir=str(tmp_path / "cache"))
    test_out = tmp_path / "output"
    test_out.mkdir()

    custom_vid = tmp_path / "custom_uploaded_meet.mp4"
    custom_vid.write_bytes(b"\x00" * 1024)

    from core.config_manager import ConfigManager, EpisodeConfig
    monkeypatch.setattr(
        ConfigManager,
        "get_episode_config",
        lambda self, ep_id: EpisodeConfig(
            episode_id=ep_id,
            title="Custom Ingested Episode",
            video_file=str(custom_vid),
            vtt_file="input/episode_01.vtt",
            output_dir=str(test_out),
            default_padding_sec=0.25,
            skip_asset_generation=False
        )
    )

    state_ep0 = EpisodeReviewState(
        episode_id=0,
        title="Custom Meet Webinar",
        video_file=str(custom_vid),
        vtt_file="input/episode_01.vtt",
        total_duration_sec=30.0,
        padding_sec=0.25,
        skip_asset_generation=True,
        cuts=[],
        chapters=[],
        speakers=[],
        is_finalized=False
    )
    store.save_state(state_ep0)

    app = create_app(state_store=store)
    client = TestClient(app)

    # 1. GET /api/session?episode_id=0 must return episode_id 0 (not 1)
    res_session = client.get("/api/session?episode_id=0")
    assert res_session.status_code == 200
    sess_data = res_session.json()
    assert sess_data["episode_id"] == 0
    assert sess_data["state"]["video_file"] == str(custom_vid)

    # 2. GET /api/video/stream/0 must stream the custom video
    res_stream = client.get("/api/video/stream/0")
    assert res_stream.status_code == 200
    assert len(res_stream.content) == 1024

    # 3. POST /api/finalize?episode_id=0 must finalize episode 0 bundle with custom video
    res_fin = client.post("/api/finalize?episode_id=0&format=all&bundle=true&bundle_mode=lightweight")
    assert res_fin.status_code == 200
    fin_json = res_fin.json()
    assert "episode_00_project_bundle.zip" in fin_json["bundle_file"]
    assert "episode_00" in fin_json["kdenlive_file"] and fin_json["kdenlive_file"].endswith(".kdenlive")
    assert "episode_00" in fin_json["fcpxml_file"] and fin_json["fcpxml_file"].endswith(".fcpxml")
    assert "episode_00" in fin_json["otio_file"] and fin_json["otio_file"].endswith(".otio")

