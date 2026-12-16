use crate::discover::PhpInstallation;
use crate::multishell::PHP_BINARIES;
use crate::version::{PhpVersion, VersionConstraint};
use crate::{composer, config, discover};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

pub fn shim_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().context("could not determine home directory")?;
    Ok(home.join(".local/state/phm/shims"))
}

pub fn shim_bin_dir() -> Result<PathBuf> {
    Ok(shim_dir()?.join("bin"))
}

pub fn create_shims() -> Result<PathBuf> {
    let bin_dir = shim_bin_dir()?;
    std::fs::create_dir_all(&bin_dir)?;

    let phm_binary = find_phm_binary()?;

    for binary in PHP_BINARIES {
        let shim_path = bin_dir.join(binary);
        let _ = std::fs::remove_file(&shim_path);
        std::os::unix::fs::symlink(&phm_binary, &shim_path)
            .with_context(|| format!("failed to create shim: {}", shim_path.display()))?;
    }

    Ok(bin_dir)
}

pub fn ensure_shims() -> Result<()> {
    let bin_dir = shim_bin_dir()?;
    let php_shim = bin_dir.join("php");

    if php_shim.is_symlink()
        && let Ok(target) = std::fs::read_link(&php_shim)
        && let Ok(our_binary) = find_phm_binary()
        && target == our_binary
    {
        return Ok(());
    }

    create_shims()?;
    Ok(())
}

pub fn remove_shims() -> Result<()> {
    let bin_dir = shim_bin_dir()?;
    if bin_dir.exists() {
        std::fs::remove_dir_all(&bin_dir)?;
    }
    Ok(())
}

/// Determine the version constraint for a directory: an explicit
/// `.php-version`/composer.json requirement, else the configured default, else
/// the highest installed version. Returns `None` only when nothing is installed.
pub fn detect_constraint(cwd: &Path) -> Result<Option<VersionConstraint>> {
    if let Some(c) = composer::find_version(cwd)? {
        return Ok(Some(c));
    }
    if let Some(ver_str) = config::get_default()? {
        let v = PhpVersion::parse(&ver_str)
            .ok_or_else(|| anyhow::anyhow!("invalid default version: {}", ver_str))?;
        return Ok(Some(VersionConstraint::exact(v)));
    }
    Ok(discover::discover_versions()?
        .last()
        .map(|i| VersionConstraint::exact(i.version)))
}

/// Resolve the PHP installation the shim would use for a directory, or `None`
/// if nothing is detected or no installed version satisfies the constraint.
/// Shared by `phm current` / `phm which` so they report what `php` will run.
pub fn resolve_for_cwd(cwd: &Path) -> Result<Option<PhpInstallation>> {
    let constraint = match detect_constraint(cwd)? {
        Some(c) => c,
        None => return Ok(None),
    };
    let installations = discover::discover_versions()?;
    let versions: Vec<PhpVersion> = installations.iter().map(|i| i.version).collect();
    Ok(constraint
        .resolve(&versions)
        .and_then(|v| installations.into_iter().find(|i| i.version == v)))
}

pub fn exec_shim(binary_name: &str, args: &[String]) -> Result<()> {
    let real_binary = match pinned_binary(std::env::var_os("PHM_MULTISHELL_PATH"), binary_name) {
        Some(path) => path,
        None => resolve_binary(binary_name)?,
    };

    use std::os::unix::process::CommandExt;
    let err = std::process::Command::new(&real_binary).args(args).exec();

    Err(err.into())
}

/// The binary an explicit `phm use <ver>` pinned for this shell, if any. A pin
/// made mid-session leaves zsh/bash with `php` hashed to the shim, so the shim
/// must honour the pin itself. A broken pin link falls through to resolution.
fn pinned_binary(ms_path: Option<std::ffi::OsString>, binary_name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(ms_path?).join("bin").join(binary_name);
    path.exists().then_some(path)
}

fn resolve_binary(binary_name: &str) -> Result<PathBuf> {
    let cwd = std::env::current_dir()?;

    let constraint = detect_constraint(&cwd)?
        .ok_or_else(|| anyhow::anyhow!("no PHP versions installed. Run: phm install <version>"))?;

    let installations = discover::discover_versions()?;
    let versions: Vec<PhpVersion> = installations.iter().map(|i| i.version).collect();
    let resolved = constraint.resolve(&versions).ok_or_else(|| {
        anyhow::anyhow!(
            "no installed PHP satisfies constraint for {}",
            constraint.target()
        )
    })?;

    let installation = installations
        .iter()
        .find(|i| i.version == resolved)
        .unwrap();
    let real_binary = installation.bin_dir.join(binary_name);

    if !real_binary.exists() {
        bail!(
            "'{}' not found in PHP {} ({})",
            binary_name,
            resolved,
            installation.bin_dir.display()
        );
    }
    Ok(real_binary)
}

const ZSHENV_MARKER: &str = "# phm shims";

pub fn inject_zshenv() -> Result<bool> {
    let home = dirs::home_dir().context("could not determine home directory")?;
    let zshenv = home.join(".zshenv");
    let bin_dir = shim_bin_dir()?;
    let line = format!(
        "export PATH=\"{}:$PATH\" {}",
        bin_dir.display(),
        ZSHENV_MARKER
    );

    if let Ok(content) = std::fs::read_to_string(&zshenv)
        && content.contains(ZSHENV_MARKER)
    {
        return Ok(false);
    }

    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&zshenv)?;

    writeln!(file)?;
    writeln!(file, "{}", line)?;

    Ok(true)
}

pub fn remove_zshenv() -> Result<bool> {
    let home = dirs::home_dir().context("could not determine home directory")?;
    let zshenv = home.join(".zshenv");

    if !zshenv.exists() {
        return Ok(false);
    }

    let content = std::fs::read_to_string(&zshenv)?;
    if !content.contains(ZSHENV_MARKER) {
        return Ok(false);
    }

    let filtered: Vec<&str> = content
        .lines()
        .filter(|line| !line.contains(ZSHENV_MARKER))
        .collect();
    std::fs::write(&zshenv, filtered.join("\n") + "\n")?;

    Ok(true)
}

fn find_phm_binary() -> Result<PathBuf> {
    if let Ok(output) = std::process::Command::new("which").arg("phm").output()
        && output.status.success()
    {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !path.is_empty() {
            return Ok(PathBuf::from(path));
        }
    }

    std::env::current_exe().context("could not determine phm binary path")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_binary_is_used_only_when_the_pin_resolves() {
        let ms = std::env::temp_dir().join(format!("phm-pin-test-{}", std::process::id()));
        let bin = ms.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let ms_os = Some(ms.clone().into_os_string());

        assert_eq!(pinned_binary(None, "php"), None);
        assert_eq!(pinned_binary(ms_os.clone(), "php"), None);

        let real = ms.join("real-php");
        std::fs::write(&real, "").unwrap();
        std::os::unix::fs::symlink(&real, bin.join("php")).unwrap();
        assert_eq!(pinned_binary(ms_os.clone(), "php"), Some(bin.join("php")));

        std::fs::remove_file(&real).unwrap();
        assert_eq!(pinned_binary(ms_os, "php"), None);

        std::fs::remove_dir_all(&ms).unwrap();
    }
}
