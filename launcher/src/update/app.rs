use std::path::{
    Path,
    PathBuf,
};

use anyhow::Context;
use semver::Version;
use tracing::{
    info,
    warn,
};

use super::{
    UpdateStatus,
    common::{
        MAX_DOWNLOAD_BYTES,
        download_with_progress,
        fetch_latest_release,
        find_asset,
        is_network_error,
        needs_update,
    },
    platform,
};
use crate::DIRS;

const KEEP_VERSIONS: usize = 2;

fn apps_dir() -> PathBuf {
    DIRS.data_local_dir().join("apps")
}

fn current_version_file() -> PathBuf {
    DIRS.data_local_dir().join("current_app_version.txt")
}

fn get_installed_version() -> Option<Version> {
    std::fs::read_to_string(current_version_file())
        .ok()
        .and_then(|s| Version::parse(s.trim()).ok())
}

pub fn installed_app_version() -> Option<String> {
    get_installed_version().map(|v| v.to_string())
}

fn set_installed_version(version: &Version) -> anyhow::Result<()> {
    let path = current_version_file();
    let staged = path.with_extension("txt.tmp");
    std::fs::write(&staged, version.to_string())?;
    std::fs::rename(&staged, &path)?;
    Ok(())
}

fn app_dir(version: &Version) -> PathBuf {
    apps_dir().join(version.to_string())
}

fn app_exe_path(version: &Version) -> PathBuf {
    app_dir(version).join(platform::APP_EXE)
}

pub fn launch_app() -> anyhow::Result<()> {
    let version = get_installed_version().ok_or_else(|| anyhow::anyhow!("no app installed"))?;
    let exe_path = app_exe_path(&version);
    if !exe_path.exists() {
        anyhow::bail!("app executable not found at {}", exe_path.display());
    }

    info!(
        "Launching app version {version} from {}",
        exe_path.display()
    );
    let mut cmd = platform::app_command(&exe_path, &version)?;
    if crate::CONFIG.get().xr_mode {
        cmd.arg("--xr");
    }
    let child = cmd.spawn().context("failed to launch app")?;
    crate::APP_PROCESS.replace(child);

    Ok(())
}

pub async fn update_app_with_callback<F>(on_status: F) -> anyhow::Result<()>
where
    F: Fn(UpdateStatus) + Send + Sync,
{
    on_status(UpdateStatus::Checking);

    let latest = match fetch_latest_release().await {
        Ok(r) => r,
        Err(e) => {
            // Offline is survivable only with an app already installed;
            // otherwise there is nothing to launch.
            if is_network_error(&e) && get_installed_version().is_some() {
                info!("Network unavailable, skipping update check");
                on_status(UpdateStatus::Offline);
                return Ok(());
            }
            return Err(e);
        }
    };

    info!("Latest app release: {}", latest.version);

    let installed_version = get_installed_version();
    info!("Installed app version: {installed_version:?}");

    if let Some(current) = &installed_version
        && !needs_update(current, &latest.version)
    {
        info!("App is up to date");
        on_status(UpdateStatus::UpToDate);
        return Ok(());
    }

    info!("Updating app to {}", latest.version);

    let asset = find_asset(&latest.assets, "unavi-app", platform::APP_EXT)
        .context("app asset not found in release")?;

    on_status(UpdateStatus::Downloading {
        version:  latest.version.to_string(),
        progress: None,
    });

    let tmp_dir = tempfile::Builder::new()
        .prefix("unavi-app-update")
        .tempdir()?;
    let tmp_archive_path = tmp_dir.path().join(&asset.name);
    info!("Downloading app to: {}", tmp_archive_path.display());

    download_with_progress(
        &asset.browser_download_url,
        &tmp_archive_path,
        MAX_DOWNLOAD_BYTES,
        |progress| {
            on_status(UpdateStatus::Downloading {
                version:  latest.version.to_string(),
                progress: Some(progress),
            });
        },
    )
    .await?;

    let dest_dir = app_dir(&latest.version);
    std::fs::create_dir_all(&dest_dir)?;
    platform::install_app(&tmp_archive_path, &dest_dir)?;

    set_installed_version(&latest.version)?;
    info!("App updated to {}", latest.version);

    // The update is committed at this point. A directory that will not go is
    // disk to reclaim later, not a reason to report the update as failed.
    clean_old_versions(&apps_dir(), &latest.version, KEEP_VERSIONS);

    on_status(UpdateStatus::UpToDate);
    Ok(())
}

