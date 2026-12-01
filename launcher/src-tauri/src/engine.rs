use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/engine_files.rs"));
}

pub fn bundled() -> bool {
    embedded::FILES.iter().any(|(name, _)| *name == "victory.exe")
}

fn line(text: &str, index: usize) -> Option<String> {
    text.lines().nth(index).map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

fn embedded_text() -> Option<String> {
    embedded::FILES.iter().find(|(name, _)| *name == "engine.txt").map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
}

pub fn version() -> Option<String> {
    line(&embedded_text()?, 1)
}

pub fn translator() -> Option<String> {
    let text = embedded_text()?;
    line(&text, 2).or_else(|| line(&text, 1))
}

pub fn dir(install: &Path) -> PathBuf {
    install.join("engine")
}

pub fn exe(install: &Path) -> PathBuf {
    dir(install).join("victory.exe")
}

pub fn fsr_dir(install: &Path) -> PathBuf {
    dir(install).join("amd")
}

pub fn installed_version(install: &Path) -> Option<String> {
    std::fs::read_to_string(dir(install).join("engine.txt")).ok().and_then(|t| line(&t, 1))
}

fn sha256_bytes(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_file(path: &Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_file() {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    Some(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn embedded_files_match(install: &Path) -> bool {
    embedded::FILES.iter().filter(|(name, _)| *name != "engine.txt").all(|(name, bytes)| {
        let expected = sha256_bytes(bytes);
        sha256_file(&dir(install).join(name)).is_some_and(|actual| actual == expected)
    })
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn ready(install: &Path) -> bool {
    let Some(expected) = version() else { return false };
    if !valid_sha256(&expected) || installed_version(install).as_deref() != Some(expected.as_str()) {
        return false;
    }
    sha256_file(&exe(install)).is_some_and(|actual| actual.eq_ignore_ascii_case(&expected))
        && embedded_files_match(install)
}

pub fn unpack(install: &Path) -> Result<bool, String> {
    if !bundled() {
        return Err("This build of Leila has no engine inside it.".into());
    }
    let root = dir(install);
    // The game window's icon (the engine takes `leila.ico` from beside itself), written whenever it
    // differs, so a new icon reaches installs that have an older one.
    const GAME_ICON: &[u8] = include_bytes!("../icons/game.ico");
    let icon = root.join("leila.ico");
    if std::fs::read(&icon).ok().as_deref() != Some(GAME_ICON) {
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        std::fs::write(&icon, GAME_ICON).map_err(|e| e.to_string())?;
    }
    if ready(install) {
        return Ok(false);
    }
    for (name, bytes) in embedded::FILES {
        if *name == "engine.txt" {
            continue;
        }
        let to = root.join(name);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&to, bytes).map_err(|e| format!("could not write {}: {e}", to.display()))?;
    }
    if let Some((_, bytes)) = embedded::FILES.iter().find(|(n, _)| *n == "engine.txt") {
        std::fs::write(root.join("engine.txt"), bytes).map_err(|e| e.to_string())?;
    }
    if !ready(install) {
        return Err("The unpacked engine failed its SHA-256 integrity check.".into());
    }
    Ok(true)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_validation_rejects_malformed_digests() {
        assert!(valid_sha256(&"a".repeat(64)));
        assert!(valid_sha256(&"A".repeat(64)));
        assert!(!valid_sha256(&"a".repeat(63)));
        assert!(!valid_sha256(&"g".repeat(64)));
    }

    #[test]
    fn sha256_file_streams_and_matches_known_bytes() {
        let path = std::env::temp_dir().join(format!(
            "leila-engine-hash-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file(&path).as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        std::fs::remove_file(path).unwrap();
    }
}
