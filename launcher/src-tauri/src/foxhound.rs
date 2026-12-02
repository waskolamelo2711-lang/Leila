//! The Foxhound engine: what Leila bundles, installs beside the previous engine, and updates
//! without ever overwriting it in place.
//!
//! The engine is the `victory` command-line program from `readmet3xt-lab/foxhound` at the commit
//! recorded in `engine/FOXHOUND`. It is unpacked into `<install>/foxhound`, not into
//! `<install>/engine`: the previous engine stays untouched there, so a failed Foxhound start can
//! always fall back to it.
//!
//! `foxhound.txt`, three lines as `engine.txt` has, says which build this is:
//!
//! 1. the upstream commit the binary was built from;
//! 2. the SHA-256 of the `victory.exe` beside it;
//! 3. the shader translator's fingerprint (`engine/translator-key.ps1`).
//!
//! An optional `capabilities.txt`, written by the build script, lists what this build carries on
//! top of upstream (for example `f4-overlay`). The launcher reads it before setting an option the
//! upstream command line does not know.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/foxhound_files.rs"));
}

pub const MANIFEST: &str = "foxhound.txt";
pub const CAPABILITIES: &str = "capabilities.txt";
const EXE: &str = "victory.exe";

fn line(text: &str, index: usize) -> Option<String> {
    text.lines().nth(index).map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

fn embedded_text(name: &str) -> Option<String> {
    embedded::FILES.iter().find(|(n, _)| *n == name).map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
}

pub fn bundled() -> bool {
    embedded::FILES.iter().any(|(name, _)| *name == EXE)
}

/// The upstream commit this Leila build carries.
pub fn commit() -> Option<String> {
    line(&embedded_text(MANIFEST)?, 0)
}

/// The SHA-256 of the bundled `victory.exe`; what `engine.txt`'s second line is for the old
/// engine, and what an installed copy is checked against.
pub fn version() -> Option<String> {
    line(&embedded_text(MANIFEST)?, 1)
}

pub fn translator() -> Option<String> {
    let text = embedded_text(MANIFEST)?;
    line(&text, 2).or_else(|| line(&text, 1))
}

pub fn dir(install: &Path) -> PathBuf {
    install.join("foxhound")
}

pub fn exe(install: &Path) -> PathBuf {
    dir(install).join(EXE)
}

pub fn manifest_path(install: &Path) -> PathBuf {
    dir(install).join(MANIFEST)
}

pub fn backups_dir(install: &Path) -> PathBuf {
    install.join("engine-backups")
}

fn installed_text(install: &Path) -> Option<String> {
    std::fs::read_to_string(manifest_path(install)).ok()
}

/// The commit of the copy in the install folder (not the one this Leila build carries).
pub fn installed_commit(install: &Path) -> Option<String> {
    line(&installed_text(install)?, 0)
}

pub fn installed_version(install: &Path) -> Option<String> {
    line(&installed_text(install)?, 1)
}

pub fn ready(install: &Path) -> bool {
    exe(install).is_file() && installed_version(install).is_some() && installed_version(install) == version()
}

/// What this build adds on top of upstream, as the build script wrote it down. The installed
/// copy's list wins: an install made from another Leila build may carry more or less.
pub fn capabilities(install: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(dir(install).join(CAPABILITIES)).ok().or_else(|| embedded_text(CAPABILITIES));
    text.map(|t| {
        t.lines()
            .map(|l| l.split('#').next().unwrap_or_default().trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    })
    .unwrap_or_default()
}

pub fn has_capability(install: &Path, name: &str) -> bool {
    capabilities(install).iter().any(|c| c.eq_ignore_ascii_case(name))
}

fn sha256(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    Ok(Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect())
}

fn stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn remove_dir(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
}

/// Moves `from` to `to`, retrying briefly: Windows can refuse a folder rename while a file in it
/// is still closing.
fn move_dir(from: &Path, to: &Path) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..20 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = e.to_string();
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        }
    }
    Err(format!("could not move {} to {}: {last}", from.display(), to.display()))
}

