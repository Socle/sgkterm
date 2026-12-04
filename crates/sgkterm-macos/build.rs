// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compiles the Swift bridge on macOS. Elsewhere there is nothing to build.

use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=swift");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x86_64",
    };
    // Set by `.cargo/config.toml`.
    let oldest = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "26.0".to_owned());
    let built = Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc"])
        .args(["-parse-as-library", "-emit-library", "-static", "-O"])
        .args(["-warnings-as-errors", "-module-name", "SGKtermBridge"])
        .args(["-target", &format!("{arch}-apple-macosx{oldest}")])
        .arg("-o")
        .arg(out.join("libsgkterm_bridge.a"))
        .args([
            "swift/bridge.swift",
            "swift/updates.swift",
            "swift/notices.swift",
        ])
        .status()
        .expect("cannot run swiftc: install Xcode");
    assert!(built.success(), "the Swift bridge does not compile");

    // Where the Swift libraries of the system are described, then those that the
    // compiler adds for older systems.
    let sdk = ask(&["--sdk", "macosx", "--show-sdk-path"]);
    let swiftc = PathBuf::from(ask(&["--sdk", "macosx", "--find", "swiftc"]));
    let toolchain = swiftc
        .parent()
        .and_then(|bin| bin.parent())
        .expect("swiftc is in the bin folder of its toolchain");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!(
        "cargo:rustc-link-search=native={}/lib/swift/macosx",
        toolchain.display()
    );
    println!("cargo:rustc-link-lib=static=sgkterm_bridge");
    for framework in [
        "AppKit",
        "Carbon",
        "CryptoKit",
        "Foundation",
        "LocalAuthentication",
        "Security",
        "UserNotifications",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

/// What `xcrun` answers.
fn ask(arguments: &[&str]) -> String {
    let answer = Command::new("xcrun")
        .args(arguments)
        .output()
        .expect("cannot run xcrun: install Xcode");
    assert!(answer.status.success(), "xcrun {arguments:?} failed");
    String::from_utf8_lossy(&answer.stdout).trim().to_owned()
}
