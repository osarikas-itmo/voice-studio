use std::{env, path::PathBuf, process::Command};

fn main() {
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let desktop = output.join("desktop.o");
    let qt = Command::new("pkg-config")
        .args(["--cflags", "--libs", "Qt6WebEngineWidgets"])
        .output()
        .expect("pkg-config");
    assert!(
        qt.status.success(),
        "Qt6WebEngineWidgets: {}",
        String::from_utf8_lossy(&qt.stderr)
    );
    let flags = String::from_utf8(qt.stdout).unwrap();
    let mut compiler = Command::new("c++");
    compiler
        .args([
            "-std=c++20",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-fPIC",
            "-c",
            "src/desktop.cpp",
            "-o",
        ])
        .arg(&desktop);
    compiler.args(
        flags
            .split_whitespace()
            .filter(|v| !v.starts_with("-l") && !v.starts_with("-L")),
    );
    assert!(compiler.status().expect("c++").success());

    let object = output.join("http.o");
    assert!(
        Command::new("cc")
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fPIC",
                "-c",
                "src/http.c",
                "-o"
            ])
            .arg(&object)
            .status()
            .expect("cc")
            .success()
    );
    assert!(
        Command::new("ar")
            .arg("rcs")
            .arg(output.join("libstudio_http.a"))
            .arg(object)
            .arg(desktop)
            .status()
            .expect("ar")
            .success()
    );
    println!("cargo:rerun-if-changed=src/http.c");
    println!("cargo:rerun-if-changed=src/desktop.cpp");
    println!("cargo:rustc-link-search=native={}", output.display());
    for library in [
        "static=studio_http",
        "microhttpd",
        "sqlite3",
        "json-c",
        "stdc++",
    ] {
        println!("cargo:rustc-link-lib={library}");
    }
    for flag in flags.split_whitespace() {
        if let Some(library) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={library}");
        }
        if let Some(directory) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={directory}");
        }
    }
}
