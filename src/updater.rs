use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use serde::Deserialize;

const RELEASES_URL: &str =
    "https://api.github.com/repos/ejms07/Fighter_Management_Tracker/releases?per_page=100";
const REPOSITORY_ACCESS_HELP: &str = "GitHub could not grant access to the release repository. If a GH_TOKEN or GITHUB_TOKEN is configured, verify that it is valid, then restart the app.";
const EXPECTED_EXECUTABLE: &str = "Fighter_Management_Tracker.exe";
const MAX_DOWNLOAD_BYTES: u64 = 500 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    tag_name: String,
    draft: bool,
    assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ReleaseAsset {
    id: u64,
    name: String,
    url: String,
}

#[derive(Clone, Debug)]
pub struct AvailableUpdate {
    pub version: Version,
    pub asset_id: u64,
    pub asset_url: String,
}

#[derive(Debug)]
pub struct PreparedUpdate {
    pub executable: PathBuf,
    pub target: PathBuf,
    pub helper: PathBuf,
    staging_directory: PathBuf,
}

impl PreparedUpdate {
    pub fn cleanup(&self) -> Result<(), String> {
        std::fs::remove_dir_all(&self.staging_directory).map_err(|error| {
            format!(
                "Could not clean the staged update at {}: {error}",
                self.staging_directory.display()
            )
        })
    }
}

pub fn supported_platform() -> bool {
    cfg!(windows) && target_architecture().is_some()
}

pub fn target_architecture() -> Option<&'static str> {
    #[cfg(target_arch = "x86_64")]
    {
        Some("x64")
    }
    #[cfg(target_arch = "aarch64")]
    {
        Some("arm64")
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        None
    }
}

#[cfg(test)]
pub fn is_newer(candidate: &str, current: &str) -> Result<bool, String> {
    let candidate = parse_version(candidate)?;
    let current = parse_version(current)?;
    Ok(candidate > current)
}

fn parse_version(value: &str) -> Result<Version, String> {
    let value = value.strip_prefix('v').unwrap_or(value);
    Version::parse(value).map_err(|error| format!("invalid version '{value}': {error}"))
}

pub fn select_available_update(
    releases: &[Release],
    current: &str,
    architecture: &str,
) -> Result<Option<AvailableUpdate>, String> {
    let current = parse_version(current)?;
    let mut candidates = Vec::new();
    for release in releases.iter().filter(|release| !release.draft) {
        let Ok(version) = parse_version(&release.tag_name) else {
            continue;
        };
        if version <= current {
            continue;
        }
        let expected_name =
            format!("Fighter_Management_Tracker-{version}-windows-{architecture}.zip");
        let Some(asset) = release
            .assets
            .iter()
            .find(|asset| asset.name == expected_name)
        else {
            continue;
        };
        let url = validate_asset_url(&asset.url, asset.id)?;
        candidates.push(AvailableUpdate {
            version,
            asset_id: asset.id,
            asset_url: url.to_string(),
        });
    }
    candidates.sort_by(|left, right| right.version.cmp(&left.version));
    Ok(candidates.into_iter().next())
}

pub fn check_for_update(current: &str) -> Result<Option<AvailableUpdate>, String> {
    if !supported_platform() {
        return Err("Automatic updates are supported only on Windows.".into());
    }
    let architecture = target_architecture()
        .ok_or_else(|| "This Windows architecture is not supported.".to_owned())?;
    let client = client()?;
    let token = configured_github_token();
    let response = github_request(
        &client,
        RELEASES_URL,
        "application/vnd.github+json",
        token.as_deref(),
    )?
    .header("X-GitHub-Api-Version", "2022-11-28")
    .send()
    .map_err(|error| format!("GitHub release check failed: {error}"))?;
    if let Err(error) = github_response_error("GitHub release check", &response, token.is_some()) {
        return Err(error);
    }
    let releases: Vec<Release> = response
        .json()
        .map_err(|error| format!("GitHub returned an invalid release list: {error}"))?;
    select_available_update(&releases, current, architecture)
}

