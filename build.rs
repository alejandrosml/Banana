// Intègre Berti dans l’exécutable Windows. Les autres cibles utilisent leur lanceur natif.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    // Recettes de compilation uniquement. Les textes intégrés ne nécessitent
    // ni accès au disque ni initialisation de tables lors du changement de langue.
    let translations = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=src/langues");
    for entry in fs::read_dir("src/langues").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|x| x != "txt")
            || path.file_name().unwrap().to_string_lossy().starts_with('.')
        {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = source.lines().collect();
        assert!(
            lines.iter().all(|row| !row.trim().is_empty()),
            "Ligne vide dans {path:?}"
        );
        let mut dest = translations.join(path.file_name().unwrap());
        dest.set_extension("rs");
        fs::write(dest, format!("{lines:?}")).unwrap();
    }

    // Sur Intel, SDL Cocoa utilise @available. Rust passe -nodefaultlibs à
    // Clang, qui omet alors le support de __isPlatformVersionAtLeast.
    // Le linker ne prend dans l’archive que les symboles encore manquants.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
        && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
        let output = Command::new("xcrun")
            .args(["clang", "--print-resource-dir"])
            .output()
            .expect("Localisation des ressources de Clang");
        assert!(output.status.success(), "Ressources de Clang introuvables");
        let path = String::from_utf8(output.stdout).expect("Chemin des ressources de Clang");
        let runtime = PathBuf::from(path.trim()).join("lib/darwin/libclang_rt.osx.a");
        assert!(runtime.is_file(), "Archive Clang absente de {runtime:?}");
        println!("cargo:rustc-link-arg={}", runtime.display());
    }

    println!("cargo:rerun-if-changed=ressources/icone/plateformes/windows/Banana.ico");
    println!("cargo:rerun-if-changed=ressources/windows/Banana.manifest");
    println!("cargo:rerun-if-changed=ressources/windows/banana.rc.in");
    println!("cargo:rerun-if-changed=ressources/compilation.txt");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let assets = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("ressources");
    let rc_path = |relative: &str| {
        assets
            .join(relative)
            .display()
            .to_string()
            .replace('\\', "/")
    };
    let build: u16 = fs::read_to_string(assets.join("compilation.txt"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let fields = [
        "CARGO_PKG_VERSION_MAJOR",
        "CARGO_PKG_VERSION_MINOR",
        "CARGO_PKG_VERSION_PATCH",
    ]
    .map(|key| env::var(key).unwrap().parse::<u16>().unwrap());
    let [major, minor, patch] = fields;
    let source = out.join("banana.rc");
    fs::write(
        &source,
        fs::read_to_string(assets.join("windows/banana.rc.in"))
            .unwrap()
            .replace("@ICON@", &rc_path("icone/plateformes/windows/Banana.ico"))
            .replace("@MANIFEST@", &rc_path("windows/Banana.manifest"))
            .replace(
                "@VERSION_DWORDS@",
                &format!("{major},{minor},{patch},{build}"),
            )
            .replace("@VERSION@", &version)
            .replace("@BUILD@", &build.to_string()),
    )
    .unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let object = out.join(if msvc { "banana.res" } else { "banana.o" });
    let candidates = if let Ok(rc) = env::var("RC") {
        vec![rc]
    } else if msvc {
        vec!["rc.exe".to_owned(), "llvm-rc".to_owned()]
    } else {
        let target = env::var("TARGET").unwrap();
        let arch = target.split('-').next().unwrap();
        vec![
            format!("{arch}-w64-mingw32-windres"),
            "windres".to_owned(),
            "llvm-windres".to_owned(),
        ]
    };
    for compiler in candidates {
        let llvm = std::path::Path::new(&compiler)
            .file_stem()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains("llvm-windres"));
        let mut command = Command::new(compiler);
        if msvc {
            command.arg(format!("/fo{}", object.display())).arg(&source);
        } else {
            let triple = env::var("TARGET").unwrap();
            let arch = triple.split('-').next().unwrap();
            if llvm {
                command.arg(format!("--target={arch}-w64-mingw32"));
            } else if let Some(bfd) = match arch {
                "x86_64" => Some("pe-x86-64"),
                "i686" | "i586" => Some("pe-i386"),
                _ => None,
            } {
                command.arg(format!("--target={bfd}"));
            }
            command
                .arg("-i")
                .arg(&source)
                .arg("-O")
                .arg("coff")
                .arg("-o")
                .arg(&object);
        }
        match command.status() {
            Ok(status) => {
                assert!(
                    status.success(),
                    "Compilation de l’icône Windows : {status}"
                );
                println!("cargo:rustc-link-arg-bin=banana-fr={}", object.display());
                return;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => panic!("Compilation de l’icône Windows : {error}"),
        }
    }
    panic!("Indiquer le compilateur de ressources du SDK Windows ou de MinGW avec RC.");
}
