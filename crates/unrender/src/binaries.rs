use std::path::{Path, PathBuf};
pub fn browser_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("UNRENDER_CHROMIUM") {
        return Some(path.into());
    }
    if let Ok(dir) = crate::data_dir()
        && let Ok(path) = std::fs::read_to_string(dir.join("chromium.path"))
        && Path::new(path.trim()).is_file()
    {
        return Some(path.trim().into());
    }
    for root in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(root) {
            for relative in [
                "Google/Chrome/Application/chrome.exe",
                "Microsoft/Edge/Application/msedge.exe",
                "Chromium/Application/chrome.exe",
            ] {
                let p = PathBuf::from(&base).join(relative);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    for path in [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/snap/bin/chromium",
    ] {
        if Path::new(path).is_file() {
            return Some(path.into());
        }
    }
    None
}
