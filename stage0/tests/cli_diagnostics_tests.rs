use obselete::json::parse_json;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("stage0 parent")
        .to_path_buf()
}

fn temp_dir_for(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("obselete_diag_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn cli_check_ast_symbols_json_contracts() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let root = repo_root();
    let tmp = temp_dir_for("cli_diag");

    // 1. cork check examples/hello.obs --json -> exit 0, ok: true, diagnostics: []
    let ok_check = Command::new(cork)
        .args(["check", "examples/hello.obs", "--json"])
        .current_dir(&root)
        .output()
        .expect("run cork check --json");
    assert!(ok_check.status.success());
    let ok_json = parse_json(&String::from_utf8_lossy(&ok_check.stdout)).expect("valid check json");
    assert_eq!(ok_json.get("command").and_then(|v| v.as_str()), Some("check"));
    assert_eq!(ok_json.get("ok").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        ok_json
            .get("diagnostics")
            .and_then(|d| d.as_array())
            .map(|a| a.len()),
        Some(0)
    );

    // 2. cork check <broken.obs> --diagnostic-format json -> exit != 0, ok: false, >=2 diagnostics
    let broken_path = tmp.join("broken.obs");
    fs::write(
        &broken_path,
        "apex :: () => quant {\n    a := missing_x + 1;\n    b := missing_y + 2;\n    out a;\n}\n",
    )
    .expect("write broken.obs");

    let bad_check = Command::new(cork)
        .args([
            "check",
            "--diagnostic-format",
            "json",
            broken_path.to_str().unwrap(),
        ])
        .current_dir(&root)
        .output()
        .expect("run cork check broken.obs");
    assert!(!bad_check.status.success());
    let bad_json =
        parse_json(&String::from_utf8_lossy(&bad_check.stdout)).expect("valid broken check json");
    assert_eq!(bad_json.get("ok").and_then(|v| v.as_bool()), Some(false));
    let diags = bad_json
        .get("diagnostics")
        .and_then(|d| d.as_array())
        .expect("diagnostics array");
    assert!(diags.len() >= 2, "expected >=2 diagnostics, got {:?}", diags);
    assert!(diags[0].get("code").and_then(|v| v.as_str()).is_some());
    assert!(diags[0].get("line").and_then(|v| v.as_i64()).is_some());
    assert!(diags[0].get("col").and_then(|v| v.as_i64()).is_some());

    // 3. cork ast examples/hello.obs --json -> exit 0, valid AST JSON with items
    let ast_out = Command::new(cork)
        .args(["ast", "examples/hello.obs", "--json"])
        .current_dir(&root)
        .output()
        .expect("run cork ast --json");
    assert!(ast_out.status.success());
    let ast_json = parse_json(&String::from_utf8_lossy(&ast_out.stdout)).expect("valid ast json");
    assert_eq!(ast_json.get("command").and_then(|v| v.as_str()), Some("ast"));
    assert_eq!(ast_json.get("ok").and_then(|v| v.as_bool()), Some(true));
    assert!(ast_json
        .get("result")
        .and_then(|r| r.get("items"))
        .and_then(|i| i.as_array())
        .is_some_and(|a| !a.is_empty()));

    // 4. cork symbols examples/hello.obs --json -> exit 0, valid symbol list
    let sym_out = Command::new(cork)
        .args(["symbols", "examples/hello.obs", "--json"])
        .current_dir(&root)
        .output()
        .expect("run cork symbols --json");
    assert!(sym_out.status.success());
    let sym_json =
        parse_json(&String::from_utf8_lossy(&sym_out.stdout)).expect("valid symbols json");
    assert_eq!(
        sym_json.get("command").and_then(|v| v.as_str()),
        Some("symbols")
    );
    assert!(sym_json
        .get("result")
        .and_then(|r| r.get("symbols"))
        .and_then(|s| s.as_array())
        .is_some_and(|a| !a.is_empty()));

    // 5. cork --deny-density <slop.obs> --json -> non-zero exit + OBS-E0301
    let slop_path = tmp.join("slop.obs");
    fs::write(
        &slop_path,
        "pass_through :: (x: quant) => quant {\n    a := x;\n    b := a;\n    c := b;\n    d := c;\n    e := d;\n    f := e;\n    g := f;\n    out g;\n}\napex :: () => quant {\n    out pass_through(42);\n}\n",
    )
    .expect("write slop.obs");
    let slop_out = Command::new(cork)
        .args(["--deny-density", "--json", slop_path.to_str().unwrap()])
        .current_dir(&root)
        .output()
        .expect("run cork --deny-density --json");
    assert!(!slop_out.status.success());
    let slop_json =
        parse_json(&String::from_utf8_lossy(&slop_out.stdout)).expect("valid slop json");
    assert_eq!(slop_json.get("ok").and_then(|v| v.as_bool()), Some(false));
    let slop_diags = slop_json
        .get("diagnostics")
        .and_then(|d| d.as_array())
        .expect("slop diagnostics");
    assert_eq!(
        slop_diags[0].get("code").and_then(|v| v.as_str()),
        Some("OBS-E0301")
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_diagnostic_format_json_on_malformed_flag() {
    let cork = env!("CARGO_BIN_EXE_cork");

    for args in [
        vec!["--diagnostic-format", "json", "--diagnostic-format"],
        vec!["--diagnostic-format=json", "--diagnostic-format=xml"],
        vec!["--diagnostic-format", "xml", "--diagnostic-format", "json"],
    ] {
        let out = Command::new(cork)
            .args(&args)
            .output()
            .expect("run cork with malformed flag + json diagnostic format");
        assert!(!out.status.success(), "expected failure for {:?}", args);
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr in JSON mode for {:?}, got: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed = parse_json(&String::from_utf8_lossy(&out.stdout))
            .unwrap_or_else(|e| panic!("expected JSON stdout for {:?}: {}", args, e));
        assert_eq!(parsed.get("command").and_then(|v| v.as_str()), Some("cli"));
        assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(false));
        let diags = parsed
            .get("diagnostics")
            .and_then(|d| d.as_array())
            .expect("diagnostics array");
        assert_eq!(diags.len(), 1);
        assert_eq!(
            diags[0].get("code").and_then(|v| v.as_str()),
            Some("OBS-E0401")
        );
    }

    let human_out = Command::new(cork)
        .args(["--diagnostic-format", "xml"])
        .output()
        .expect("run cork with malformed flag without json");
    assert!(!human_out.status.success());
    assert!(human_out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&human_out.stderr).contains("OBS-E0401"));
}

#[test]
fn cli_flow_json_reports_failed_step_line() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let root = repo_root();
    let tmp = temp_dir_for("flow_line");
    let flow_path = tmp.join("fail_line.flow");
    let flow_src = concat!(
        "flow fail_line_test {\n",
        "    step ok_step {\n",
        "        action: \"cork --version\"\n",
        "    }\n",
        "    step bad_step {\n",
        "        action: \"cork nonexistent_missing_file_98765.obs\"\n",
        "    }\n",
        "}\n",
    );
    fs::write(&flow_path, flow_src).expect("write fail_line.flow");

    let out = Command::new(cork)
        .args([
            "--flow",
            flow_path.to_str().unwrap(),
            "--diagnostic-format",
            "json",
        ])
        .current_dir(&root)
        .output()
        .expect("run failing flow with --diagnostic-format json");
    assert!(!out.status.success());

    let parsed = parse_json(&String::from_utf8_lossy(&out.stdout)).expect("valid flow error JSON");
    assert_eq!(parsed.get("command").and_then(|v| v.as_str()), Some("flow"));
    assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(
        parsed
            .get("result")
            .and_then(|r| r.get("failed_step"))
            .and_then(|v| v.as_str()),
        Some("bad_step")
    );
    let diags = parsed
        .get("diagnostics")
        .and_then(|d| d.as_array())
        .expect("diagnostics array");
    assert_eq!(diags.len(), 1);
    assert_eq!(
        diags[0].get("code").and_then(|v| v.as_str()),
        Some("OBS-E0701")
    );
    assert_eq!(diags[0].get("line").and_then(|v| v.as_i64()), Some(5));

    let _ = fs::remove_dir_all(&tmp);
}
