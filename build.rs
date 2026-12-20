use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/transparent-folder.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj = out_dir.join("app_icon.o");
    let rc = PathBuf::from("assets/app.rc");

    let windres = ["windres", "C:\\msys64\\ucrt64\\bin\\windres.exe"]
        .into_iter()
        .find(|bin| Command::new(bin).arg("--version").output().is_ok());

    if let Some(bin) = windres {
        let status = Command::new(bin)
            .args(["-i", rc.to_str().unwrap(), "-o", obj.to_str().unwrap(), "-O", "coff"])
            .status()
            .expect("failed to execute windres");
        if status.success() {
            println!("cargo:rustc-link-arg={}", obj.display());
        } else {
            panic!("windres failed with status {status}");
        }
    }
}
