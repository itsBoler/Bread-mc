//! End-to-end smoke test of the headless binary.
//!
//! Verifies the observable contract of `bread-headless`: exit code 0 on
//! success, the summary line on stdout, and a non-zero exit on garbage args.

use std::process::Command;

#[test]
fn headless_binary_runs_and_reports() {
    let exe = env!("CARGO_BIN_EXE_bread-headless");
    let output = Command::new(exe)
        .args(["--headless-smoke", "--ticks", "7"])
        .output()
        .expect("spawn bread-headless");

    assert!(
        output.status.success(),
        "expected exit 0, got {:?}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("ticks=7"),
        "expected `ticks=7` in stdout, got: {stdout}"
    );
}

#[test]
fn headless_binary_rejects_unknown_flag() {
    let exe = env!("CARGO_BIN_EXE_bread-headless");
    let output = Command::new(exe)
        .args(["--definitely-not-a-flag"])
        .output()
        .expect("spawn bread-headless");
    assert!(!output.status.success());
}

#[test]
fn headless_binary_help_exits_zero() {
    let exe = env!("CARGO_BIN_EXE_bread-headless");
    let output = Command::new(exe)
        .arg("--help")
        .output()
        .expect("spawn bread-headless");
    assert!(output.status.success());
}