fn prune_backups(install: &Path) {
    let dir = backups_dir(install);
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("foxhound-")))
        .collect();
    dirs.sort();
    while dirs.len() > 2 {
        remove_dir(&dirs.remove(0));
    }
}

/// Unpacks this build's Foxhound into `<install>/foxhound`, after keeping the copy that was there
/// under `<install>/engine-backups`. Returns whether anything was written.
///
/// Nothing is replaced in place: the files are written to `foxhound.new`, checked against the
/// manifest's hash, and only then swapped in. A failed write leaves the previous copy working.
pub fn unpack(install: &Path) -> Result<bool, String> {
    if !bundled() {
        return Err("This build of Leila has no Foxhound engine inside it.".into());
    }
    let root = dir(install);
    if ready(install) && exe(install).is_file() {
        return Ok(false);
    }

    std::fs::create_dir_all(install).map_err(|e| e.to_string())?;
    let temp = install.join("foxhound.new");
    remove_dir(&temp);
    std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;

    let extract = || -> Result<(), String> {
        for (name, bytes) in embedded::FILES {
            let to = temp.join(name);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&to, bytes).map_err(|e| format!("could not write {}: {e}", to.display()))?;
        }
        if !temp.join(EXE).is_file() {
            return Err("the bundled Foxhound engine has no victory.exe".into());
        }
        if let Some(expected) = version() {
            let got = sha256(&temp.join(EXE))?;
            if got != expected {
                return Err(format!("the bundled Foxhound engine does not match its manifest (expected {expected}, got {got})"));
            }
        }
        // The shader translator's key goes with the installed copy, as `engine.txt` does for the
        // old engine: the next Leila build can tell whether a new preload is needed.
        if let Some(text) = embedded_text(MANIFEST) {
            std::fs::write(temp.join(MANIFEST), text).map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    if let Err(e) = extract() {
        remove_dir(&temp);
        return Err(e);
    }

    // The previous copy is kept whole, never patched over. A partial folder (no exe) is not worth
    // keeping.
    let mut backup = None;
    if root.exists() {
        if root.join(EXE).is_file() {
            let backups = backups_dir(install);
            std::fs::create_dir_all(&backups).map_err(|e| e.to_string())?;
            let previous = installed_commit(install).or_else(|| installed_version(install).map(|v| v.chars().take(12).collect()));
            let name = format!("foxhound-{}-{}", previous.unwrap_or_else(|| "unknown".into()), stamp());
            let to = backups.join(name);
            move_dir(&root, &to)?;
            backup = Some(to);
        } else {
            remove_dir(&root);
        }
    }

    if let Err(e) = move_dir(&temp, &root) {
        // Put the previous copy back so the fallback engine is still the one that worked.
        if let Some(backup) = &backup {
            let _ = std::fs::rename(backup, &root);
        }
        remove_dir(&temp);
        return Err(format!("could not install Foxhound: {e}"));
    }
    prune_backups(install);
    Ok(true)
}

/// The Foxhound copies kept under `engine-backups`, oldest first.
pub fn backups(install: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(backups_dir(install)) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join(EXE).is_file())
        .collect();
    dirs.sort();
    dirs
}

