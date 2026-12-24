//! `mantel update`, which runs the install script. Only that knows how to get a release.

use std::path::Path;
use std::process::Command;

const INSTALL: &str = include_str!("../install.sh");

/// Refuses if `exe` is another copy than the one that the script replaces.
fn is_installed(exe: &Path, home: &Path) -> Result<(), String> {
    let installed = home.join(".local/bin/mantel");
    let real = |path: &Path| {
        path.canonicalize()
            .map_err(|e| format!("cannot find {}: {e}", path.display()))
    };
    // The folder can be a link, but a program that is a link belongs to a build somewhere else.
    if !installed.is_file() || installed.is_symlink() || real(exe)? != real(&installed)? {
        return Err(format!(
            "this is {}, but updates go to {}. Run that one, or install it with install.sh",
            exe.display(),
            installed.display()
        ));
    }
    Ok(())
}

pub fn run(home: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
    is_installed(&exe, home)?;
    let status = Command::new("bash")
        .args(["-c", INSTALL])
        .status()
        .map_err(|e| format!("cannot run bash: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("the update did not finish".into())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_the_installed_program_updates() {
        let home = std::env::temp_dir().join(format!("mantel-update-{}", std::process::id()));
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let (installed, built) = (bin.join("mantel"), home.join("built"));
        std::fs::write(&built, "").unwrap();
        assert!(is_installed(&built, &home).unwrap_err().contains("built"));
        std::fs::write(&installed, "").unwrap();
        assert_eq!(is_installed(&installed, &home), Ok(()));
        assert!(is_installed(&built, &home).is_err());

        std::fs::remove_file(&installed).unwrap();
        symlink(&built, &installed).unwrap();
        assert!(is_installed(&built, &home).is_err());
        std::fs::remove_dir_all(home).unwrap();
    }
}
