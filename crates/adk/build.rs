//! Gives the Windows executable its name, version and licence. An unsigned file that says
//! nothing about itself is what antivirus heuristics distrust most.

fn main() -> std::io::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    // The target, not the host this script runs on.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        winresource::WindowsResource::new()
            .set("ProductName", "Agentic Discipline Observer")
            .set("FileDescription", "Agentic Discipline Observer")
            .set("CompanyName", "Agentic Discipline Kit")
            .set("LegalCopyright", "MIT License")
            .set("InternalName", "adk")
            .set("OriginalFilename", "adk.exe")
            .compile()?;
    }
    Ok(())
}
