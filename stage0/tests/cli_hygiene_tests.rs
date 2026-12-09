use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("stage0 parent")
        .to_path_buf()
}

#[test]
fn cli_cork_and_obs_report_cargo_pkg_version() {
    let expected_ver = env!("CARGO_PKG_VERSION");
    for bin in [env!("CARGO_BIN_EXE_cork"), env!("CARGO_BIN_EXE_obs")] {
        for flag in ["--version", "-v"] {
            let out = Command::new(bin)
                .arg(flag)
                .output()
                .expect("spawn binary for version");
            assert!(out.status.success(), "{} {} failed", bin, flag);
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                stdout.contains(expected_ver),
                "expected version '{}' in stdout of {} {}: {}",
                expected_ver,
                bin,
                flag,
                stdout
            );
            assert!(
                !stdout.contains("0.0.1"),
                "stale version 0.0.1 found in {} {}: {}",
                bin,
                flag,
                stdout
            );
        }
    }
}

#[test]
fn cli_help_lists_m1_subcommands_and_flags() {
    let out = Command::new(env!("CARGO_BIN_EXE_cork"))
        .arg("--help")
        .output()
        .expect("spawn cork --help");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for needle in [
        "check", "ast", "symbols", "lsp", "fmt", "lint", "test", "--json", "--dry-run", "--live",
        "--flow", "--wasm-abi", "--check", "--write",
    ] {
        assert!(
            stdout.contains(needle),
            "expected '{}' in --help output:\n{}",
            needle,
            stdout
        );
    }
}

#[test]
fn cli_legacy_vs_canonical_run_compat() {
    let cork = env!("CARGO_BIN_EXE_cork");

    let canonical = Command::new(cork)
        .args(["--run", "apex :: () => quant { out 42; }"])
        .output()
        .expect("run canonical");
    assert!(canonical.status.success());
    assert_eq!(String::from_utf8_lossy(&canonical.stdout).trim(), "Int(42)");

    let legacy_rejected = Command::new(cork)
        .args(["--run", "fn main() -> i32 { return 42; }"])
        .output()
        .expect("run legacy without flag");
    assert!(!legacy_rejected.status.success());

    let legacy_allowed = Command::new(cork)
        .args(["--legacy-syntax", "--run", "fn main() -> i32 { return 42; }"])
        .output()
        .expect("run legacy with flag");
    assert!(legacy_allowed.status.success());
    assert_eq!(String::from_utf8_lossy(&legacy_allowed.stdout).trim(), "Int(42)");
}

#[test]
fn gitignore_ignores_agents_metadata() {
    let gitignore = std::fs::read_to_string(repo_root().join(".gitignore"))
        .expect("read .gitignore");
    assert!(
        gitignore.lines().any(|l| l.trim() == ".agents/"),
        ".gitignore must ignore .agents/:\n{}",
        gitignore
    );
    assert!(
        gitignore.lines().any(|l| l.trim() == "e2e/.tmp/"),
        ".gitignore must ignore e2e/.tmp/:\n{}",
        gitignore
    );
}

#[test]
fn cli_live_piped_stdin_exits_cleanly_on_eof() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_cork"))
        .arg("--live")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cork --live");

    {
        let stdin = child.stdin.as_mut().expect("stdin handle");
        stdin
            .write_all(b"x := 20;\nx + 22\n:inspect\n")
            .expect("write piped live commands");
    }

    let out = child.wait_with_output().expect("wait cork --live");
    assert!(out.status.success(), "cork --live failed on piped EOF");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Int(42)"),
        "expected Int(42) in live output:\n{}",
        stdout
    );
    assert!(
        stdout.contains("Active Bindings"),
        "expected :inspect output in live output:\n{}",
        stdout
    );
}
