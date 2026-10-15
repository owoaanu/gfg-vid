"""
Portable review state store for persisting and mutating human-in-the-loop review decisions.
Decouples core processing from both CLI and web GUI presentation layers.
"""

import json
from datetime import datetime, timezone
from pathlib import Path
from typing import Optional, Dict, Any
from core.models import EpisodeReviewState, CutSegment, CutCategory


class StateStore:
    def __init__(self, base_dir: str = "cache/episodes"):
        self.base_dir = Path(base_dir)
        self.base_dir.mkdir(parents=True, exist_ok=True)

    def get_state_path(self, episode_id: int) -> Path:
        return self.base_dir / f"ep_{episode_id:02d}_review_state.json"

    def save_state(self, state: EpisodeReviewState, custom_path: Optional[Path] = None) -> Path:
        """Saves review state to disk."""
        target_path = custom_path or self.get_state_path(state.episode_id)
        target_path.parent.mkdir(parents=True, exist_ok=True)
        state.updated_at = datetime.now(timezone.utc).isoformat()

        with open(target_path, "w", encoding="utf-8") as f:
            f.write(state.model_dump_json(indent=2))
        return target_path

    def load_state(self, episode_id: int, custom_path: Optional[Path] = None) -> Optional[EpisodeReviewState]:
        """Loads review state from disk."""
        target_path = custom_path or self.get_state_path(episode_id)
        if not target_path.exists():
            return None

        with open(target_path, "r", encoding="utf-8") as f:
            data = json.load(f)
        return EpisodeReviewState.model_validate(data)

    def toggle_cut_approval(self, state: EpisodeReviewState, cut_id: int, approved: Optional[bool] = None) -> bool:
        """
        Toggles or sets the approved status of a cut segment.
        Returns the new approved status.
        """
        for cut in state.cuts:
            if cut.id == cut_id:
                if approved is None:
                    cut.approved = not cut.approved
                else:
                    cut.approved = approved
                self.save_state(state)
                return cut.approved
        raise ValueError(f"Cut with ID {cut_id} not found in episode {state.episode_id}")

    def bulk_set_approval(self, state: EpisodeReviewState, category: Optional[str] = None, approved: bool = True) -> None:
        """Bulk updates cuts by category (or all cuts if category is None)."""
        for cut in state.cuts:
            if category is None or cut.category.value == category:
                cut.approved = approved
        self.save_state(state)

    def add_cut(
        self,
        state: EpisodeReviewState,
        start_sec: float,
        end_sec: float,
        category: CutCategory = CutCategory.CUSTOM,
        reason: str = "User custom cut",
        transcript_snippet: str = "",
        approved: bool = True
    ) -> CutSegment:
        """Adds a new cut segment (e.g. user-defined CUSTOM cut) and persists state."""
        next_id = max([c.id for c in state.cuts], default=0) + 1
        s = max(0.0, round(start_sec, 3))
        max_dur = state.total_duration_sec if state.total_duration_sec > 0 else 999999.0
        e = min(max_dur, round(end_sec, 3))
        if e < s:
            s, e = e, s
        dur = round(max(0.0, e - s), 3)

        new_cut = CutSegment(
            id=next_id,
            start_sec=s,
            end_sec=e,
            duration_sec=dur,
            category=category,
            reason=reason,
            transcript_snippet=transcript_snippet,
            approved=approved
        )
        state.cuts.append(new_cut)
        state.cuts.sort(key=lambda c: c.start_sec)
        self.save_state(state)
        return new_cut

    def delete_cut(self, state: EpisodeReviewState, cut_id: int) -> bool:
        """Deletes a cut segment by ID."""
        initial_len = len(state.cuts)
        state.cuts = [c for c in state.cuts if c.id != cut_id]
        if len(state.cuts) < initial_len:
            self.save_state(state)
            return True
        return False

    def update_settings(
        self,
        state: EpisodeReviewState,
        padding_sec: Optional[float] = None,
        skip_asset_generation: Optional[bool] = None
    ) -> None:
        """Updates global configuration settings for this review session."""
        if padding_sec is not None:
            state.padding_sec = max(0.0, round(padding_sec, 3))
        if skip_asset_generation is not None:
            state.skip_asset_generation = skip_asset_generation
        self.save_state(state)

    @staticmethod
    def calculate_metrics(state: EpisodeReviewState) -> Dict[str, Any]:
        """
        Computes accurate runtime metrics taking into account approved cuts
        and boundary padding adjustments.
        """
        pad = state.padding_sec
        effective_cut_sec = 0.0
        approved_count = 0
        tech_count = 0
        sem_count = 0
        custom_count = 0

        for cut in state.cuts:
            if cut.approved:
                approved_count += 1
                if cut.category.value == "TECHNICAL":
                    tech_count += 1
                elif cut.category.value == "CUSTOM":
                    custom_count += 1
                else:
                    sem_count += 1

                # Calculate effective duration after padding buffer
                # Padding delays start (+pad) and advances end (-pad)
                c_start = cut.start_sec + pad
                c_end = cut.end_sec - pad
                if c_end > c_start:
                    effective_cut_sec += (c_end - c_start)

        final_duration_sec = max(0.0, state.total_duration_sec - effective_cut_sec)

        return {
            "total_duration_sec": round(state.total_duration_sec, 2),
            "effective_cut_sec": round(effective_cut_sec, 2),
            "final_duration_sec": round(final_duration_sec, 2),
            "total_cuts": len(state.cuts),
            "approved_cuts": approved_count,
            "technical_cuts": tech_count,
            "semantic_cuts": sem_count,
            "custom_cuts": custom_count,
            "padding_sec": state.padding_sec,
            "skip_asset_generation": state.skip_asset_generation,
            "is_finalized": state.is_finalized
        }
