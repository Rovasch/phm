use crate::version::{PhpVersion, VersionConstraint};
use anyhow::Result;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Deserialize)]
struct ComposerJson {
    require: Option<HashMap<String, String>>,
    config: Option<ComposerConfig>,
}

#[derive(Deserialize)]
struct ComposerConfig {
    platform: Option<HashMap<String, serde_json::Value>>,
}

/// Walk up from `start_dir` looking for .php-version or composer.json.
/// Per directory: .php-version, then config.platform.php, then require.php.
pub fn find_version(start_dir: &Path) -> Result<Option<VersionConstraint>> {
    let mut current = start_dir.to_path_buf();

    loop {
        // Check .php-version first (higher priority)
        let php_version_file = current.join(".php-version");
        if php_version_file.exists() {
            let content = std::fs::read_to_string(&php_version_file)?;
            if let Some(version) = PhpVersion::parse(content.trim()) {
                return Ok(Some(VersionConstraint::exact(version)));
            }
        }

        // Check composer.json
        let composer_file = current.join("composer.json");
        if composer_file.exists()
            && let Some(constraint) = parse_composer_json(&composer_file)?
        {
            return Ok(Some(constraint));
        }

        // Move to parent directory
        if !current.pop() {
            break;
        }
    }

    Ok(None)
}

fn parse_composer_json(path: &Path) -> Result<Option<VersionConstraint>> {
    Ok(constraint_from_composer(&std::fs::read_to_string(path)?))
}

// config.platform.php is the version the lockfile was resolved against, so it
// pins an exact minor; require.php is only the supported range.
fn constraint_from_composer(content: &str) -> Option<VersionConstraint> {
    let composer: ComposerJson = serde_json::from_str(content).ok()?;

    let platform = composer
        .config
        .and_then(|c| c.platform)
        .and_then(|p| p.get("php")?.as_str().and_then(PhpVersion::parse));
    if let Some(v) = platform {
        return Some(VersionConstraint::exact(v));
    }

    VersionConstraint::from_constraint(composer.require?.get("php")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(json: &str) -> Option<PhpVersion> {
        let installed = [PhpVersion::new(8, 4), PhpVersion::new(8, 6)];
        constraint_from_composer(json)?.resolve(&installed)
    }

    #[test]
    fn platform_php_wins_over_require_and_is_exact() {
        let json = r#"{"require":{"php":">=8.5"},"config":{"platform":{"php":"8.5.3"}}}"#;
        assert_eq!(
            constraint_from_composer(json).unwrap().target(),
            PhpVersion::new(8, 5)
        );
        assert_eq!(resolve(json), None);
    }

    #[test]
    fn require_php_used_without_platform() {
        let json = r#"{"require":{"php":">=8.5"},"config":{"platform":{"ext-intl":"1.0"}}}"#;
        assert_eq!(resolve(json), Some(PhpVersion::new(8, 6)));
    }
}
