use crate::ipc;
use crate::tokens::brand;
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Cursor};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;
use zip::ZipArchive;

const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const MAX_PACKAGE_BYTES: u64 = 40 * 1024 * 1024;
const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate(String),
    Available {
        version: String,
        download_url: String,
        asset_name: String,
        minisig_url: Option<String>,
        sha256_url: Option<String>,
    },
    Installing(String),
    Installed(String),
    Error(String),
}

#[derive(Debug, Clone)]
pub enum UpdateEvent {
    Checked(Result<UpdateCheckOutcome, String>),
    Installed(Result<String, String>),
}

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpToDate(String),
    Available {
        version: String,
        download_url: String,
        asset_name: String,
        minisig_url: Option<String>,
        sha256_url: Option<String>,
    },
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

fn parse_version(tag: &str) -> Result<Version, String> {
    let cleaned = tag.trim().trim_start_matches(['v', 'V']);
    Version::parse(cleaned).map_err(|e| format!("Invalid version '{tag}': {e}"))
}

fn build_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .build();
    config.into()
}

pub fn spawn_check() -> Receiver<UpdateEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = check_latest_release();
        let _ = tx.send(UpdateEvent::Checked(result));
    });
    rx
}

fn check_latest_release() -> Result<UpdateCheckOutcome, String> {
    let agent = build_agent();
    let mut response = agent
        .get(brand::RELEASES_API_URL)
        .header("User-Agent", brand::USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Update check failed: {e}"))?;

    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_TEXT_BYTES)
        .read_to_string()
        .map_err(|e| format!("Failed to read release response: {e}"))?;
    let release: GithubRelease =
        serde_json::from_str(&body).map_err(|e| format!("Failed to parse release JSON: {e}"))?;

    let current = parse_version(env!("OCASUM_VERSION"))?;
    let latest = parse_version(&release.tag_name)?;
    if latest <= current {
        return Ok(UpdateCheckOutcome::UpToDate(format!("v{current}")));
    }

    let sha256_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.clone());

    let asset = release
        .assets
        .iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            low.starts_with("ocasum-") && low.ends_with("-windows-x64.zip")
        })
        .ok_or_else(|| format!("Release v{latest} is missing windows-x64 zip asset"))?;

    let expected_sig_name = format!("{}.minisig", asset.name);
    let minisig_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&expected_sig_name))
        .map(|a| a.browser_download_url.clone());

    Ok(UpdateCheckOutcome::Available {
        version: format!("v{latest}"),
        download_url: asset.browser_download_url.clone(),
        asset_name: asset.name.clone(),
        minisig_url,
        sha256_url,
    })
}

pub fn spawn_install(
    version: String,
    download_url: String,
    asset_name: String,
    minisig_url: Option<String>,
    sha256_url: Option<String>,
) -> Receiver<UpdateEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = download_and_install(
            &version,
            &download_url,
            &asset_name,
            minisig_url.as_deref(),
            sha256_url.as_deref(),
        );
        let _ = tx.send(UpdateEvent::Installed(result));
    });
    rx
}

fn verify_minisig(
    agent: &ureq::Agent,
    minisig_url: Option<&str>,
    bytes: &[u8],
) -> Result<(), String> {
    let Some(url) = minisig_url else {
        return Err(String::from("Release does not include a .minisig signature"));
    };
    let mut resp = agent
        .get(url)
        .header("User-Agent", brand::USER_AGENT)
        .call()
        .map_err(|e| format!("Failed to fetch signature: {e}"))?;
    let sig_text = resp
        .body_mut()
        .with_config()
        .limit(MAX_TEXT_BYTES)
        .read_to_string()
        .map_err(|e| format!("Failed to read signature: {e}"))?;

    let pub_key = PublicKey::from_base64(brand::MINISIGN_PUBLIC_KEY)
        .map_err(|e| format!("Invalid embedded public key: {e}"))?;
    let sig = Signature::decode(&sig_text)
        .map_err(|e| format!("Invalid update signature format: {e}"))?;
    pub_key
        .verify(bytes, &sig, false)
        .map_err(|_| String::from("Cryptographic signature verification failed; update rejected"))
}

