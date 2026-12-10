use crate::multishell;
use crate::shim;
use anyhow::Result;

pub fn run() -> Result<()> {
    // An explicit `phm use <ver>` pins a version into the multishell dir.
    if let Ok(ms_path) = std::env::var("PHM_MULTISHELL_PATH")
        && let Some(version) = multishell::read_current(&std::path::PathBuf::from(&ms_path))
    {
        println!("{}", version);
        return Ok(());
    }

    // Otherwise report what the shim resolves for the current directory.
    let cwd = std::env::current_dir()?;
    match shim::resolve_for_cwd(&cwd)? {
        Some(inst) => println!("{}", inst.version),
        None => eprintln!("No PHP version active"),
    }

    Ok(())
}