/// Removes installed versions beyond the newest `keep_count`, never the version
/// named as current.
fn clean_old_versions(apps: &Path, current: &Version, keep_count: usize) {
    let Ok(entries) = std::fs::read_dir(apps) else {
        warn!(
            "Could not read {} to clean up old app versions",
            apps.display()
        );
        return;
    };

    let mut versions = entries
        .filter_map(Result::ok)
        .filter_map(|entry| Version::parse(&entry.file_name().to_string_lossy()).ok())
        .collect::<Vec<_>>();

    versions.sort_by(|a, b| b.cmp(a));

    for version in versions.iter().skip(keep_count) {
        if version != current {
            let dir_to_remove = apps.join(version.to_string());
            info!("Removing old app version: {version}");
            if let Err(e) = std::fs::remove_dir_all(&dir_to_remove) {
                warn!("Failed to remove old version {version}: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).expect("version")
    }

    fn make(root: &Path, versions: &[&str]) {
        for v in versions {
            std::fs::create_dir_all(root.join(v)).expect("create");
        }
    }

    /// Version directories left under `root`, newest first.
    fn remaining(root: &Path) -> Vec<String> {
        let mut names: Vec<(Version, String)> = std::fs::read_dir(root)
            .expect("read")
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                Version::parse(&name).ok().map(|v| (v, name))
            })
            .collect();
        names.sort_by(|a, b| b.0.cmp(&a.0));
        names.into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn cleanup_keeps_the_newest_and_removes_the_rest() {
        let tmp = tempfile::tempdir().expect("tempdir");
        make(tmp.path(), &["1.2.0", "1.1.0", "1.0.0", "0.9.0"]);

        clean_old_versions(tmp.path(), &version("1.2.0"), KEEP_VERSIONS);

        assert_eq!(remaining(tmp.path()), ["1.2.0", "1.1.0"]);
    }

    #[test]
    fn cleanup_never_removes_the_version_named_current() {
        let tmp = tempfile::tempdir().expect("tempdir");
        make(tmp.path(), &["2.0.0", "1.5.0", "1.0.0"]);

        // A rollback: the recorded version is older than two installed ones.
        clean_old_versions(tmp.path(), &version("1.0.0"), KEEP_VERSIONS);

        assert_eq!(remaining(tmp.path()), ["2.0.0", "1.5.0", "1.0.0"]);
    }

    /// The update is committed before cleanup runs, so cleanup must not be able
    /// to report a failure at all: an apps directory that cannot be read is a
    /// warning, not an error.
    #[test]
    fn cleanup_of_an_unreadable_apps_dir_is_not_a_failure() {
        let tmp = tempfile::tempdir().expect("tempdir");

        clean_old_versions(
            &tmp.path().join("never-created"),
            &version("1.0.0"),
            KEEP_VERSIONS,
        );
    }

    #[test]
    fn cleanup_leaves_entries_that_are_not_versions_alone() {
        let tmp = tempfile::tempdir().expect("tempdir");
        make(tmp.path(), &["1.2.0", "1.1.0", "1.0.0", "0.9.0"]);
        std::fs::create_dir_all(tmp.path().join("staging")).expect("create");

        clean_old_versions(tmp.path(), &version("1.2.0"), KEEP_VERSIONS);

        assert!(tmp.path().join("staging").exists());
        assert_eq!(remaining(tmp.path()), ["1.2.0", "1.1.0"]);
    }
}
