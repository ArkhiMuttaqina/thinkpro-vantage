//! Application auto-update, auto-install, and configuration health resolution.
//!
//! Checks GitHub Releases (`ArkhiMuttaqina/thinkpro-vantage`) for newer versions,
//! matches the right Linux package format for the current install channel and
//! distribution (`.deb`, `.rpm`, `.AppImage`, or Arch `PKGBUILD` via `makepkg`),
//! and validates/repairs app & TLP configuration with explicit warnings whenever
//! manual intervention is required.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Manager};

use crate::battery::ApiResponse;
use crate::environment::{self, InstallChannel, PackageManager};
use crate::power::{arbiter, tlp, writer};

const REPO_API_LATEST: &str =
    "https://api.github.com/repos/ArkhiMuttaqina/thinkpro-vantage/releases/latest";
const REPO_HTML_RELEASES: &str = "https://github.com/ArkhiMuttaqina/thinkpro-vantage/releases";
const ALLOWED_URL_PREFIXES: &[&str] = &[
    "https://github.com/ArkhiMuttaqina/thinkpro-vantage/",
    "https://objects.githubusercontent.com/",
    "https://release-assets.githubusercontent.com/",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStrategy {
    AppImage,
    DebPackage,
    RpmPackage,
    ArchPkgbuild,
    Manual,
}

impl UpdateStrategy {
    pub fn label(self) -> &'static str {
        match self {
            UpdateStrategy::AppImage => "AppImage",
            UpdateStrategy::DebPackage => "Debian package (.deb)",
            UpdateStrategy::RpmPackage => "RPM package (.rpm)",
            UpdateStrategy::ArchPkgbuild => "Arch package (PKGBUILD / pacman)",
            UpdateStrategy::Manual => "Manual download",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: String,
    pub strategy: UpdateStrategy,
    pub strategy_label: String,
    pub can_auto_install: bool,
    pub asset: Option<ReleaseAssetInfo>,
    pub shadow_binary_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInstallResult {
    pub installed_version: String,
    pub strategy: UpdateStrategy,
    pub restart_required: bool,
    pub message: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigIssueWarning {
    pub area: String,
    pub severity: String,
    pub message: String,
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigResolutionReport {
    pub resolved: Vec<String>,
    pub warnings: Vec<ConfigIssueWarning>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let clean = raw.trim().trim_start_matches('v');
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    Some(parse_semver(a)?.cmp(&parse_semver(b)?))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    compare_versions(latest, current) == Some(Ordering::Greater)
}

pub fn validate_release_url(url: &str) -> Result<(), String> {
    if ALLOWED_URL_PREFIXES
        .iter()
        .any(|prefix| url.starts_with(prefix))
    {
        Ok(())
    } else {
        Err(format!(
            "Refused untrusted update URL outside GitHub release hosts: {}",
            url
        ))
    }
}

pub fn detect_update_strategy(
    channel: &InstallChannel,
    pm: &PackageManager,
    has_makepkg: bool,
) -> UpdateStrategy {
    match channel {
        InstallChannel::AppImage => UpdateStrategy::AppImage,
        InstallChannel::Flatpak | InstallChannel::Snap => UpdateStrategy::Manual,
        InstallChannel::System | InstallChannel::Development => match pm {
            PackageManager::Apt => UpdateStrategy::DebPackage,
            PackageManager::Dnf | PackageManager::Zypper => UpdateStrategy::RpmPackage,
            PackageManager::Pacman if has_makepkg => UpdateStrategy::ArchPkgbuild,
            _ => UpdateStrategy::Manual,
        },
    }
}

pub fn pick_best_asset<'a>(
    assets: &'a [ReleaseAssetInfo],
    strategy: UpdateStrategy,
    arch: &str,
) -> Option<&'a ReleaseAssetInfo> {
    let (deb_arch, rpm_arch) = match arch {
        "aarch64" => ("arm64", "aarch64"),
        _ => ("amd64", "x86_64"),
    };

    match strategy {
        UpdateStrategy::AppImage => assets
            .iter()
            .find(|a| a.name.ends_with(&format!("_{}.AppImage", deb_arch)))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.ends_with(&format!("_{}.AppImage", rpm_arch)))
            }),
        UpdateStrategy::DebPackage => assets
            .iter()
            .find(|a| a.name.ends_with(&format!("_{}.deb", deb_arch))),
        UpdateStrategy::RpmPackage => assets
            .iter()
            .find(|a| a.name.ends_with(&format!(".{}.rpm", rpm_arch))),
        UpdateStrategy::ArchPkgbuild | UpdateStrategy::Manual => None,
    }
}