pub fn prepare_update(
    update: &AvailableUpdate,
    progress: impl Fn(u64, Option<u64>),
) -> Result<PreparedUpdate, String> {
    if !supported_platform() {
        return Err("Automatic updates are supported only on Windows.".into());
    }
    let target = std::env::current_exe()
        .map_err(|error| format!("Could not locate the running executable: {error}"))?;
    let parent = target
        .parent()
        .ok_or_else(|| "The running executable has no parent directory.".to_owned())?;
    let staging_directory =
        parent.join(format!(".fighter-management-update-{}", std::process::id()));
    if staging_directory.exists() {
        return Err(format!(
            "Update staging directory already exists: {}",
            staging_directory.display()
        ));
    }
    std::fs::create_dir(&staging_directory)
        .map_err(|error| format!("Could not create the update staging directory: {error}"))?;

    let result = (|| {
        let archive_path = staging_directory.join("release.zip");
        download_asset(&update.asset_url, update.asset_id, &archive_path, &progress)?;
        let executable = staging_directory.join(EXPECTED_EXECUTABLE);
        validate_and_extract(&archive_path, &executable)?;
        std::fs::remove_file(&archive_path)
            .map_err(|error| format!("Could not remove downloaded archive: {error}"))?;
        let helper = staging_directory.join("fighter-management-updater.exe");
        std::fs::copy(&target, &helper)
            .map_err(|error| format!("Could not stage the updater helper: {error}"))?;
        Ok(PreparedUpdate {
            executable,
            target,
            helper,
            staging_directory: staging_directory.clone(),
        })
    })();
    if result.is_err() {
        if let Err(cleanup_error) = std::fs::remove_dir_all(&staging_directory) {
            return Err(format!(
                "{}\nAdditionally, staged update cleanup failed: {cleanup_error}",
                result.unwrap_err()
            ));
        }
    }
    result
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(format!(
            "Fighter-Management-Tracker/{}",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(120))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 10 && attempt.url().scheme() == "https" {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|error| format!("Could not create the HTTPS client: {error}"))
}

fn configured_github_token() -> Option<String> {
    select_github_token(
        std::env::var("GH_TOKEN").ok(),
        std::env::var("GITHUB_TOKEN").ok(),
    )
}

fn select_github_token(gh_token: Option<String>, github_token: Option<String>) -> Option<String> {
    [gh_token, github_token]
        .into_iter()
        .flatten()
        .map(|token| token.trim().to_owned())
        .find(|token| !token.is_empty())
}

fn github_request(
    client: &reqwest::blocking::Client,
    url: &str,
    accept: &str,
    token: Option<&str>,
) -> Result<reqwest::blocking::RequestBuilder, String> {
    let mut request = client.get(url).header("Accept", accept);
    if let Some(token) = token {
        let value =
            reqwest::header::HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
                "The configured GitHub token contains invalid header characters.".to_owned()
            })?;
        request = request.header(reqwest::header::AUTHORIZATION, value);
    }
    Ok(request)
}

fn github_response_error(
    operation: &str,
    response: &reqwest::blocking::Response,
    token_present: bool,
) -> Result<(), String> {
    if response.status().is_success() {
        return Ok(());
    }
    Err(github_error_message(
        operation,
        response.status(),
        token_present,
    ))
}

fn github_error_message(
    operation: &str,
    status: reqwest::StatusCode,
    token_present: bool,
) -> String {
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::NOT_FOUND {
        let guidance = if token_present {
            "The configured GH_TOKEN or GITHUB_TOKEN is invalid or lacks read access to repository contents."
        } else {
            REPOSITORY_ACCESS_HELP
        };
        return format!("{operation} failed (HTTP {status}). {guidance}");
    }
    format!("{operation} failed (HTTP {status}). GitHub did not return a successful response.")
}

