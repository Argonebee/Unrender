//! Discovery only reads executable metadata and Unrender's own registration.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// Local launch preferences in priority order. Discovery never starts a browser.
#[derive(Debug, Default)]
pub struct ChromiumDiscovery {
    pub candidates: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

/// Check file type and platform launch requirements without executing the file.
pub fn is_browser_executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(any(unix, windows)))]
    true
}

impl ChromiumDiscovery {
    fn add(&mut self, path: PathBuf, source: Option<&str>) {
        // Resolve explicit relative paths once. Never pass a bare name to Command.
        let Some(path) = std::path::absolute(&path)
            .ok()
            .filter(|p| is_browser_executable(p))
        else {
            if let Some(source) = source {
                self.warnings.push(format!(
                    "Skipping {source}: missing or non-executable browser file"
                ));
            }
            return;
        };
        // Keep the launcher path (e.g. /snap/bin/chromium) for argv[0].
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !self
            .candidates
            .iter()
            .any(|p| *p == path || p.canonicalize().is_ok_and(|k| k == key))
        {
            self.candidates.push(path);
        }
    }

    fn search(&mut self, dirs: impl IntoIterator<Item = PathBuf>, names: &[&str]) {
        // An empty/relative PATH entry would implicitly trust the caller's project.
        for dir in dirs.into_iter().filter(|dir| dir.is_absolute()) {
            for name in names {
                self.add(dir.join(name), None);
            }
        }
    }

    #[cfg(windows)]
    fn system(&mut self) {
        let roots = ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(env::var_os)
            .map(PathBuf::from);
        self.search(
            roots,
            &[
                r"Google\Chrome\Application\chrome.exe",
                r"Chromium\Application\chrome.exe",
                r"Microsoft\Edge\Application\msedge.exe",
                r"BraveSoftware\Brave-Browser\Application\brave.exe",
            ],
        );
    }

    #[cfg(target_os = "macos")]
    fn system(&mut self) {
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = env::var_os("HOME") {
            roots.push(PathBuf::from(home).join("Applications"));
        }
        self.search(
            roots,
            &[
                "Google Chrome.app/Contents/MacOS/Google Chrome",
                "Chromium.app/Contents/MacOS/Chromium",
                "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
                "Brave Browser.app/Contents/MacOS/Brave Browser",
            ],
        );
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn system(&mut self) {
        self.search(
            ["/usr/bin", "/usr/local/bin", "/snap/bin"].map(PathBuf::from),
            NAMES,
        );
    }
}

#[cfg(windows)]
const NAMES: &[&str] = &[
    "chrome.exe",
    "chromium.exe",
    "msedge.exe",
    "brave.exe",
    "chrome-headless-shell.exe",
];
#[cfg(not(windows))]
const NAMES: &[&str] = &[
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
    "chrome",
    "microsoft-edge",
    "microsoft-edge-stable",
    "brave-browser",
    "brave",
    "chrome-headless-shell",
];

/// Prefer explicit settings, then the registered browser, system installs and PATH.
pub fn discover_chromium(configured: Option<&Path>) -> ChromiumDiscovery {
    let mut found = ChromiumDiscovery::default();
    if let Some(path) = configured {
        found.add(path.into(), Some("engine.executable"));
    }
    if let Some(path) = env::var_os("UNRENDER_CHROMIUM") {
        found.add(path.into(), Some("UNRENDER_CHROMIUM"));
    }
    if let Ok(dir) = crate::data_dir()
        && let Ok(path) = fs::read_to_string(dir.join("chromium.path"))
    {
        found.add(path.trim().into(), Some("chromium.path"));
    }
    found.system();
    if let Some(path) = env::var_os("PATH") {
        found.search(env::split_paths(&path), NAMES);
    }
    found
}

pub fn browser_path() -> Option<PathBuf> {
    discover_chromium(None).candidates.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executable(path: &Path) {
        fs::write(path, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }

    #[test]
    fn discovery_skips_stale_paths_and_preserves_priority() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let first = dir.join("preferred.exe");
        let second = dir.join(NAMES[0]);
        executable(&first);
        executable(&second);
        let mut found = ChromiumDiscovery::default();
        found.add(dir.join("missing"), Some("config"));
        found.add(dir.into(), Some("directory"));
        found.add(first.clone(), Some("preference"));
        found.add(first.clone(), Some("duplicate"));
        found.search([dir.into(), dir.into()], NAMES);
        assert_eq!(found.candidates, [first, second]);
        assert_eq!(found.warnings.len(), 2);
        assert!(found.warnings[0].contains("config"));
    }

    #[test]
    fn ignores_non_executables_and_relative_search_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.txt");
        fs::write(&path, b"data").unwrap();
        assert!(!is_browser_executable(&path));
        let mut found = ChromiumDiscovery::default();
        let name = "fixture.exe";
        executable(&tmp.path().join(name));
        found.search(
            [PathBuf::from(".")],
            &[tmp.path().join(name).to_str().unwrap()],
        );
        assert!(found.candidates.is_empty());
    }
}
