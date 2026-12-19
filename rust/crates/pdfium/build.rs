//! Puts the pdfium library into the program when `VECSCRIBE_EMBED_PDFIUM` names it: the released programs are one file
//! each. Without it the program looks for the library beside itself.

use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-env-changed=VECSCRIBE_EMBED_PDFIUM");
    println!("cargo::rustc-check-cfg=cfg(embedded_pdfium)");
    let Some(library) = std::env::var_os("VECSCRIBE_EMBED_PDFIUM").filter(|v| !v.is_empty()).map(PathBuf::from) else { return };
    println!("cargo::rerun-if-changed={}", library.display());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("pdfium.bin");
    if let Err(e) = std::fs::copy(&library, &out) {
        println!("cargo::error=VECSCRIBE_EMBED_PDFIUM: {}: {e}", library.display());
        return;
    }
    println!("cargo::rustc-cfg=embedded_pdfium");
}
