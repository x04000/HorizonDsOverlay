// El instalador lleva dentro el ejecutable de Horizon ya compilado en release.
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
    let payload = std::env::var("HZ_PAYLOAD").map(PathBuf::from).unwrap_or_else(|_| root.join("target/release/HorizonDsOverlay.exe"));
    if !payload.exists() {
        panic!("No encuentro {}: compila antes Horizon con `cargo build --release` (o usa scripts/build-installer.ps1).", payload.display());
    }
    println!("cargo:rerun-if-env-changed=HZ_PAYLOAD");
    println!("cargo:rerun-if-changed={}", payload.display());
    println!("cargo:rustc-env=HZ_PAYLOAD={}", payload.canonicalize().unwrap().display());
    println!("cargo:rerun-if-changed=setup.rc");
    println!("cargo:rerun-if-changed=setup.manifest");
    embed_resource::compile("setup.rc", embed_resource::NONE).manifest_optional().unwrap();
}