fn command_exists(name: &str) -> bool {
    Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {}", name))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn current_install_context() -> (InstallChannel, PackageManager, bool) {
    let distro =
        environment::parse_os_release(&fs::read_to_string("/etc/os-release").unwrap_or_default());
    let pm = environment::detect_package_manager(&distro);
    let exe_path = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let channel = environment::detect_install_channel(
        &exe_path,
        std::env::var("APPIMAGE").ok().as_deref(),
        std::env::var("SNAP").ok().as_deref(),
        Path::new("/.flatpak-info").exists(),
    );
    (channel, pm, command_exists("makepkg"))
}

fn shadow_binary_paths() -> Option<(PathBuf, PathBuf)> {
    let home = std::env::var_os("HOME")?;
    let local_bin = PathBuf::from(home).join(".local/bin/thinkpro-vantage");
    let sys_bin = PathBuf::from("/usr/bin/thinkpro-vantage");
    if local_bin.exists() && sys_bin.exists() {
        Some((local_bin, sys_bin))
    } else {
        None
    }
}

fn check_shadow_warning() -> Option<String> {
    let (local_bin, sys_bin) = shadow_binary_paths()?;
    Some(format!(
        "Both {} and {} exist. The local copy shadows the system package and may launch an outdated build.",
        local_bin.display(),
        sys_bin.display()
    ))
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("thinkpro-vantage/{}", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))
}

fn create_secure_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{}-{}-{}", prefix, std::process::id(), nanos));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|e| format!("Failed to create temp directory: {}", e))?;
        Ok(dir)
    }
    #[cfg(not(unix))]
    {
        let dir = std::env::temp_dir().join(format!("{}-{}", prefix, std::process::id()));
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp directory: {}", e))?;
        Ok(dir)
    }
}

async fn fetch_latest_release() -> Result<GithubRelease, String> {
    let client = http_client()?;
    let resp = client
        .get(REPO_API_LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Failed to reach GitHub Releases: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub Releases returned HTTP {} while checking for updates",
            resp.status()
        ));
    }

    resp.json::<GithubRelease>()
        .await
        .map_err(|e| format!("Failed to parse GitHub release metadata: {}", e))
}

#[tauri::command]
pub async fn check_for_updates() -> ApiResponse<UpdateCheckResult> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let release = match fetch_latest_release().await {
        Ok(rel) => rel,
        Err(err) => {
            return ApiResponse {
                success: false,
                data: None,
                error: Some(err),
            }
        }
    };

    let latest = release.tag_name.trim_start_matches('v').to_string();
    let update_available = is_newer_version(&current, &latest);
    let (channel, pm, has_makepkg) = current_install_context();
    let strategy = detect_update_strategy(&channel, &pm, has_makepkg);

    let assets: Vec<ReleaseAssetInfo> = release
        .assets
        .into_iter()
        .map(|a| ReleaseAssetInfo {
            name: a.name,
            download_url: a.browser_download_url,
            size: a.size,
        })
        .collect();
    let asset = pick_best_asset(&assets, strategy, std::env::consts::ARCH).cloned();

    let can_auto_install = match strategy {
        UpdateStrategy::ArchPkgbuild => parse_semver(&latest).is_some(),
        UpdateStrategy::AppImage | UpdateStrategy::DebPackage | UpdateStrategy::RpmPackage => {
            asset.is_some()
        }
        UpdateStrategy::Manual => false,
    };

    ApiResponse {
        success: true,
        data: Some(UpdateCheckResult {
            current_version: current,
            latest_version: latest,
            update_available,
            release_url: if release.html_url.is_empty() {
                REPO_HTML_RELEASES.to_string()
            } else {
                release.html_url
            },
            release_notes: release.body,
            published_at: release.published_at,
            strategy,
            strategy_label: strategy.label().to_string(),
            can_auto_install,
            asset,
            shadow_binary_warning: check_shadow_warning(),
        }),
        error: None,
    }
}

