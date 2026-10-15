"""
Unit tests for portable StateStore and metrics calculations.
"""

from core.models import EpisodeReviewState, CutSegment, CutCategory, YouTubeChapter
from core.state_store import StateStore


def test_state_store_save_load_and_metrics(tmp_path):
    store = StateStore(base_dir=str(tmp_path))

    state = EpisodeReviewState(
        episode_id=1,
        video_file="input/episode_01.mp4",
        vtt_file="input/episode_01.vtt",
        total_duration_sec=120.0,
        padding_sec=0.25,
        skip_asset_generation=False,
        cuts=[
            CutSegment(
                id=1,
                start_sec=10.0,
                end_sec=20.0,
                duration_sec=10.0,
                category=CutCategory.TECHNICAL,
                reason="Long pause",
                approved=True
            ),
            CutSegment(
                id=2,
                start_sec=40.0,
                end_sec=60.0,
                duration_sec=20.0,
                category=CutCategory.SEMANTIC,
                reason="Rambling introduction",
                approved=False  # Kept
            )
        ],
        chapters=[
            YouTubeChapter(time_str="00:00:00", seconds=0.0, title="Intro")
        ],
        summary="Test summary"
    )

    # 1. Save state
    saved_path = store.save_state(state)
    assert saved_path.exists()

    # 2. Load state
    loaded = store.load_state(1)
    assert loaded is not None
    assert loaded.episode_id == 1
    assert len(loaded.cuts) == 2

    # 3. Calculate metrics
    # Cut 1 is 10->20 with pad 0.25 -> 10.25 to 19.75 = 9.5s trimmed
    # Cut 2 is not approved
    metrics = store.calculate_metrics(loaded)
    assert metrics["total_duration_sec"] == 120.0
    assert metrics["effective_cut_sec"] == 9.5
    assert metrics["final_duration_sec"] == 110.5
    assert metrics["approved_cuts"] == 1
    assert metrics["total_cuts"] == 2

    # 4. Toggle cut 2 to approved
    new_status = store.toggle_cut_approval(loaded, cut_id=2)
    assert new_status is True
    updated_metrics = store.calculate_metrics(loaded)
    assert updated_metrics["approved_cuts"] == 2


def test_custom_cuts_and_manipulation(tmp_path):
    store = StateStore(base_dir=str(tmp_path))
    state = EpisodeReviewState(
        episode_id=1,
        video_file="input/episode_01.mp4",
        vtt_file="input/episode_01.vtt",
        total_duration_sec=100.0,
        padding_sec=0.25,
        cuts=[]
    )
    store.save_state(state)

    # 1. Add a CUSTOM cut
    new_cut = store.add_cut(
        state=state,
        start_sec=15.0,
        end_sec=25.0,
        category=CutCategory.CUSTOM,
        reason="Manual user cut",
        approved=True
    )
    assert new_cut.id == 1
    assert new_cut.category == CutCategory.CUSTOM
    assert new_cut.duration_sec == 10.0
    assert len(state.cuts) == 1

    # 2. Check metrics includes custom_cuts
    metrics = store.calculate_metrics(state)
    assert metrics["custom_cuts"] == 1
    assert metrics["approved_cuts"] == 1

    # 3. Add second custom cut
    cut2 = store.add_cut(state, start_sec=5.0, end_sec=10.0, category=CutCategory.CUSTOM)
    assert cut2.id == 2
    # Verify sorted by start_sec
    assert state.cuts[0].id == 2
    assert state.cuts[1].id == 1

    # 4. Delete cut
    deleted = store.delete_cut(state, cut_id=1)
    assert deleted is True
    assert len(state.cuts) == 1
    assert state.cuts[0].id == 2