fn download_asset(
    url: &str,
    asset_id: u64,
    destination: &Path,
    progress: impl Fn(u64, Option<u64>),
) -> Result<(), String> {
    let parsed = validate_asset_url(url, asset_id)?;
    let token = configured_github_token();
    let response = github_request(
        &client()?,
        parsed.as_str(),
        "application/octet-stream",
        token.as_deref(),
    )?
    .header("X-GitHub-Api-Version", "2022-11-28")
    .send()
    .map_err(|error| format!("Update download failed: {error}"))?;
    if let Err(error) = github_response_error("Update download", &response, token.is_some()) {
        return Err(error);
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_DOWNLOAD_BYTES)
    {
        return Err("The update archive exceeds the 500 MB download limit.".into());
    }
    let total = response.content_length();
    let mut response = response;
    let mut file = File::create(destination)
        .map_err(|error| format!("Could not create the update archive: {error}"))?;
    let mut downloaded = 0_u64;
    let mut last_reported = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = response
            .read(&mut buffer)
            .map_err(|error| format!("Update download was interrupted: {error}"))?;
        if count == 0 {
            break;
        }
        downloaded = downloaded
            .checked_add(count as u64)
            .ok_or_else(|| "Downloaded byte count overflowed.".to_owned())?;
        if downloaded > MAX_DOWNLOAD_BYTES {
            return Err("The update archive exceeds the 500 MB download limit.".into());
        }
        file.write_all(&buffer[..count])
            .map_err(|error| format!("Could not write the update archive: {error}"))?;
        if downloaded == last_reported
            || downloaded - last_reported >= 256 * 1024
            || total == Some(downloaded)
        {
            progress(downloaded, total);
            last_reported = downloaded;
        }
    }
    file.sync_all()
        .map_err(|error| format!("Could not flush the update archive: {error}"))?;
    Ok(())
}

fn validate_asset_url(url: &str, asset_id: u64) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|error| format!("Release asset URL is invalid: {error}"))?;
    let expected_path =
        format!("/repos/ejms07/Fighter_Management_Tracker/releases/assets/{asset_id}");
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("api.github.com")
        || parsed.path() != expected_path
    {
        return Err(
            "Refusing to download an update from anything other than the expected GitHub API asset URL."
                .into(),
        );
    }
    Ok(parsed)
}

pub fn validate_and_extract(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|error| format!("Could not open the downloaded archive: {error}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| format!("The downloaded release is not a valid ZIP: {error}"))?;
    if archive.len() != 1 {
        return Err(format!(
            "The update ZIP must contain exactly one file; found {} entries.",
            archive.len()
        ));
    }
    let mut entry = archive
        .by_index(0)
        .map_err(|error| format!("Could not read the update ZIP entry: {error}"))?;
    if entry.is_dir() || entry.name() != EXPECTED_EXECUTABLE {
        return Err(format!(
            "The update ZIP must contain {EXPECTED_EXECUTABLE} at its root and no other files."
        ));
    }
    if entry
        .unix_mode()
        .is_some_and(|mode| mode & 0o170000 == 0o120000)
    {
        return Err("The update executable cannot be a symbolic link.".into());
    }
    if entry.size() == 0 || entry.size() > MAX_DOWNLOAD_BYTES {
        return Err("The update executable has an invalid size.".into());
    }
    let mut output = File::create(destination)
        .map_err(|error| format!("Could not create the staged executable: {error}"))?;
    let extracted = std::io::copy(
        &mut entry.by_ref().take(MAX_DOWNLOAD_BYTES + 1),
        &mut output,
    )
    .map_err(|error| format!("Could not extract the update executable: {error}"))?;
    if extracted > MAX_DOWNLOAD_BYTES {
        return Err("The extracted update executable exceeds the size limit.".into());
    }
    output
        .sync_all()
        .map_err(|error| format!("Could not flush the staged executable: {error}"))?;
    Ok(())
}

#[cfg(windows)]
pub fn launch_helper(prepared: &PreparedUpdate) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(&prepared.helper)
        .arg("--update-helper")
        .arg(std::process::id().to_string())
        .arg(&prepared.executable)
        .arg(&prepared.target)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| format!("Could not launch the Windows update helper: {error}"))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_helper(_prepared: &PreparedUpdate) -> Result<(), String> {
    Err("Installing updates is supported only on Windows.".into())
}

