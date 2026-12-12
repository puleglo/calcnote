//! Background GitHub Releases update checker and downloader (no extra crates).

use eframe::egui;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

pub const REPO: &str = "puleglo/calcnote";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub html_url: String,
    pub body: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Downloading(ReleaseInfo),
    Downloaded {
        info: ReleaseInfo,
        archive_path: PathBuf,
        extracted_dir: Option<PathBuf>,
    },
    Error(String),
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let clean = s.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(latest_tag: &str, current: &str) -> bool {
    match (parse_semver(latest_tag), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn platform_asset_suffix() -> &'static str {
    platform_asset_suffix_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn platform_asset_suffix_for(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("windows", "x86_64") => "windows-x64.zip",
        ("windows", "aarch64") => "windows-arm64.zip",
        ("macos", "aarch64") => "macos-arm64.tar.gz",
        ("macos", "x86_64") => "macos-x64.tar.gz",
        ("linux", "x86_64") => "linux-x64.tar.gz",
        ("linux", "aarch64") => "linux-arm64.tar.gz",
        ("freebsd", "x86_64") => "freebsd-x64.tar.gz",
        _ => "",
    }
}

pub fn parse_release_json(json: &str, suffix: &str) -> Result<ReleaseInfo, String> {
    let rel: GhRelease = serde_json::from_str(json).map_err(|e| format!("Invalid GitHub response: {e}"))?;
    let asset = if suffix.is_empty() {
        None
    } else {
        rel.assets.into_iter().find(|a| a.name.ends_with(suffix))
    };
    Ok(ReleaseInfo {
        tag: rel.tag_name,
        html_url: rel.html_url,
        body: rel.body,
        asset_name: asset.as_ref().map(|a| a.name.clone()),
        download_url: asset.as_ref().map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
    })
}

fn silent_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Remove leftover `calcnote.exe.old` from a previous in-place update on Windows.
pub fn cleanup_old_binary() {
    #[cfg(target_os = "windows")]
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        let _ = std::fs::remove_file(old);
    }
}

/// Spawn a background thread to check GitHub's latest release.
pub fn spawn_check(state: Arc<Mutex<UpdateState>>, ctx: egui::Context) {
    if let Ok(mut guard) = state.lock() {
        *guard = UpdateState::Checking;
    }
    std::thread::spawn(move || {
        let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
        let ua = format!("CalcNote/{CURRENT_VERSION}");
        let output = silent_command("curl")
            .args([
                "-fsSL",
                "--max-time",
                "10",
                "-H",
                "Accept: application/vnd.github+json",
                "-H",
                &format!("User-Agent: {ua}"),
                &url,
            ])
            .output();

        let next = match output {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                match parse_release_json(&text, platform_asset_suffix()) {
                    Ok(info) => {
                        if is_newer(&info.tag, CURRENT_VERSION) {
                            UpdateState::Available(info)
                        } else {
                            UpdateState::UpToDate(info.tag)
                        }
                    }
                    Err(e) => UpdateState::Error(e),
                }
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                UpdateState::Error(if err.is_empty() {
                    format!("Update check failed (status {})", out.status)
                } else {
                    err
                })
            }
            Err(e) => UpdateState::Error(format!("Couldn't run curl: {e}")),
        };

        if let Ok(mut guard) = state.lock() {
            *guard = next;
        }
        ctx.request_repaint();
    });
}

fn downloads_dir() -> PathBuf {
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let dl = PathBuf::from(&home).join("Downloads");
        if dl.is_dir() {
            return dl;
        }
    }
    std::env::temp_dir()
}

