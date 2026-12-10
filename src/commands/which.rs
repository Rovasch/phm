use crate::shim;
use anyhow::Result;

pub fn run() -> Result<()> {
    // Pinned: the multishell holds a symlink to the active binary.
    if let Ok(ms_path) = std::env::var("PHM_MULTISHELL_PATH") {
        let php_path = std::path::PathBuf::from(&ms_path).join("bin/php");
        if php_path.exists() {
            let resolved = std::fs::read_link(&php_path).unwrap_or(php_path);
            println!("{}", resolved.display());
            return Ok(());
        }
    }

    // Otherwise report the binary the shim resolves for the current directory.
    let cwd = std::env::current_dir()?;
    match shim::resolve_for_cwd(&cwd)? {
        Some(inst) => println!("{}", inst.bin_dir.join("php").display()),
        None => eprintln!("No PHP version active"),
    }

    Ok(())
}
