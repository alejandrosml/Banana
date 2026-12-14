use std::{env, path::PathBuf, process::Command};

fn build(command: &mut Command) {
    let result = command.status().expect("outil de compilation macOS");
    assert!(
        result.success(),
        "échec de la construction de la passerelle AppKit"
    );
}

fn main() {
    let sources = ["redimensionnement", "menus"];
    for name in sources {
        println!("cargo:rerun-if-changed=src/{name}.m");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("architecture cible");
    let arch = if arch == "aarch64" { "arm64" } else { &arch };
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("sortie Cargo"));
    let mut archive = Command::new("ar");
    archive.arg("rcs").arg(out.join("libbanana_metal_resize.a"));
    for name in sources {
        let object = out.join(format!("{name}.o"));
        build(
            Command::new("clang")
                .args(["-arch", arch, "-O2", "-fobjc-arc", "-c"])
                .arg(format!("src/{name}.m"))
                .arg("-o")
                .arg(&object),
        );
        archive.arg(object);
    }
    build(&mut archive);
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=banana_metal_resize");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=QuartzCore");
}