/// Puts the newest kept copy back in place. The copy being replaced is kept as well, so this can
/// be done again. Returns the folder that was restored.
pub fn restore_previous(install: &Path) -> Result<Option<PathBuf>, String> {
    let mut kept = backups(install);
    let Some(restore) = kept.pop() else { return Ok(None) };
    let root = dir(install);
    if root.exists() {
        let backups = backups_dir(install);
        std::fs::create_dir_all(&backups).map_err(|e| e.to_string())?;
        let aside = backups.join(format!("foxhound-replaced-{}", stamp()));
        move_dir(&root, &aside)?;
    }
    move_dir(&restore, &root)?;
    Ok(Some(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(commit: &str, hash: &str, translator: &str) -> String {
        format!("{commit}\n{hash}\n{translator}")
    }

    #[test]
    fn reads_the_three_manifest_lines() {
        let text = manifest("7dbcdcb1db820785b7134db9a33a34c2c6a9b64d", "abc123", "translator");
        assert_eq!(line(&text, 0).as_deref(), Some("7dbcdcb1db820785b7134db9a33a34c2c6a9b64d"));
        assert_eq!(line(&text, 1).as_deref(), Some("abc123"));
        assert_eq!(line(&text, 2).as_deref(), Some("translator"));
        assert_eq!(line(&text, 3), None);
    }

    #[test]
    fn blank_lines_are_not_values() {
        let text = manifest("", "hash", "");
        assert_eq!(line(&text, 0), None);
        assert_eq!(line(&text, 1).as_deref(), Some("hash"));
        assert_eq!(line(&text, 2), None);
    }

    #[test]
    fn capabilities_ignore_comments_and_blank_lines() {
        let text = "# written by the build\nf4-overlay\n\n  native-output  # a note\n";
        let list: Vec<String> = text
            .lines()
            .map(|l| l.split('#').next().unwrap_or_default().trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(list, ["f4-overlay", "native-output"]);
    }

    /// The engine resources are gitignored, so a plain checkout has none. The package build sets
    /// `LEILA_REQUIRE_BUNDLED=1` once `resources/foxhound` is built: there, a missing engine must
    /// fail instead of letting these checks pass without testing anything.
    fn bundled_or_skip() -> bool {
        if bundled() {
            return true;
        }
        assert_ne!(
            std::env::var("LEILA_REQUIRE_BUNDLED").ok().as_deref(),
            Some("1"),
            "this build was expected to embed resources/foxhound"
        );
        false
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("leila-foxhound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unpack_installs_beside_the_previous_engine_and_leaves_it_alone() {
        if !bundled_or_skip() {
            return;
        }
        let install = scratch("install");
        // The fallback engine an earlier Leila installed: it must survive a Foxhound install.
        let victory = install.join("engine");
        std::fs::create_dir_all(&victory).unwrap();
        std::fs::write(victory.join("victory.exe"), b"previous engine").unwrap();
        std::fs::write(victory.join("engine.txt"), "base\nhash\ntranslator").unwrap();

        assert!(unpack(&install).unwrap(), "the first unpack writes the engine");
        assert!(exe(&install).is_file(), "Foxhound is installed in <install>/foxhound");
        assert_eq!(installed_version(&install), version());
        assert!(ready(&install));
        assert!(!unpack(&install).unwrap(), "a ready copy is not written again");

        // Victory is untouched, and the manifest went with the installed copy.
        assert_eq!(std::fs::read(victory.join("victory.exe")).unwrap(), b"previous engine");
        assert_eq!(std::fs::read_to_string(victory.join("engine.txt")).unwrap(), "base\nhash\ntranslator");
        assert!(manifest_path(&install).is_file());
        let _ = std::fs::remove_dir_all(&install);
    }

    #[test]
    fn a_previous_foxhound_copy_can_be_put_back() {
        if !bundled_or_skip() {
            return;
        }
        let install = scratch("rollback");
        assert!(unpack(&install).unwrap());

        // A copy kept from an earlier install.
        let kept = backups_dir(&install).join("foxhound-previous-1");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("victory.exe"), b"older engine").unwrap();
        std::fs::write(kept.join(MANIFEST), "old\nhash\ntranslator").unwrap();

        let restored = restore_previous(&install).unwrap().unwrap();
        assert_eq!(restored, dir(&install));
        assert_eq!(std::fs::read(exe(&install)).unwrap(), b"older engine");
        assert_eq!(installed_commit(&install).as_deref(), Some("old"));

        // The copy that was replaced is kept too, so the rollback itself can be undone.
        assert!(backups(&install).iter().any(|p| p.join(EXE).is_file()));
        let _ = std::fs::remove_dir_all(&install);
    }
}