fn extract_zip_archive(archive: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest_dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = out_path.parent() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Download the matching release archive from GitHub in a background thread.
pub fn spawn_download(info: ReleaseInfo, state: Arc<Mutex<UpdateState>>, ctx: egui::Context) {
    let Some(url) = info.download_url.clone() else {
        if let Ok(mut guard) = state.lock() {
            *guard = UpdateState::Error("No prebuilt archive found for this platform.".into());
        }
        return;
    };
    let filename = info
        .asset_name
        .clone()
        .unwrap_or_else(|| format!("calcnote-{}.bin", info.tag));
    if let Ok(mut guard) = state.lock() {
        *guard = UpdateState::Downloading(info.clone());
    }
    ctx.request_repaint();

    std::thread::spawn(move || {
        let archive_path = downloads_dir().join(&filename);
        let ua = format!("CalcNote/{CURRENT_VERSION}");
        let output = silent_command("curl")
            .args([
                "-fsSL",
                "--max-time",
                "180",
                "-H",
                &format!("User-Agent: {ua}"),
                "-o",
                &archive_path.to_string_lossy(),
                &url,
            ])
            .output();

        let next = match output {
            Ok(out) if out.status.success() && archive_path.is_file() => {
                let extracted_dir = if filename.ends_with(".zip") {
                    let dir = std::env::temp_dir().join(format!("calcnote-update-{}", info.tag));
                    let _ = std::fs::remove_dir_all(&dir);
                    extract_zip_archive(&archive_path, &dir).ok().map(|()| dir)
                } else {
                    None
                };
                UpdateState::Downloaded {
                    info,
                    archive_path,
                    extracted_dir,
                }
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                UpdateState::Error(if err.is_empty() {
                    format!("Download failed (status {})", out.status)
                } else {
                    err
                })
            }
            Err(e) => UpdateState::Error(format!("Couldn't download update: {e}")),
        };

        if let Ok(mut guard) = state.lock() {
            *guard = next;
        }
        ctx.request_repaint();
    });
}

fn find_file_recursive(dir: &Path, target_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_file_recursive(&p, target_name) {
                return Some(found);
            }
        } else if p
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        {
            return Some(p);
        }
    }
    None
}

/// On Windows, replace the running `calcnote.exe` (via rename to `.exe.old`),
/// also update `calcnote-mcp.exe` if next to it, and launch the updated binary.
#[cfg(target_os = "windows")]
pub fn install_and_restart_windows(extracted_dir: &Path) -> Result<(), String> {
    let new_exe = find_file_recursive(extracted_dir, "calcnote.exe")
        .ok_or_else(|| "calcnote.exe not found inside downloaded archive".to_string())?;
    let cur_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let old_exe = cur_exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old_exe);
    std::fs::rename(&cur_exe, &old_exe)
        .map_err(|e| format!("Couldn't replace {}: {e}", cur_exe.display()))?;
    if let Err(e) = std::fs::copy(&new_exe, &cur_exe) {
        let _ = std::fs::rename(&old_exe, &cur_exe);
        return Err(format!("Couldn't copy new binary: {e}"));
    }
    if let Some(new_mcp) = find_file_recursive(extracted_dir, "calcnote-mcp.exe") {
        let cur_mcp = cur_exe.with_file_name("calcnote-mcp.exe");
        let _ = std::fs::copy(&new_mcp, &cur_mcp);
    }
    Command::new(&cur_exe)
        .spawn()
        .map_err(|e| format!("Updated, but failed to restart: {e}"))?;
    Ok(())
}

/// Open a URL or local folder in the OS default handler.
pub fn open_external(target: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = silent_command("cmd").args(["/C", "start", "", target]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(target).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(target).spawn();
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer("v0.1.2", "0.1.1"));
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.1", "0.1.1"));
        assert!(!is_newer("v0.1.0", "0.1.1"));
    }

    #[test]
    fn release_json_picks_matching_platform_asset() {
        let json = r#"{
            "tag_name": "v0.1.2",
            "html_url": "https://github.com/puleglo/calcnote/releases/tag/v0.1.2",
            "body": "Bug fixes",
            "assets": [
                { "name": "calcnote-v0.1.2-linux-x64.tar.gz", "browser_download_url": "https://example/linux.tar.gz", "size": 4000000 },
                { "name": "calcnote-v0.1.2-windows-x64.zip", "browser_download_url": "https://example/win.zip", "size": 5242880 }
            ]
        }"#;
        let win = parse_release_json(json, platform_asset_suffix_for("windows", "x86_64")).unwrap();
        assert_eq!(win.tag, "v0.1.2");
        assert_eq!(win.asset_name.as_deref(), Some("calcnote-v0.1.2-windows-x64.zip"));
        assert_eq!(win.download_url.as_deref(), Some("https://example/win.zip"));
        assert_eq!(win.asset_size, Some(5242880));
        assert_eq!(format_size(5242880), "5.0 MB");

        let lin = parse_release_json(json, platform_asset_suffix_for("linux", "x86_64")).unwrap();
        assert_eq!(lin.asset_name.as_deref(), Some("calcnote-v0.1.2-linux-x64.tar.gz"));
    }
}
