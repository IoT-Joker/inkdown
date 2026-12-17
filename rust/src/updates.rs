//! Use the same GitHub stable manifest as Inkdown 1.x. Never install automatically
//! on startup. The user starts the download and launches the verified setup.
use super::*;
use semver::Version;
use serde::Deserialize;
use std::sync::mpsc::{Receiver, TryRecvError};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALGORITHM, CryptHashCertificate2};

const VERSION: &str = env!("CARGO_PKG_VERSION");
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    #[serde(default)]
    size: usize,
}
#[derive(Debug, PartialEq, Eq, Clone)]
struct Package {
    version: Version,
    url: String,
    size: usize,
    hash: String,
}
fn sha256(data: &[u8]) -> Option<String> {
    use std::fmt::Write;
    let mut digest = [0u8; 32];
    let mut size = 32;
    let ok = unsafe {
        CryptHashCertificate2(
            BCRYPT_SHA256_ALGORITHM,
            0,
            null(),
            data.as_ptr(),
            data.len().try_into().ok()?,
            digest.as_mut_ptr(),
            &mut size,
        )
    };
    if ok == 0 || size != 32 {
        return None;
    }
    let mut result = String::with_capacity(64);
    for n in digest {
        write!(&mut result, "{n:02x}").ok()?;
    }
    Some(result)
}
impl Package {
    fn valid(&self, data: &[u8]) -> bool {
        data.len() == self.size
            && data.starts_with(b"MZ")
            && sha256(data).as_ref() == Some(&self.hash)
    }
    fn download(&self) -> Option<Vec<u8>> {
        let bytes = network::installer(&self.url, self.size)?;
        self.valid(&bytes).then_some(bytes)
    }
    fn launch(&self, bytes: &[u8], root: &Path) -> std::io::Result<()> {
        use std::io::{Read, Write};
        use std::os::windows::fs::OpenOptionsExt;
        if !self.valid(bytes) {
            return Err(std::io::Error::other("Invalid installer digest"));
        }
        let dir = root.join("updates");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!(
            "Inkdown-Setup-{}-{}-{}.exe",
            self.version,
            std::process::id(),
            unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
        ));
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // Preserve Windows attachment checks for this internet download.
        let mut zone = path.as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        std::fs::write(
            zone,
            format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={}\r\n", self.url),
        )?;
        let mut pinned = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
            .open(&path)?;
        let mut written = Vec::with_capacity(self.size);
        (&mut pinned)
            .take(self.size as u64 + 1)
            .read_to_end(&mut written)?;
        if !self.valid(&written) {
            return Err(std::io::Error::other("File changed"));
        }
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                wide("open").as_ptr(),
                wide(&path.to_string_lossy()).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize <= 32 {
            return Err(std::io::Error::other("Setup not started"));
        }
        Ok(())
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
enum ResultState {
    #[default]
    Idle,
    Checking,
    NoChannel,
    Current,
    Failed,
    Download(Package),
    Downloading,
    Retry(Package),
    Ready(Package, Vec<u8>),
}
// JSON is a YAML subset accepted by electron-updater. Our publisher writes
// both hashes from the same binary so native and legacy clients agree.
#[derive(Deserialize)]
struct Manifest {
    version: String,
    path: String,
    sha512: String,
    files: Vec<ManifestFile>,
}
#[derive(Deserialize)]
struct ManifestFile {
    url: String,
    sha512: String,
    sha256: String,
    size: usize,
}
fn manifest(bytes: &[u8], installed: &str) -> Option<ResultState> {
    use base64::Engine;
    let m: Manifest = serde_json::from_slice(bytes).ok()?;
    let version = Version::parse(&m.version).ok()?;
    if version.major < 2
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || m.files.len() != 1
    {
        return None;
    }
    let f = m.files.into_iter().next()?;
    let name = format!("Inkdown-Setup-{version}.exe");
    if m.path != name
        || f.url != name
        || f.sha512 != m.sha512
        || base64::engine::general_purpose::STANDARD
            .decode(&f.sha512)
            .ok()?
            .len()
            != 64
    {
        return None;
    }
    let url = format!("https://github.com/IoT-Joker/inkdown/releases/download/v{version}/{name}");
    validate(
        version,
        url,
        f.size,
        f.sha256,
        Version::parse(installed).ok()?,
    )
}
fn validate(
    version: Version,
    url: String,
    size: usize,
    hash: String,
    current: Version,
) -> Option<ResultState> {
    let hash = hash.to_ascii_lowercase();
    if hash.len() != 64
        || !hash.bytes().all(|c| c.is_ascii_hexdigit())
        || !(1..=96 * 1024 * 1024).contains(&size)
    {
        return None;
    }
    if version <= current {
        return Some(ResultState::Current);
    }
    Some(ResultState::Download(Package {
        version,
        url,
        size,
        hash,
    }))
}
fn discover() -> Option<ResultState> {
    network::latest_manifest()
        .and_then(|data| manifest(&data, VERSION))
        .or_else(|| network::releases().and_then(|bytes| inspect(&bytes, VERSION)))
}
fn inspect(bytes: &[u8], installed: &str) -> Option<ResultState> {
    let current = Version::parse(installed).ok()?;
    let releases: Vec<Release> = serde_json::from_slice(bytes).ok()?;
    let mut best = None::<(Version, Asset, String)>;
    for release in releases {
        let Some(v) = release
            .tag_name
            .strip_prefix('v')
            .and_then(|tag| Version::parse(tag).ok())
        else {
            continue;
        };
        if release.draft
            || !v.build.is_empty()
            || v.major < 2
            || (release.prerelease && current.pre.is_empty())
            || release.prerelease == v.pre.is_empty()
        {
            continue;
        }
        let file = if v.pre.is_empty() {
            format!("Inkdown-Setup-{v}.exe")
        } else {
            format!("Inkdown-Rust-Setup-{v}.exe")
        };
        let url = format!("https://github.com/IoT-Joker/inkdown/releases/download/v{v}/{file}");
        if let Some(asset) = release
            .assets
            .into_iter()
            .find(|a| a.name == file && a.browser_download_url == url)
            && best.as_ref().is_none_or(|(other, _, _)| v > *other)
        {
            best = Some((v, asset, url));
        }
    }
    let Some((version, a, url)) = best else {
        return Some(ResultState::NoChannel);
    };
    let hash = a.digest?.strip_prefix("sha256:")?.to_owned();
    validate(version, url, a.size, hash, current)
}
#[derive(Default)]
pub struct Updates {
    state: ResultState,
    pending: Option<Receiver<ResultState>>,
    started: Option<Instant>,
    automatic: bool,
    pub install_on_close: bool,
    spinner: usize,
}
impl Updates {
    pub fn label(&self, prefs: &preferences::Prefs) -> String {
        let tr = |a, b| prefs.tr(a, b);
        use ResultState::*;
        match &self.state {
            Checking | Downloading => format!(
                "{}  {}",
                ["◐", "◓", "◑", "◒"][self.spinner % 4],
                if matches!(self.state, Downloading) {
                    tr("正在下载并校验", "Downloading and verifying")
                } else {
                    tr("正在检查", "Checking")
                }
            ),
            NoChannel => tr("暂无适用版本", "No compatible release").into(),
            Current => tr("已是最新", "Up to date").into(),
            Failed => tr("检查失败 · 重试", "Check failed · Retry").into(),
            Download(p) => format!(
                "↓  {} {}  ({:.1} MB)",
                tr("下载", "Download"),
                p.version,
                p.size as f64 / 1_000_000.
            ),
            Retry(p) => format!(
                "{} {}",
                tr(
                    "下载或校验失败 · 重试",
                    "Download or verification failed · Retry"
                ),
                p.version
            ),
            Ready(p, _) => format!(
                "{} {}",
                tr("已校验 · 安装", "Verified · Install"),
                p.version
            ),
            Idle => String::new(),
        }
    }
    pub fn checking(&self) -> bool {
        self.pending.is_some()
    }
    fn start(&mut self, automatic: bool) {
        if self.checking() {
            return;
        }
        let target = match &self.state {
            ResultState::Download(p) | ResultState::Retry(p) => Some(p.clone()),
            _ => None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.automatic = automatic;
        self.pending = Some(rx);
        self.state = if target.is_some() {
            ResultState::Downloading
        } else {
            ResultState::Checking
        };
        self.started = Some(Instant::now());
        self.spinner = 0;
        let _ = std::thread::Builder::new()
            .name("inkdown-update".into())
            .spawn(move || {
                let state = if let Some(p) = target {
                    match p.download() {
                        Some(bytes) => ResultState::Ready(p, bytes),
                        None => ResultState::Retry(p),
                    }
                } else {
                    discover().unwrap_or(ResultState::Failed)
                };
                let _ = tx.send(state);
            });
    }
}
impl App {
    pub fn launch_update(&mut self) -> bool {
        let ResultState::Ready(package, bytes) = &self.updates.state else {
            return false;
        };
        if let Some(root) = self.settings.as_deref().and_then(Path::parent)
            && package.launch(bytes, root).is_ok()
        {
            return true;
        }
        self.notify(self.prefs.tr(
            "安装程序未启动，可从帮助菜单重试",
            "Setup did not start. Retry from Help.",
        ));
        false
    }
    pub fn check_release(&mut self) {
        if matches!(self.updates.state, ResultState::Ready(..)) {
            self.updates.install_on_close = unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) != 0 };
            return;
        }
        self.updates.start(false);
        commands::refresh_update(self);
        self.notify(self.updates.label(&self.prefs));
    }
    pub fn poll_release(&mut self) {
        let u = &mut self.updates;
        if u.started.is_none() && self.prefs.auto_check && !self.history.secondary {
            u.start(true);
        }
        let Some(rx) = &u.pending else {
            return;
        };
        let elapsed = u.started.map_or(0, |t| t.elapsed().as_millis());
        let timeout = if u.state == ResultState::Downloading {
            150_000
        } else {
            30_000
        };
        match rx.try_recv() {
            Ok(state) => u.state = state,
            Err(TryRecvError::Empty) if elapsed < timeout => {
                let frame = (elapsed / 170) as usize;
                if frame != u.spinner {
                    u.spinner = frame;
                    commands::refresh_update(self);
                }
                return;
            }
            Err(_) => u.state = ResultState::Failed,
        }
        u.pending = None;
        if !u.automatic || matches!(u.state, ResultState::Download(_)) {
            self.notify(self.updates.label(&self.prefs));
        }
        commands::refresh_update(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(version: &str) -> serde_json::Value {
        let name = if version.contains('-') {
            format!("Inkdown-Rust-Setup-{version}.exe")
        } else {
            format!("Inkdown-Setup-{version}.exe")
        };
        let url =
            format!("https://github.com/IoT-Joker/inkdown/releases/download/v{version}/{name}");
        serde_json::json!({"tag_name":format!("v{version}"),"draft":false,"prerelease":version.contains('-'),"assets":[{"name":name,"browser_download_url":url,"size":7,"digest":format!("sha256:{}",sha256(b"MZhello").unwrap())}]})
    }
    #[test]
    fn unified_feed_checks_name_version_and_both_client_checksums() {
        use base64::Engine;
        let sha = base64::engine::general_purpose::STANDARD.encode([0u8; 64]);
        let data=serde_json::json!({"version":"2.0.0","path":"Inkdown-Setup-2.0.0.exe","sha512":sha,
            "files":[{"url":"Inkdown-Setup-2.0.0.exe","sha512":sha,"sha256":sha256(b"MZhello").unwrap(),"size":7}]}).to_string();
        for from in ["1.6.0", "2.0.0-beta.1"] {
            let Some(ResultState::Download(p)) = manifest(data.as_bytes(), from) else {
                panic!()
            };
            assert!(p.valid(b"MZhello") && !p.valid(b"MZworld"));
            assert!(p.url.ends_with("/v2.0.0/Inkdown-Setup-2.0.0.exe"));
        }
        for from in ["2.0.0", "2.1.0"] {
            assert_eq!(manifest(data.as_bytes(), from), Some(ResultState::Current));
        }
        for invalid in [
            data.replace("2.0.0", "2.0.0-beta.1"),
            data.replace("Inkdown-Setup", "../Inkdown-Setup"),
            data.replace("sha256", "other"),
            data.replacen(&sha, "abc", 1),
        ] {
            assert!(manifest(invalid.as_bytes(), "1.6.0").is_none());
        }
    }
    fn verify_upgrade(bytes: &[u8]) -> Package {
        let Some(ResultState::Download(p)) = manifest(bytes, "2.0.0") else {
            panic!("manifest did not identify an upgrade from 2.0.0")
        };
        for installed in ["1.6.0", "2.0.1"] {
            assert_eq!(
                manifest(bytes, installed),
                Some(ResultState::Download(p.clone()))
            );
        }
        assert_eq!(
            manifest(bytes, &p.version.to_string()),
            Some(ResultState::Current)
        );
        p
    }

    #[test]
    #[ignore = "requires the packaged stable release"]
    fn packaged_feed() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../release/Inkdown-{VERSION}"));
        let p = verify_upgrade(&std::fs::read(dir.join("latest.yml")).unwrap());
        assert_eq!(p.version, Version::parse(VERSION).unwrap());
        let installer = std::fs::read(dir.join(format!("Inkdown-Setup-{VERSION}.exe"))).unwrap();
        assert!(p.valid(&installer));
    }

    #[test]
    #[ignore = "requires the published GitHub release"]
    fn production_feed() {
        let bytes = network::latest_manifest().expect("cannot load latest.yml");
        let p = verify_upgrade(&bytes);
        assert!(p.version >= Version::parse(VERSION).unwrap());
        assert!(p.download().is_some());
        eprintln!(
            "Verified latest.yml, {} {} bytes, SHA256 {}",
            p.version, p.size, p.hash
        );
    }
    #[test]
    fn check_sha256_and_tampered_downloads() {
        assert_eq!(
            sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let json = serde_json::json!([release("2.0.0-beta.2")]).to_string();
        let Some(ResultState::Download(p)) = inspect(json.as_bytes(), "2.0.0-beta.1") else {
            panic!()
        };
        assert!(p.valid(b"MZhello"));
        assert!(!p.valid(b"MZhellO") && !p.valid(b"MZhell"));
        assert_eq!(
            inspect(
                json.replace("github.com", "example.org").as_bytes(),
                "2.0.0-beta.1"
            ),
            Some(ResultState::NoChannel)
        );
        assert!(inspect(json.replace("sha256:", "sha1:").as_bytes(), "2.0.0-beta.1").is_none());
        assert!(
            inspect(
                json.replace("\"size\":7", "\"size\":999999999").as_bytes(),
                "2.0.0-beta.1"
            )
            .is_none()
        );
    }
    #[test]
    fn beta_and_stable_channel_order() {
        let mut draft = release("3.0.0");
        draft["draft"] = true.into();
        let json = serde_json::json!([
            release("2.0.0-beta.10"),
            release("2.0.0-beta.2"),
            draft,
            release("1.6.0")
        ])
        .to_string();
        assert!(
            matches!(inspect(json.as_bytes(),"2.0.0-beta.3"),Some(ResultState::Download(p)) if p.version.to_string()=="2.0.0-beta.10")
        );
        assert_eq!(
            inspect(json.as_bytes(), "2.0.0"),
            Some(ResultState::NoChannel)
        );
        let json = serde_json::json!([release("2.0.0"), release("2.1.0-beta.1")]).to_string();
        assert_eq!(
            inspect(json.as_bytes(), "2.0.0"),
            Some(ResultState::Current)
        );
        let json = serde_json::json!([release("2.0.0")]).to_string();
        assert!(matches!(
            inspect(json.as_bytes(), "2.0.0-beta.1"),
            Some(ResultState::Download(_))
        ));
        assert!(inspect(b"not a release", VERSION).is_none());
    }
}
