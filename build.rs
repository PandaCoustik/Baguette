use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=BAGUETTE_UPDATE_REPOSITORY");
    println!("cargo:rerun-if-changed=assets/tray.ico");
    println!("cargo:rerun-if-changed=assets/baguette.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let out=PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let (mut cmd, file)=if env::var("CARGO_CFG_TARGET_ENV").as_deref()==Ok("msvc") {
        let file=out.join("baguette.res");
        let mut cmd=Command::new("rc.exe");
        cmd.arg("/nologo").arg("/fo").arg(&file);
        (cmd,file)
    } else {
        let file=out.join("baguette.o");
        let mut cmd=Command::new("windres");
        cmd.args(["-O","coff","-o"]).arg(&file);
        (cmd,file)
    };
    assert!(cmd.arg("assets/baguette.rc").status().expect("Windows resource compiler").success());
    println!("cargo:rustc-link-arg={}",file.display());
}
