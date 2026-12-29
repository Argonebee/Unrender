use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use unrender::{data_dir, discover_chromium, is_browser_executable};

fn locate(dir: &Path, depth: u8) -> Option<PathBuf> {
    if depth > 6 {
        return None;
    }
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let ty = entry.file_type().ok()?;
        if ty.is_file()
            && matches!(
                entry.file_name().to_str(),
                Some("chrome-headless-shell.exe" | "chrome-headless-shell")
            )
        {
            return Some(path);
        }
        if ty.is_dir()
            && let Some(found) = locate(&path, depth + 1)
        {
            return Some(found);
        }
    }
    None
}
pub fn install(update: bool, offline: Option<PathBuf>, configured: Option<&Path>) -> Result<()> {
    let root = data_dir()?;
    let dir = root.join("managed-chromium");
    let path = if let Some(path) = offline {
        path.canonicalize()?
    } else {
        if !update && let Some(path) = discover_chromium(configured).candidates.first() {
            println!("Using {}", path.display());
            return Ok(());
        }
        fs::create_dir_all(&dir)?;
        let mut npx = if cfg!(windows) {
            let mut cmd = Command::new("node");
            let npm = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .map(|p| p.join("node_modules/npm/bin/npx-cli.js"))
                .find(|p| p.is_file())
                .context("install Node.js with npm or use --executable PATH")?;
            cmd.arg(npm);
            cmd
        } else {
            Command::new("npx")
        };
        let output = npx
            .args([
                "--yes",
                "@puppeteer/browsers@3.3.3",
                "install",
                "chrome-headless-shell@stable",
                "--path",
            ])
            .arg(&dir)
            .output()?;
        if !output.status.success() {
            bail!(
                "browser installation failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )
        }
        let report = String::from_utf8_lossy(&output.stdout);
        report
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(_, path)| PathBuf::from(path.trim()))
            .find(|p| p.starts_with(&dir) && p.is_file())
            .or_else(|| locate(&dir, 0))
            .context("no installed binary found")?
    };
    if !is_browser_executable(&path) {
        bail!("provide an executable browser file")
    }
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("chromium.path"),
        path.to_string_lossy().as_bytes(),
    )?;
    println!("Registered {}", path.display());
    Ok(())
}
pub fn remove() -> Result<()> {
    let root = data_dir()?;
    let record = root.join("chromium.path");
    if !record.is_file() {
        bail!("no managed registration")
    }
    let p = PathBuf::from(fs::read_to_string(&record)?);
    let managed = root.join("managed-chromium");
    if p.is_file()
        && p.starts_with(&managed)
        && p.canonicalize()?.starts_with(managed.canonicalize()?)
        && managed.canonicalize()?.parent() == Some(root.canonicalize()?.as_path())
    {
        let child = p
            .strip_prefix(&managed)?
            .components()
            .take(2)
            .collect::<PathBuf>();
        let version = managed.join(child);
        if version.parent() == Some(managed.join("chrome-headless-shell").as_path())
            && version.canonicalize()?.starts_with(managed.canonicalize()?)
            && version
                .file_name()
                .is_some_and(|v| v.to_string_lossy().contains('-'))
        {
            fs::remove_dir_all(version)?;
        }
    }
    fs::remove_file(record)?;
    println!("Removed managed registration. System browsers are unchanged.");
    Ok(())
}
