use std::path::{Path, PathBuf};

fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, root, out);
        } else {
            let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, path));
        }
    }
}

fn bundle(root: &Path, out: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    let mut code = String::from("pub const FILES: &[(&str, &[u8])] = &[\n");
    for (rel, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        code.push_str(&format!("    ({rel:?}, include_bytes!({:?})),\n", path.display().to_string()));
    }
    code.push_str("];\n");
    std::fs::write(out, code).unwrap();
}

fn main() {
    let resources = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("resources");
    let engine = resources.join("engine");
    let foxhound = resources.join("foxhound");
    println!("cargo:rerun-if-changed={}", resources.display());
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    bundle(&engine, &out.join("engine_files.rs"));
    // The Foxhound copy is embedded separately: it is installed into `<install>/foxhound`, so the
    // previous engine in `<install>/engine` is never replaced.
    bundle(&foxhound, &out.join("foxhound_files.rs"));
    tauri_build::build()
}