fn verify_sha256(
    agent: &ureq::Agent,
    sha256_url: Option<&str>,
    asset_name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let Some(url) = sha256_url else {
        return Err(String::from("Release does not provide SHA256SUMS.txt"));
    };
    let mut resp = agent
        .get(url)
        .header("User-Agent", brand::USER_AGENT)
        .call()
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt: {e}"))?;
    let sums = resp
        .body_mut()
        .with_config()
        .limit(MAX_TEXT_BYTES)
        .read_to_string()
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {e}"))?;

    let expected = sums
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let hash = parts.next()?;
            let file = parts.next()?;
            if file.trim_start_matches('*').eq_ignore_ascii_case(asset_name) {
                Some(hash.to_ascii_lowercase())
            } else {
                None
            }
        })
        .next()
        .ok_or_else(|| format!("SHA-256 entry missing for {asset_name}"))?;

    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != expected {
        return Err(String::from("SHA-256 verification failed; package discarded"));
    }
    Ok(())
}

fn extract_binary(
    archive: &mut ZipArchive<Cursor<Vec<u8>>>,
    target_name: &str,
    out_dir: &Path,
) -> Result<Option<PathBuf>, String> {
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read archive entry: {e}"))?;
        if file.is_dir() {
            continue;
        }
        let Some(enclosed) = file.enclosed_name() else {
            continue;
        };
        let is_match = enclosed
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(target_name));
        if !is_match {
            continue;
        }
        let dest = out_dir.join(target_name);
        let mut out_file =
            File::create(&dest).map_err(|e| format!("Failed to create {target_name}: {e}"))?;
        io::copy(&mut file, &mut out_file)
            .map_err(|e| format!("Failed to extract {target_name}: {e}"))?;
        return Ok(Some(dest));
    }
    Ok(None)
}

fn download_and_install(
    version: &str,
    download_url: &str,
    asset_name: &str,
    minisig_url: Option<&str>,
    sha256_url: Option<&str>,
) -> Result<String, String> {
    let agent = build_agent();
    let mut response = agent
        .get(download_url)
        .header("User-Agent", brand::USER_AGENT)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_PACKAGE_BYTES)
        .read_to_vec()
        .map_err(|e| format!("Failed to read update package: {e}"))?;

    verify_minisig(&agent, minisig_url, &bytes)?;
    verify_sha256(&agent, sha256_url, asset_name, &bytes)?;

    let temp_dir = std::env::temp_dir().join("ocasum-update");
    if temp_dir.exists() {
        let _ = fs::remove_dir_all(&temp_dir);
    }
    fs::create_dir_all(&temp_dir).map_err(|e| format!("Failed to create temp folder: {e}"))?;

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("Invalid update zip archive: {e}"))?;

    let new_daemon = extract_binary(&mut archive, brand::DAEMON_EXE, &temp_dir)?;
    let new_ui = extract_binary(&mut archive, brand::UI_EXE, &temp_dir)?;

    if new_daemon.is_none() && new_ui.is_none() {
        return Err(String::from("Update archive did not contain Ocasum binaries"));
    }

    if ipc::is_daemon_running() {
        ipc::send_ipc("OCASUM_QUIT");
        for _ in 0..25 {
            if !ipc::is_daemon_running() {
                break;
            }
            thread::sleep(Duration::from_millis(120));
        }
    }

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let install_dir = current_exe
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| String::from("Unable to resolve install directory"))?;

    if let Some(daemon_src) = new_daemon.as_ref() {
        let daemon_dst = ipc::locate_daemon_exe().unwrap_or_else(|| install_dir.join(brand::DAEMON_EXE));
        if let Some(parent) = daemon_dst.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(daemon_src, &daemon_dst)
            .map_err(|e| format!("Failed to replace {}: {e}", brand::DAEMON_EXE))?;
        let _ = Command::new(&daemon_dst)
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn();
    }

    if let Some(ui_src) = new_ui.as_ref() {
        self_replace::self_replace(ui_src)
            .map_err(|e| format!("Failed to replace {}: {e}", brand::UI_EXE))?;
        let _ = fs::remove_dir_all(&temp_dir);
        let _ = Command::new(&current_exe)
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn();
        return Ok(format!("RESTART:{version}"));
    }

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(version.to_string())
}