async fn download_to_file(url: &str, dest: &Path) -> Result<(), String> {
    validate_release_url(url)?;
    let client = reqwest::Client::builder()
        .user_agent(format!("thinkpro-vantage/{}", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| format!("Failed to build download client: {}", e))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading downloaded bytes: {}", e))?;
    if bytes.len() < 1024 {
        return Err("Downloaded package is unexpectedly small".to_string());
    }

    fs::write(dest, &bytes).map_err(|e| format!("Failed writing {}: {}", dest.display(), e))?;
    Ok(())
}

fn remove_local_shadow_files() -> Result<Option<String>, String> {
    let Some(home) = std::env::var_os("HOME") else {
        return Ok(None);
    };
    let home = PathBuf::from(home);
    let local_bin = home.join(".local/bin/thinkpro-vantage");
    let local_desktop = home.join(".local/share/applications/thinkpro-vantage.desktop");
    let sys_bin = Path::new("/usr/bin/thinkpro-vantage");
    if !sys_bin.exists() || !local_bin.exists() {
        return Ok(None);
    }
    fs::remove_file(&local_bin)
        .map_err(|e| format!("Failed removing {}: {}", local_bin.display(), e))?;
    if local_desktop.exists() {
        let _ = fs::remove_file(&local_desktop);
    }
    Ok(Some(format!(
        "Removed stale local binary {} so system {} takes effect.",
        local_bin.display(),
        sys_bin.display()
    )))
}

#[tauri::command]
pub async fn remove_local_shadow_binary() -> ApiResponse<String> {
    match remove_local_shadow_files() {
        Ok(Some(msg)) => ApiResponse {
            success: true,
            data: Some(msg),
            error: None,
        },
        Ok(None) => ApiResponse {
            success: true,
            data: Some("No conflicting local binary found.".to_string()),
            error: None,
        },
        Err(err) => ApiResponse {
            success: false,
            data: None,
            error: Some(err),
        },
    }
}

#[tauri::command]
pub async fn install_app_update() -> ApiResponse<UpdateInstallResult> {
    let check = check_for_updates().await;
    let Some(info) = check.data else {
        return ApiResponse {
            success: false,
            data: None,
            error: check.error,
        };
    };

    if !info.update_available {
        return ApiResponse {
            success: true,
            data: Some(UpdateInstallResult {
                installed_version: info.current_version,
                strategy: info.strategy,
                restart_required: false,
                message: "ThinkPro Vantage is already on the latest version.".to_string(),
                warnings: Vec::new(),
            }),
            error: None,
        };
    }

    if !info.can_auto_install {
        return ApiResponse {
            success: false,
            data: None,
            error: Some(format!(
                "Automatic install is unavailable for {}. Download v{} from {}",
                info.strategy_label, info.latest_version, info.release_url
            )),
        };
    }

    let tmp_dir = match create_secure_temp_dir("tpv-update") {
        Ok(d) => d,
        Err(e) => {
            return ApiResponse {
                success: false,
                data: None,
                error: Some(e),
            }
        }
    };

    let result = perform_install(&info, &tmp_dir).await;
    let _ = fs::remove_dir_all(&tmp_dir);

    match result {
        Ok(res) => ApiResponse {
            success: true,
            data: Some(res),
            error: None,
        },
        Err(err) => ApiResponse {
            success: false,
            data: None,
            error: Some(err),
        },
    }
}

async fn perform_install(
    info: &UpdateCheckResult,
    tmp_dir: &Path,
) -> Result<UpdateInstallResult, String> {
    let mut warnings = Vec::new();
    match info.strategy {
        UpdateStrategy::AppImage => {
            let asset = info
                .asset
                .as_ref()
                .ok_or_else(|| "No matching AppImage asset found".to_string())?;
            let current_appimage = std::env::var("APPIMAGE")
                .map(PathBuf::from)
                .map_err(|_| "APPIMAGE environment variable is not set".to_string())?;
            let parent = current_appimage
                .parent()
                .ok_or_else(|| "Invalid APPIMAGE path".to_string())?;
            let staged = parent.join(format!(".{}.new", asset.name));
            download_to_file(&asset.download_url, &staged).await?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
                    .map_err(|e| format!("Failed setting executable permission: {}", e))?;
            }
            let backup = current_appimage.with_extension("AppImage.bak");
            if current_appimage.exists() {
                let _ = fs::copy(&current_appimage, &backup);
            }
            fs::rename(&staged, &current_appimage)
                .map_err(|e| format!("Failed replacing AppImage: {}", e))?;
            Ok(UpdateInstallResult {
                installed_version: info.latest_version.clone(),
                strategy: info.strategy,
                restart_required: true,
                message: format!(
                    "Updated AppImage to v{}. Restart ThinkPro Vantage to run the new version.",
                    info.latest_version
                ),
                warnings,
            })
        }
        UpdateStrategy::DebPackage => {
            let asset = info
                .asset
                .as_ref()
                .ok_or_else(|| "No matching .deb asset found".to_string())?;
            let deb_path = tmp_dir.join(&asset.name);
            download_to_file(&asset.download_url, &deb_path).await?;
            let output = tokio::process::Command::new("pkexec")
                .args(["apt-get", "install", "-y", "--reinstall"])
                .arg(&deb_path)
                .output()
                .await
                .map_err(|e| format!("Failed running pkexec apt-get: {}", e))?;
            if !output.status.success() {
                let fallback = tokio::process::Command::new("pkexec")
                    .args(["dpkg", "-i"])
                    .arg(&deb_path)
                    .output()
                    .await
                    .map_err(|e| format!("Failed running pkexec dpkg: {}", e))?;
                if !fallback.status.success() {
                    return Err(format!(
                        "Package installation failed: {}",
                        String::from_utf8_lossy(&fallback.stderr).trim()
                    ));
                }
            }
            if let Ok(Some(msg)) = remove_local_shadow_files() {
                warnings.push(msg);
            }
            Ok(UpdateInstallResult {
                installed_version: info.latest_version.clone(),
                strategy: info.strategy,
                restart_required: true,
                message: format!(
                    "Installed v{} via .deb package. Restart ThinkPro Vantage to use the update.",
                    info.latest_version
                ),
                warnings,
            })
        }
        UpdateStrategy::RpmPackage => {
            let asset = info
                .asset
                .as_ref()
                .ok_or_else(|| "No matching .rpm asset found".to_string())?;
            let rpm_path = tmp_dir.join(&asset.name);
            download_to_file(&asset.download_url, &rpm_path).await?;
            let tool = if command_exists("dnf") {
                vec!["dnf", "install", "-y"]
            } else if command_exists("zypper") {
                vec!["zypper", "--non-interactive", "install"]
            } else {
                vec!["rpm", "-Uvh"]
            };
            let output = tokio::process::Command::new("pkexec")
                .args(&tool)
                .arg(&rpm_path)
                .output()
                .await
                .map_err(|e| format!("Failed running pkexec {}: {}", tool[0], e))?;
            if !output.status.success() {
                return Err(format!(
                    "RPM installation failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ));
            }
            if let Ok(Some(msg)) = remove_local_shadow_files() {
                warnings.push(msg);
            }
            Ok(UpdateInstallResult {
                installed_version: info.latest_version.clone(),
                strategy: info.strategy,
                restart_required: true,
                message: format!(
                    "Installed v{} via .rpm package. Restart ThinkPro Vantage to use the update.",
                    info.latest_version
                ),
                warnings,
            })
        }
        UpdateStrategy::ArchPkgbuild => {
            let ver = info.latest_version.trim_start_matches('v');
            if parse_semver(ver).is_none() {
                return Err(format!("Invalid release version '{}'", ver));
            }
            let tarball_url = format!(
                "https://github.com/ArkhiMuttaqina/thinkpro-vantage/archive/refs/tags/v{}.tar.gz",
                ver
            );
            let pkgbuild_url = format!(
                "https://raw.githubusercontent.com/ArkhiMuttaqina/thinkpro-vantage/v{}/packaging/aur/PKGBUILD",
                ver
            );
            // Download the tag's PKGBUILD directly from GitHub, then let makepkg fetch/build.
            let pkgbuild_path = tmp_dir.join("PKGBUILD");
            let client = http_client()?;
            let pkgbuild_resp = client
                .get(&pkgbuild_url)
                .send()
                .await
                .map_err(|e| format!("Failed fetching PKGBUILD: {}", e))?;
            if !pkgbuild_resp.status().is_success() {
                return Err(format!(
                    "Failed fetching PKGBUILD for v{} (HTTP {})",
                    ver,
                    pkgbuild_resp.status()
                ));
            }
            let pkgbuild_text = pkgbuild_resp
                .text()
                .await
                .map_err(|e| format!("Failed reading PKGBUILD: {}", e))?;
            fs::write(&pkgbuild_path, pkgbuild_text)
                .map_err(|e| format!("Failed writing PKGBUILD: {}", e))?;

            let tarball_path = tmp_dir.join(format!("thinkpro-vantage-{}.tar.gz", ver));
            download_to_file(&tarball_url, &tarball_path).await?;

            let build_dir = tmp_dir.to_path_buf();
            let build_out = tokio::task::spawn_blocking(move || {
                Command::new("makepkg")
                    .args(["-f", "--noconfirm"])
                    .current_dir(&build_dir)
                    .output()
            })
            .await
            .map_err(|e| format!("makepkg task failed: {}", e))?
            .map_err(|e| format!("Failed running makepkg: {}", e))?;

            if !build_out.status.success() {
                return Err(format!(
                    "Arch package build failed: {}",
                    String::from_utf8_lossy(&build_out.stderr)
                        .lines()
                        .rev()
                        .take(8)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join("\n")
                ));
            }

            let pkg_file = fs::read_dir(tmp_dir)
                .map_err(|e| format!("Cannot read build directory: {}", e))?
                .flatten()
                .map(|e| e.path())
                .find(|p| {
                    let s = p.to_string_lossy();
                    s.contains(".pkg.tar.") && !s.ends_with(".sig")
                })
                .ok_or_else(|| {
                    "makepkg finished without producing a .pkg.tar.* file".to_string()
                })?;

            let install_out = tokio::process::Command::new("pkexec")
                .args(["pacman", "-U", "--noconfirm"])
                .arg(&pkg_file)
                .output()
                .await
                .map_err(|e| format!("Failed running pkexec pacman: {}", e))?;

            if !install_out.status.success() {
                return Err(format!(
                    "pacman install failed: {}",
                    String::from_utf8_lossy(&install_out.stderr).trim()
                ));
            }

            if let Ok(Some(msg)) = remove_local_shadow_files() {
                warnings.push(msg);
            }

            Ok(UpdateInstallResult {
                installed_version: info.latest_version.clone(),
                strategy: info.strategy,
                restart_required: true,
                message: format!(
                    "Built and installed v{} via pacman. Restart ThinkPro Vantage to run the new version.",
                    info.latest_version
                ),
                warnings,
            })
        }
        UpdateStrategy::Manual => Err("Manual download required on this platform".to_string()),
    }
}

/// Validate and auto-repair local app settings + TLP drop-in issues, returning
/// explicit warnings for anything requiring attention or user confirmation.
#[tauri::command]
pub async fn auto_resolve_configs(
    app: AppHandle,
    allow_privileged: bool,
) -> ApiResponse<ConfigResolutionReport> {
    let mut resolved = Vec::new();
    let mut warnings = Vec::new();

    // 1. Validate & repair local AppSettings (non-privileged, always safe).
    let mut settings = crate::settings::load_raw_app_settings(&app);
    let mut settings_dirty = false;

    if settings.battery_start_threshold < 0
        || settings.battery_stop_threshold > 100
        || settings.battery_start_threshold >= settings.battery_stop_threshold
    {
        warnings.push(ConfigIssueWarning {
            area: "settings".to_string(),
            severity: "warning".to_string(),
            message: format!(
                "Invalid saved battery thresholds ({}% / {}%); reset to safe 40% / 80%.",
                settings.battery_start_threshold, settings.battery_stop_threshold
            ),
            action: None,
        });
        settings.battery_start_threshold = 40;
        settings.battery_stop_threshold = 80;
        settings_dirty = true;
        resolved.push("Reset invalid battery threshold settings to 40%–80%.".to_string());
    }

    if !(0..=7).contains(&settings.fan_level) {
        let clamped = settings.fan_level.clamp(0, 7);
        warnings.push(ConfigIssueWarning {
            area: "settings".to_string(),
            severity: "warning".to_string(),
            message: format!(
                "Saved fan level {} was out of range (0–7); clamped to {}.",
                settings.fan_level, clamped
            ),
            action: None,
        });
        settings.fan_level = clamped;
        settings_dirty = true;
        resolved.push(format!("Clamped saved fan level to {}.", clamped));
    }

    if !matches!(
        settings.fan_mode.as_str(),
        "auto" | "manual" | "full" | "curve"
    ) {
        warnings.push(ConfigIssueWarning {
            area: "settings".to_string(),
            severity: "warning".to_string(),
            message: format!(
                "Unknown saved fan mode '{}'; reset to 'auto'.",
                settings.fan_mode
            ),
            action: None,
        });
        settings.fan_mode = "auto".to_string();
        settings_dirty = true;
        resolved.push("Reset unknown saved fan mode to 'auto'.".to_string());
    }

    if !matches!(settings.theme.as_str(), "system" | "dark" | "light") {
        settings.theme = "system".to_string();
        settings_dirty = true;
        resolved.push("Reset unknown theme value to 'system'.".to_string());
    }

    if settings_dirty {
        if let Err(err) = crate::settings::save_app_settings(app.clone(), settings).await {
            warnings.push(ConfigIssueWarning {
                area: "settings".to_string(),
                severity: "warning".to_string(),
                message: format!("Could not persist repaired app settings: {}", err),
                action: None,
            });
        }
    }

    // 2. Validate & repair fan curve points if malformed or unsorted.
    let mut curve = crate::fan_curve::load_config_from_store(&app);
    let mut curve_fixed = false;
    if curve.points.is_empty() {
        curve = crate::fan_curve::FanCurveConfig::default();
        curve_fixed = true;
        resolved.push("Restored default fan curve points (saved curve was empty).".to_string());
    } else {
        let mut normalized: Vec<crate::fan_curve::CurvePoint> = curve
            .points
            .iter()
            .map(|p| crate::fan_curve::CurvePoint {
                temp: p.temp.clamp(20, 105),
                level: p.level.clamp(0, 7),
            })
            .collect();
        normalized.sort_by_key(|p| p.temp);
        normalized.dedup_by_key(|p| p.temp);
        let changed = normalized.len() != curve.points.len()
            || normalized
                .iter()
                .zip(curve.points.iter())
                .any(|(a, b)| a.temp != b.temp || a.level != b.level);
        if changed {
            curve.points = normalized;
            curve_fixed = true;
            warnings.push(ConfigIssueWarning {
                area: "fan_curve".to_string(),
                severity: "warning".to_string(),
                message: "Saved fan curve points had out-of-range, duplicate, or unsorted entries and were normalized.".to_string(),
                action: None,
            });
            resolved.push("Normalized fan curve points order and bounds.".to_string());
        }
    }
    if curve_fixed {
        let _ = crate::fan_curve::save_config_to_store(&app, &curve);
        if let Some(fan_state) = app.try_state::<crate::fan_curve::FanCurveState>() {
            if let Ok(mut guard) = fan_state.lock() {
                guard.curve_config = curve;
            }
        }
    }

    // 3. Inspect TLP drop-in / config warnings & daemon conflicts.
    let dropin_path = format!("/{}", writer::DROPIN_FILE);
    let mut has_dropin_renames = false;
    if let Some(cfg) = tlp::tlp_config().data {
        if cfg.available {
            has_dropin_renames = cfg
                .warnings
                .iter()
                .any(|w| w.path == dropin_path && w.replacement.is_some());
        }
    }

    if has_dropin_renames {
        if allow_privileged {
            let migrated = writer::power_migrate_dropin().await;
            if migrated.success {
                resolved.push(format!(
                    "Migrated renamed TLP parameters in {}.",
                    dropin_path
                ));
            } else {
                warnings.push(ConfigIssueWarning {
                    area: "tlp".to_string(),
                    severity: "warning".to_string(),
                    message: format!(
                        "Could not auto-migrate {}: {}",
                        dropin_path,
                        migrated
                            .error
                            .unwrap_or_else(|| "authorization cancelled".to_string())
                    ),
                    action: Some("power_migrate_dropin".to_string()),
                });
            }
        } else {
            warnings.push(ConfigIssueWarning {
                area: "tlp".to_string(),
                severity: "warning".to_string(),
                message: format!(
                    "{} contains legacy TLP parameter names from an older TLP release.",
                    dropin_path
                ),
                action: Some("power_migrate_dropin".to_string()),
            });
        }
    }

    // Re-read TLP config after any migration so remaining warnings are accurate.
    if let Some(cfg) = tlp::tlp_config().data {
        if cfg.available {
            for w in cfg.warnings {
                // Skip drop-in renamed items already reported above when allow_privileged was false.
                if !allow_privileged && w.path == dropin_path && w.replacement.is_some() {
                    continue;
                }
                let msg = match &w.replacement {
                    Some(next) => format!(
                        "{} ({}:{}) was renamed to {}; update the file.",
                        w.key, w.path, w.line, next
                    ),
                    None => format!("{} ({}:{}): {}", w.key, w.path, w.line, w.message),
                };
                warnings.push(ConfigIssueWarning {
                    area: "tlp".to_string(),
                    severity: "warning".to_string(),
                    message: msg,
                    action: if w.path == dropin_path && w.replacement.is_some() {
                        Some("power_migrate_dropin".to_string())
                    } else {
                        None
                    },
                });
            }
        }
    }

    // 4. Power ownership conflicts (e.g. TLP + power-profiles-daemon).
    let ownership = arbiter::decide(&arbiter::probe_host());
    for conflict in ownership.conflicts {
        warnings.push(ConfigIssueWarning {
            area: "power".to_string(),
            severity: match conflict.severity {
                arbiter::Severity::Blocking => "blocking".to_string(),
                _ => "warning".to_string(),
            },
            message: format!("{} {}", conflict.message, conflict.remedy),
            action: None,
        });
    }

    // 5. PAM authentication health check (warn only, never auto-edit /etc/pam.d).
    let pam_health = crate::pam::check_pam_health();
    if !pam_health.is_healthy {
        warnings.push(ConfigIssueWarning {
            area: "pam".to_string(),
            severity: "blocking".to_string(),
            message: format!(
                "Malformed PAM configuration detected ({} file(s)). Open Security to repair safely.",
                pam_health.malformed_rules_found.len()
            ),
            action: Some("execute_pam_repair".to_string()),
        });
    }

    // 6. Shadow binary check (~/.local/bin vs /usr/bin).
    if let Some(msg) = check_shadow_warning() {
        warnings.push(ConfigIssueWarning {
            area: "install".to_string(),
            severity: "warning".to_string(),
            message: msg,
            action: Some("remove_local_shadow_binary".to_string()),
        });
    }

    ApiResponse {
        success: true,
        data: Some(ConfigResolutionReport { resolved, warnings }),
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison_work() {
        assert_eq!(parse_semver("0.4.0"), Some((0, 4, 0)));
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("0.4.0-rc.1"), Some((0, 4, 0)));
        assert_eq!(parse_semver("bad"), None);

        assert!(is_newer_version("0.3.1", "0.4.0"));
        assert!(is_newer_version("0.4.0", "0.4.1"));
        assert!(!is_newer_version("0.4.0", "0.4.0"));
        assert!(!is_newer_version("0.5.0", "0.4.0"));
    }

    #[test]
    fn release_url_validation_allows_github_and_rejects_foreign_hosts() {
        assert!(validate_release_url(
            "https://github.com/ArkhiMuttaqina/thinkpro-vantage/releases/download/v0.4.0/app.deb"
        )
        .is_ok());
        assert!(validate_release_url(
            "https://objects.githubusercontent.com/github-production-release-asset-123"
        )
        .is_ok());
        assert!(validate_release_url("https://evil.example/payload.deb").is_err());
        assert!(validate_release_url("http://github.com/ArkhiMuttaqina/thinkpro-vantage").is_err());
    }

    #[test]
    fn picks_matching_asset_per_strategy_and_arch() {
        let assets = vec![
            ReleaseAssetInfo {
                name: "thinkpro-vantage_v0.4.0_amd64.deb".into(),
                download_url: "https://github.com/ArkhiMuttaqina/thinkpro-vantage/a.deb".into(),
                size: 1000,
            },
            ReleaseAssetInfo {
                name: "thinkpro-vantage_v0.4.0_arm64.deb".into(),
                download_url: "https://github.com/ArkhiMuttaqina/thinkpro-vantage/b.deb".into(),
                size: 1000,
            },
            ReleaseAssetInfo {
                name: "thinkpro-vantage-v0.4.0.x86_64.rpm".into(),
                download_url: "https://github.com/ArkhiMuttaqina/thinkpro-vantage/c.rpm".into(),
                size: 1000,
            },
            ReleaseAssetInfo {
                name: "thinkpro-vantage_v0.4.0_amd64.AppImage".into(),
                download_url: "https://github.com/ArkhiMuttaqina/thinkpro-vantage/d.AppImage"
                    .into(),
                size: 1000,
            },
        ];

        assert_eq!(
            pick_best_asset(&assets, UpdateStrategy::DebPackage, "x86_64")
                .unwrap()
                .name,
            "thinkpro-vantage_v0.4.0_amd64.deb"
        );
        assert_eq!(
            pick_best_asset(&assets, UpdateStrategy::DebPackage, "aarch64")
                .unwrap()
                .name,
            "thinkpro-vantage_v0.4.0_arm64.deb"
        );
        assert_eq!(
            pick_best_asset(&assets, UpdateStrategy::RpmPackage, "x86_64")
                .unwrap()
                .name,
            "thinkpro-vantage-v0.4.0.x86_64.rpm"
        );
        assert_eq!(
            pick_best_asset(&assets, UpdateStrategy::AppImage, "x86_64")
                .unwrap()
                .name,
            "thinkpro-vantage_v0.4.0_amd64.AppImage"
        );
    }

    #[test]
    fn update_strategy_maps_channels_and_package_managers() {
        assert_eq!(
            detect_update_strategy(&InstallChannel::AppImage, &PackageManager::Pacman, true),
            UpdateStrategy::AppImage
        );
        assert_eq!(
            detect_update_strategy(&InstallChannel::System, &PackageManager::Apt, false),
            UpdateStrategy::DebPackage
        );
        assert_eq!(
            detect_update_strategy(&InstallChannel::System, &PackageManager::Pacman, true),
            UpdateStrategy::ArchPkgbuild
        );
        assert_eq!(
            detect_update_strategy(&InstallChannel::Flatpak, &PackageManager::Apt, false),
            UpdateStrategy::Manual
        );
    }
}
