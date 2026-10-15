"""
Configuration manager for loading, validating, and persisting episode and series configurations.
"""

import json
from pathlib import Path
from typing import Optional, List
from core.models import SeriesConfig, EpisodeConfig


class ConfigManager:
    def __init__(self, config_path: str = "config/episodes.json"):
        self.config_path = Path(config_path)

    def load_series_config(self) -> SeriesConfig:
        """Loads and validates series configuration from JSON file."""
        if not self.config_path.exists():
            # Return a default configuration if file doesn't exist yet
            return SeriesConfig(
                series_name="Webinar Series",
                default_template_svg="templates/lower_third_template.svg",
                episodes=[]
            )

        with open(self.config_path, "r", encoding="utf-8") as f:
            data = json.load(f)
        return SeriesConfig.model_validate(data)

    def save_series_config(self, config: SeriesConfig) -> None:
        """Persists series configuration to JSON file."""
        self.config_path.parent.mkdir(parents=True, exist_ok=True)
        with open(self.config_path, "w", encoding="utf-8") as f:
            f.write(config.model_dump_json(indent=2))

    def get_episode_config(self, episode_id: int) -> Optional[EpisodeConfig]:
        """Retrieves configuration for a specific episode."""
        series = self.load_series_config()
        for ep in series.episodes:
            if ep.episode_id == episode_id:
                return ep
        return None

    def upsert_episode_config(self, ep_config: EpisodeConfig) -> None:
        """Adds or updates an episode configuration in the series config."""
        series = self.load_series_config()
        existing_idx = None
        for idx, ep in enumerate(series.episodes):
            if ep.episode_id == ep_config.episode_id:
                existing_idx = idx
                break

        if existing_idx is not None:
            series.episodes[existing_idx] = ep_config
        else:
            series.episodes.append(ep_config)
            series.episodes.sort(key=lambda x: x.episode_id)

        self.save_series_config(series)
