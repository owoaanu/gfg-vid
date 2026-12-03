use anyhow::Result;
use std::fs;
use std::path::{Path, PathBuf};

use crate::models::{EpisodeConfig, SeriesConfig};

#[derive(Debug, Clone)]
pub struct ConfigManager {
    pub config_path: PathBuf,
}

impl Default for ConfigManager {
    fn default() -> Self {
        Self {
            config_path: crate::paths::config_dir().join("episodes.json"),
        }
    }
}

impl ConfigManager {
    pub fn new<P: AsRef<Path>>(config_path: P) -> Self {
        Self {
            config_path: config_path.as_ref().to_path_buf(),
        }
    }

    pub fn load_series_config(&self) -> Result<SeriesConfig> {
        if !self.config_path.exists() {
            return Ok(SeriesConfig::default());
        }
        let content = fs::read_to_string(&self.config_path)?;
        let config: SeriesConfig = serde_json::from_str(&content)?;
        Ok(config)
    }

    pub fn save_series_config(&self, config: &SeriesConfig) -> Result<()> {
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json_data = serde_json::to_string_pretty(config)?;
        fs::write(&self.config_path, json_data)?;
        Ok(())
    }

    pub fn get_episode_config(&self, episode_id: usize) -> Result<Option<EpisodeConfig>> {
        let series = self.load_series_config()?;
        Ok(series.episodes.into_iter().find(|e| e.episode_id == episode_id))
    }

    pub fn upsert_episode_config(&self, ep_config: EpisodeConfig) -> Result<()> {
        let mut series = self.load_series_config()?;
        if let Some(pos) = series.episodes.iter().position(|e| e.episode_id == ep_config.episode_id) {
            series.episodes[pos] = ep_config;
        } else {
            series.episodes.push(ep_config);
            series.episodes.sort_by_key(|e| e.episode_id);
        }
        self.save_series_config(&series)?;
        Ok(())
    }

    pub fn get_all_episodes(&self) -> Result<Vec<EpisodeConfig>> {
        let series = self.load_series_config()?;
        Ok(series.episodes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_config_manager() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("episodes.json");
        let mgr = ConfigManager::new(&path);

        let ep = EpisodeConfig {
            episode_id: 1,
            title: "Ep 1".into(),
            series_name: "Webinar".into(),
            primary_speaker: "Speaker".into(),
            primary_speaker_title: "Host".into(),
            video_file: "ep1.mp4".into(),
            vtt_file: "ep1.vtt".into(),
            output_dir: "output".into(),
            default_padding_sec: 0.25,
            skip_asset_generation: false,
        };

        mgr.upsert_episode_config(ep.clone()).unwrap();

        let retrieved = mgr.get_episode_config(1).unwrap().unwrap();
        assert_eq!(retrieved.title, "Ep 1");
        assert_eq!(retrieved.episode_id, 1);

        let all = mgr.get_all_episodes().unwrap();
        assert_eq!(all.len(), 1);
    }
}