#[cfg(windows)]
pub fn run_helper(arguments: &[std::ffi::OsString]) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
    };

    if arguments.len() != 3 {
        return Err("The updater helper received invalid arguments.".into());
    }
    let parent_pid = arguments[0]
        .to_string_lossy()
        .parse::<u32>()
        .map_err(|_| "The updater helper received an invalid process ID.".to_owned())?;
    let staged = PathBuf::from(&arguments[1]);
    let target = PathBuf::from(&arguments[2]);
    let helper = std::env::current_exe()
        .map_err(|error| format!("The updater helper could not locate itself: {error}"))?;
    if staged.file_name().and_then(|name| name.to_str()) != Some(EXPECTED_EXECUTABLE) {
        return Err("The staged executable has an unexpected name.".into());
    }

    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent_pid) };
    if process.is_null() {
        if unsafe { GetLastError() } != ERROR_INVALID_PARAMETER {
            return Err("The updater helper could not open the parent process.".into());
        }
    } else {
        let wait_result = unsafe { WaitForSingleObject(process, INFINITE) };
        let closed = unsafe { CloseHandle(process) };
        if wait_result != WAIT_OBJECT_0 {
            return Err(format!(
                "The updater helper failed while waiting for the app (status {wait_result})."
            ));
        }
        if closed == 0 {
            return Err("The updater helper could not close the process handle.".into());
        }
    }

    let backup = target.with_extension(format!("exe.update-backup-{}", std::process::id()));
    std::fs::rename(&target, &backup)
        .map_err(|error| format!("Could not move the current executable aside: {error}"))?;
    if let Err(error) = std::fs::rename(&staged, &target) {
        let rollback = std::fs::rename(&backup, &target);
        return match rollback {
            Ok(()) => Err(format!("Could not install the new executable: {error}")),
            Err(rollback_error) => Err(format!(
                "Could not install the new executable: {error}. The rollback also failed: {rollback_error}"
            )),
        };
    }

    let staging_directory = helper
        .parent()
        .ok_or_else(|| "The updater helper has no staging directory.".to_owned())?;
    match std::process::Command::new(&target)
        .arg("--post-update-cleanup")
        .arg(&helper)
        .arg(&backup)
        .arg(staging_directory)
        .spawn()
    {
        Ok(_) => Ok(()),
        Err(error) => {
            let new_executable = staged;
            let move_new = std::fs::rename(&target, &new_executable);
            let rollback = std::fs::rename(&backup, &target);
            match (move_new, rollback) {
                (Ok(()), Ok(())) => Err(format!("Could not start the updated app: {error}")),
                (move_result, rollback_result) => Err(format!(
                    "Could not start the updated app: {error}. Recovery failed (move {:?}, rollback {:?}).",
                    move_result.err(),
                    rollback_result.err()
                )),
            }
        }
    }
}

