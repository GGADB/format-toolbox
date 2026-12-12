fn main() {
    println!("cargo:rerun-if-changed=assets/mark.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    if std::env::var("TARGET").unwrap().ends_with("windows-gnu") {
        let target = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.o");
        assert!(std::process::Command::new("windres").args(["-c","65001","-i","assets/app.rc","-O","coff","-o"]).arg(&target).status().unwrap().success());
        println!("cargo:rustc-link-arg-bins={}",target.display());
    }
}
