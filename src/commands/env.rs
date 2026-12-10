use crate::multishell;
use crate::shell::ShellKind;
use crate::shim;
use anyhow::Result;

pub fn run(shell: ShellKind, use_on_cd: bool, silent: bool) -> Result<()> {
    // Get the parent shell's PID
    let ppid = std::os::unix::process::parent_id();

    // Create an empty multishell directory for this shell session. It stays
    // empty until an explicit `phm use <ver>` pins a version; until then `php`
    // falls through to the shim, which resolves per-repo from the cwd. This is
    // what lets child processes and non-interactive shells auto-detect.
    let ms_path = multishell::create_multishell(ppid)?;

    // Clean up stale multishell directories from dead shells
    multishell::cleanup_stale();

    // Ensure shims are up-to-date (non-fatal)
    if let Err(e) = shim::ensure_shims() {
        eprintln!("phm: warning: could not create shims: {}", e);
    }

    // Output shell initialization code
    let shim_path = shim::shim_dir()?;
    let output = crate::shell::generate_env(shell, &ms_path, &shim_path, use_on_cd, silent);
    print!("{}", output);

    Ok(())
}
