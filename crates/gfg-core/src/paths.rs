use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static CUSTOM_DATA_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Returns true when running inside the repository source tree (`cargo run` / `cargo test`).
pub fn is_dev_workspace() -> bool {
    Path::new("Cargo.toml").is_file() && Path::new("crates/gfg-core").is_dir()
}

/// Explicitly sets the writable application data root (called once on desktop startup).
pub fn set_app_data_root(root: PathBuf) {
    let _ = CUSTOM_DATA_ROOT.set(root);
}

/// Computes the OS-standard writable data directory when running as an installed binary.
pub fn os_app_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return PathBuf::from(appdata).join("GFG Video Pipeline Studio");
            }
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.trim().is_empty() {
                return PathBuf::from(local).join("GFG Video Pipeline Studio");
            }
        }
        return std::env::temp_dir().join("GFG Video Pipeline Studio");
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("com.gfg.video-pipeline");
            }
        }
        return std::env::temp_dir().join("gfg-video-pipeline");
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("gfg-video-pipeline");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("gfg-video-pipeline");
            }
        }
        std::env::temp_dir().join("gfg-video-pipeline")
    }
}

/// Returns the root directory for mutable app state (`config/`, `cache/`, `input/uploads/`).
/// Uses `.` in a local dev workspace and a writable OS user-data directory when installed.
pub fn app_data_root() -> PathBuf {
    if let Some(root) = CUSTOM_DATA_ROOT.get() {
        return root.clone();
    }
    if is_dev_workspace() {
        PathBuf::from(".")
    } else {
        os_app_data_dir()
    }
}

pub fn config_dir() -> PathBuf {
    app_data_root().join("config")
}

pub fn episodes_cache_dir() -> PathBuf {
    app_data_root().join("cache").join("episodes")
}

pub fn transcripts_cache_dir() -> PathBuf {
    app_data_root().join("cache").join("transcripts")
}

pub fn waveforms_cache_dir() -> PathBuf {
    app_data_root().join("cache").join("waveforms")
}

pub fn fonts_cache_dir() -> PathBuf {
    app_data_root().join("cache").join("fonts")
}

pub fn input_dir() -> PathBuf {
    app_data_root().join("input")
}

pub fn uploads_dir() -> PathBuf {
    input_dir().join("uploads")
}

/// Returns a writable default export folder (`output/` in dev, `~/Videos/GFG Studio Output` when installed).
pub fn default_output_dir() -> PathBuf {
    if CUSTOM_DATA_ROOT.get().is_none() && is_dev_workspace() {
        return PathBuf::from("output");
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return PathBuf::from(profile)
                    .join("Videos")
                    .join("GFG Studio Output");
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home)
                    .join("Videos")
                    .join("GFG Studio Output");
            }
        }
    }

    app_data_root().join("output")
}

/// Resolves a user-configured output directory, upgrading bare `"output"` on installed builds
/// so the app never tries to write into a read-only installation folder (like Program Files or /usr/bin).
pub fn resolve_output_dir(configured: &str) -> PathBuf {
    let trimmed = configured.trim();
    if trimmed.is_empty() {
        return default_output_dir();
    }
    let p = PathBuf::from(trimmed);
    if p.is_absolute() {
        return p;
    }
    if trimmed == "output" && (!is_dev_workspace() || CUSTOM_DATA_ROOT.get().is_some()) {
        return default_output_dir();
    }
    if is_dev_workspace() && CUSTOM_DATA_ROOT.get().is_none() {
        p
    } else {
        app_data_root().join(p)
    }
}

/// Ensures all core writable application directories exist on disk.
pub fn ensure_app_dirs_exist() -> std::io::Result<()> {
    for dir in [
        config_dir(),
        episodes_cache_dir(),
        transcripts_cache_dir(),
        waveforms_cache_dir(),
        fonts_cache_dir(),
        uploads_dir(),
        default_output_dir(),
    ] {
        fs::create_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_os_app_data_dir_non_empty() {
        let dir = os_app_data_dir();
        assert!(!dir.as_os_str().is_empty());
    }

    #[test]
    fn test_resolve_output_dir_preserves_absolute() {
        let abs = std::env::temp_dir().join("gfg_test_out");
        let resolved = resolve_output_dir(&abs.to_string_lossy());
        assert_eq!(resolved, abs);
    }
}