#[cfg(windows)]
pub fn report_helper_error(error: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let text: Vec<u16> =
        format!("The Fighter Management Tracker update helper reported a problem.\n\n{error}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
    let title: Vec<u16> = "Update failed".encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(windows)]
pub fn cleanup_update_files(arguments: &[std::ffi::OsString]) -> Result<(), String> {
    if arguments.len() != 3 {
        return Err("Post-update cleanup received invalid arguments.".into());
    }
    let helper = PathBuf::from(&arguments[0]);
    let backup = PathBuf::from(&arguments[1]);
    let staging_directory = PathBuf::from(&arguments[2]);
    for _ in 0..60 {
        let helper_removed = remove_if_present(&helper);
        let backup_removed = remove_if_present(&backup);
        let directory_removed =
            !staging_directory.exists() || std::fs::remove_dir(&staging_directory).is_ok();
        if helper_removed.is_ok() && backup_removed.is_ok() && directory_removed {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err(format!(
        "Could not remove the updater files in {}.",
        staging_directory.display()
    ))
}

#[cfg(windows)]
pub fn cleanup_legacy_staging() -> Result<usize, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate the running executable: {error}"))?;
    let parent = executable
        .parent()
        .ok_or_else(|| "The running executable has no parent directory.".to_owned())?;
    cleanup_legacy_staging_in(parent)
}

#[cfg(windows)]
fn cleanup_legacy_staging_in(parent: &Path) -> Result<usize, String> {
    let mut pending = Vec::new();
    let entries = std::fs::read_dir(parent)
        .map_err(|error| format!("Could not inspect update staging files: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not inspect an update file: {error}"))?;
        let path = entry.path();
        if path.is_dir()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".fighter-management-update-"))
        {
            let contents = std::fs::read_dir(&path)
                .map_err(|error| {
                    format!(
                        "Could not inspect update staging directory {}: {error}",
                        path.display()
                    )
                })?
                .map(|entry| entry.map(|entry| entry.file_name()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| {
                    format!(
                        "Could not inspect update staging directory {}: {error}",
                        path.display()
                    )
                })?;
            if contents
                .iter()
                .all(|name| name == "fighter-management-updater.exe")
            {
                pending.push(path);
            }
        }
    }

    let discovered = pending.len();
    for _ in 0..120 {
        pending.retain(|directory| {
            let helper = directory.join("fighter-management-updater.exe");
            let helper_removed = remove_if_present(&helper).is_ok();
            if !helper_removed {
                return true;
            }
            let contents = std::fs::read_dir(directory)
                .ok()
                .and_then(|mut entries| entries.next());
            let empty = contents.is_none();
            !(empty && std::fs::remove_dir(directory).is_ok())
        });
        if pending.is_empty() {
            return Ok(discovered);
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }

    Err(format!(
        "Could not remove {} legacy update staging director{}.",
        pending.len(),
        if pending.len() == 1 { "y" } else { "ies" }
    ))
}

#[cfg(windows)]
fn remove_if_present(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn release(version: &str, asset: &str) -> Release {
        Release {
            tag_name: version.into(),
            draft: false,
            assets: vec![ReleaseAsset {
                id: 1234,
                name: asset.into(),
                url: "https://api.github.com/repos/ejms07/Fighter_Management_Tracker/releases/assets/1234"
                    .into(),
            }],
        }
    }

    #[test]
    fn compares_semantic_versions_including_prereleases() {
        assert!(is_newer("0.1.0-preview.4", "0.1.0-preview.3").unwrap());
        assert!(is_newer("v0.1.0", "0.1.0-preview.3").unwrap());
        assert!(!is_newer("0.1.0-preview.3", "0.1.0-preview.3").unwrap());
        assert!(!is_newer("0.0.9", "0.1.0-preview.3").unwrap());
    }

    #[test]
    fn selects_highest_new_release_with_exact_arch_asset() {
        let releases = vec![
            release(
                "v0.2.0",
                "Fighter_Management_Tracker-0.2.0-windows-arm64.zip",
            ),
            release("0.1.1", "Fighter_Management_Tracker-0.1.1-windows-x64.zip"),
            release(
                "0.1.0-preview.4",
                "Fighter_Management_Tracker-0.1.0-preview.4-windows-x64.zip",
            ),
        ];
        let selected = select_available_update(&releases, "0.1.0-preview.3", "x64")
            .unwrap()
            .unwrap();
        assert_eq!(selected.version, Version::new(0, 1, 1));
        assert_eq!(selected.asset_id, 1234);
        assert!(selected.asset_url.starts_with("https://api.github.com/"));
    }

    #[test]
    fn selects_token_in_environment_precedence_order() {
        assert_eq!(
            select_github_token(Some("gh-value".into()), Some("github-value".into())),
            Some("gh-value".into())
        );
        assert_eq!(
            select_github_token(Some("  ".into()), Some("github-value".into())),
            Some("github-value".into())
        );
        assert_eq!(select_github_token(None, None), None);
    }

    #[test]
    fn rejects_asset_urls_outside_expected_repository_api() {
        assert!(
            validate_asset_url("https://github.com/owner/repo/releases/asset/1234", 1234).is_err()
        );
        assert!(validate_asset_url(
            "https://api.github.com/repos/other/repo/releases/assets/1234",
            1234
        )
        .is_err());
        assert!(validate_asset_url(
            "https://api.github.com/repos/ejms07/Fighter_Management_Tracker/releases/assets/999",
            1234
        )
        .is_err());
    }

    #[test]
    fn github_requests_authenticate_only_when_token_exists() {
        let client = client().unwrap();
        let public_request = github_request(
            &client,
            "https://api.github.com/test",
            "application/octet-stream",
            None,
        )
        .unwrap()
        .build()
        .unwrap();
        assert!(!public_request
            .headers()
            .contains_key(reqwest::header::AUTHORIZATION));
        assert_eq!(
            public_request
                .headers()
                .get(reqwest::header::ACCEPT)
                .unwrap(),
            "application/octet-stream"
        );

        let private_request = github_request(
            &client,
            "https://api.github.com/test",
            "application/octet-stream",
            Some("configured-value"),
        )
        .unwrap()
        .build()
        .unwrap();
        assert_eq!(
            private_request
                .headers()
                .get(reqwest::header::AUTHORIZATION)
                .unwrap(),
            "Bearer configured-value"
        );
    }

    #[test]
    fn repository_auth_errors_are_actionable() {
        let no_token = github_error_message(
            "GitHub release check",
            reqwest::StatusCode::NOT_FOUND,
            false,
        );
        assert!(no_token.contains("GH_TOKEN"));
        assert!(no_token.contains("release repository"));
        let invalid_token =
            github_error_message("Update download", reqwest::StatusCode::UNAUTHORIZED, true);
        assert!(invalid_token.contains("invalid or lacks read access"));
    }

    #[test]
    fn rejects_zip_with_wrong_or_extra_entries() {
        let directory = tempfile::tempdir().unwrap();
        let archive_path = directory.path().join("test.zip");
        let output_path = directory.path().join(EXPECTED_EXECUTABLE);
        let file = File::create(&archive_path).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file("wrong.exe", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"not the app").unwrap();
        archive.finish().unwrap();
        assert!(validate_and_extract(&archive_path, &output_path)
            .unwrap_err()
            .contains(EXPECTED_EXECUTABLE));

        let file = File::create(&archive_path).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        for name in [EXPECTED_EXECUTABLE, "extra.txt"] {
            archive
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(b"x").unwrap();
        }
        archive.finish().unwrap();
        assert!(validate_and_extract(&archive_path, &output_path)
            .unwrap_err()
            .contains("exactly one"));
    }

    #[test]
    fn extracts_expected_executable() {
        let directory = tempfile::tempdir().unwrap();
        let archive_path = directory.path().join("test.zip");
        let output_path = directory.path().join(EXPECTED_EXECUTABLE);
        let file = File::create(&archive_path).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file(
                EXPECTED_EXECUTABLE,
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive.write_all(b"test executable").unwrap();
        archive.finish().unwrap();
        validate_and_extract(&archive_path, &output_path).unwrap();
        assert_eq!(std::fs::read(output_path).unwrap(), b"test executable");
    }

    #[cfg(windows)]
    #[test]
    fn post_update_cleanup_removes_staged_files_and_directory() {
        let directory = tempfile::tempdir().unwrap();
        let staging = directory.path().join(".fighter-management-update-test");
        std::fs::create_dir(&staging).unwrap();
        let helper = staging.join("helper.exe");
        let backup = directory.path().join("current.exe.update-backup");
        std::fs::write(&helper, b"helper").unwrap();
        std::fs::write(&backup, b"backup").unwrap();

        cleanup_update_files(&[helper.into(), backup.into(), staging.into()]).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn legacy_staging_cleanup_ignores_unrelated_contents() {
        let directory = tempfile::tempdir().unwrap();
        let staging = directory.path().join(".fighter-management-update-old");
        std::fs::create_dir(&staging).unwrap();
        std::fs::write(
            staging.join("fighter-management-updater.exe"),
            b"old helper",
        )
        .unwrap();
        std::fs::write(staging.join("unrelated.txt"), b"keep").unwrap();

        assert_eq!(cleanup_legacy_staging_in(directory.path()).unwrap(), 0);
        assert!(staging.exists());
        assert!(staging.join("unrelated.txt").exists());

        std::fs::remove_file(staging.join("unrelated.txt")).unwrap();
        assert_eq!(cleanup_legacy_staging_in(directory.path()).unwrap(), 1);
        assert!(!staging.exists());
    }
}
