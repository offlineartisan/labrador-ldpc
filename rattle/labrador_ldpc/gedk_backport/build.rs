use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_RATTLE");
    if env::var_os("CARGO_FEATURE_RATTLE").is_none() {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir
        .join("../../..")
        .canonicalize()
        .expect("resolve repo root");
    let proto_dir = repo_root.join("prototypes");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    for rel in [
        "labrador_ldpc/src/lib.rt",
        "labrador_ldpc/base/src/lib.rt",
        "labrador_ldpc/opt/src/lib.rt",
        "labrador_ldpc/base/proofs/Lib.antt",
        "labrador_ldpc/base/proofs/Invariants.antt",
        "labrador_ldpc/base/proofs/LdpcTheorems.antt",
        "labrador_ldpc/opt/proofs/Lib.antt",
        "labrador_ldpc/opt/proofs/Invariants.antt",
    ] {
        println!("cargo:rerun-if-changed={}", proto_dir.join(rel).display());
    }

    let status = Command::new("bazel")
        .current_dir(&proto_dir)
        .args([
            "build",
            "//labrador_ldpc:labrador_ldpc_bridge",
            "//labrador_ldpc:liblabrador_ldpc_rattle.so",
        ])
        .status()
        .expect("invoke bazel build for labrador_ldpc Rattle library");
    assert!(
        status.success(),
        "bazel build //labrador_ldpc:labrador_ldpc_bridge //labrador_ldpc:liblabrador_ldpc_rattle.so failed"
    );

    let built_so = proto_dir.join("bazel-bin/labrador_ldpc/liblabrador_ldpc_rattle.so");
    let staged_so = out_dir.join("liblabrador_ldpc_rattle.so");
    let _ = fs::remove_file(&staged_so);
    fs::copy(&built_so, &staged_so).expect("copy liblabrador_ldpc_rattle.so");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=dylib=labrador_ldpc_rattle");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", out_dir.display());
}
