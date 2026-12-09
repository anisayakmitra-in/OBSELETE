use obselete::flow::{
    execute_flow, parse_flow, split_command_line, FlowDocument, FlowRunOptions, FlowStepKind,
    FlowStepStatus,
};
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
    let dir = std::env::temp_dir().join(format!("obselete_flow_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn test_parse_simple_flow_file() {
    let src = r#"
        flow release {
            step test {
                verify: "all"
            }
            step compile {
                target: "non"
                target: "nox"
            }
        }
    "#;

    let doc: FlowDocument = parse_flow(src).expect("Failed to parse .flow file");
    assert_eq!(doc.name, "release");
    assert_eq!(doc.steps.len(), 2);
    assert_eq!(doc.steps[0].name, "test");
    assert_eq!(doc.steps[0].entries.get("verify").map(|v| v.as_str()), Some("all"));
    assert_eq!(doc.steps[1].name, "compile");
}

#[test]
fn flow_parses_escaped_quotes_and_preserves_order() {
    let src = r#"
        flow pipeline {
            step verify_eval {
                action: "cork shade \"apex :: () => quant { out 42; }\""
            }
            step targets {
                target: "non"
                target: "nox"
                extra: "line1\nline2\t\\ok"
            }
        }
    "#;

    let doc = parse_flow(src).expect("parse escaped flow");
    assert_eq!(doc.steps.len(), 2);
    assert_eq!(
        doc.steps[0].entry("action"),
        Some(r#"cork shade "apex :: () => quant { out 42; }""#)
    );
    assert_eq!(doc.steps[1].entries_for("target"), vec!["non", "nox"]);
    assert_eq!(doc.steps[1].entry("extra"), Some("line1\nline2\t\\ok"));

    let argv = split_command_line(doc.steps[0].entry("action").unwrap()).expect("split argv");
    assert_eq!(
        argv,
        vec![
            "cork".to_string(),
            "shade".to_string(),
            "apex :: () => quant { out 42; }".to_string(),
        ]
    );
}

#[test]
fn flow_executes_cork_flow_and_aborts_on_failure() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let root = repo_root();
    let tmp = temp_dir_for("exec");

    // 1. Failing step aborts immediately and does NOT execute subsequent step.
    let sentinel = tmp.join("should_not_exist.non");
    let fail_flow = tmp.join("fail_fast.flow");
    let fail_src = format!(
        r#"
        flow fail_fast {{
            step ok_step {{
                action: "cork --version"
            }}
            step bad_step {{
                action: "cork nonexistent_missing_file_12345.obs"
            }}
            step never_step {{
                src: "{}"
                target: "{}"
            }}
        }}
        "#,
        root.join("examples").join("hello.obs").display(),
        sentinel.display()
    );
    fs::write(&fail_flow, &fail_src).expect("write fail_fast.flow");

    let fail_out = Command::new(cork)
        .args(["--flow", fail_flow.to_str().unwrap()])
        .current_dir(&root)
        .output()
        .expect("run fail_fast.flow");
    assert!(!fail_out.status.success(), "failing flow must exit non-zero");
    assert!(
        !sentinel.exists(),
        "step after failed step must NOT execute"
    );

    // 2. --dry-run on failing flow exits 0 without executing.
    let dry_out = Command::new(cork)
        .args(["--flow", fail_flow.to_str().unwrap(), "--dry-run"])
        .current_dir(&root)
        .output()
        .expect("run fail_fast.flow --dry-run");
    assert!(dry_out.status.success(), "--dry-run must exit 0");
    assert!(!sentinel.exists());

    // 3. Declarative-only ci/release.flow succeeds.
    let release_flow = fs::read_to_string(root.join("ci").join("release.flow"))
        .expect("read ci/release.flow");
    let release_doc = parse_flow(&release_flow).expect("parse ci/release.flow");
    let release_report = execute_flow(
        &release_doc,
        &FlowRunOptions {
            dry_run: false,
            capture_output: true,
        },
    );
    assert!(release_report.ok);
    assert_eq!(release_report.steps.len(), 4);
    assert!(release_report
        .steps
        .iter()
        .all(|s| s.kind == FlowStepKind::Declarative && s.status == FlowStepStatus::Declarative));

    // 4. src:/target: build step produces .non output.
    let built_non = tmp.join("hello_from_flow.non");
    let build_flow = tmp.join("build_step.flow");
    let build_src = format!(
        r#"
        flow build_one {{
            step compile_hello {{
                src: "examples/hello.obs"
                target: "{}"
            }}
        }}
        "#,
        built_non.to_string_lossy().replace('\\', "/")
    );
    fs::write(&build_flow, &build_src).expect("write build_step.flow");
    let build_out = Command::new(cork)
        .args(["--flow", build_flow.to_str().unwrap()])
        .current_dir(&root)
        .output()
        .expect("run build_step.flow");
    assert!(
        build_out.status.success(),
        "build_step.flow failed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );
    assert!(built_non.exists(), "src:/target: build step must produce output");

    // 5. Real repo cork.flow runs all 22 steps and exits 0.
    let cork_flow_out = Command::new(cork)
        .args(["--flow", "cork.flow"])
        .current_dir(&root)
        .output()
        .expect("run cork.flow");
    assert!(
        cork_flow_out.status.success(),
        "cork --flow cork.flow failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&cork_flow_out.stdout),
        String::from_utf8_lossy(&cork_flow_out.stderr)
    );

    // 6. --flow --dry-run --json emits valid JSON envelope with 22 steps.
    let json_out = Command::new(cork)
        .args(["--flow", "cork.flow", "--dry-run", "--json"])
        .current_dir(&root)
        .output()
        .expect("run cork.flow --dry-run --json");
    assert!(json_out.status.success());
    let parsed = parse_json(&String::from_utf8_lossy(&json_out.stdout)).expect("valid flow JSON");
    assert_eq!(parsed.get("command").and_then(|v| v.as_str()), Some("flow"));
    assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        parsed
            .get("result")
            .and_then(|r| r.get("steps"))
            .and_then(|s| s.as_array())
            .map(|a| a.len()),
        Some(22)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn flow_strips_utf8_bom_and_parses_cleanly() {
    let src = "\u{FEFF}flow bom_ok {\n    step ping {\n        action: \"cork --version\"\n    }\n}\n";
    let doc = parse_flow(src).expect("BOM-prefixed flow should parse");
    assert_eq!(doc.name, "bom_ok");
    assert_eq!(doc.steps.len(), 1);
    assert_eq!(doc.steps[0].name, "ping");
    assert_eq!(doc.steps[0].entry("action"), Some("cork --version"));
}

#[test]
fn flow_rejects_missing_colon_in_step_with_accurate_line() {
    let missing_colon = "flow broken_flow {\n    step bad_step {\n        action \"missing_colon\"\n    }\n}\n";
    let err_a = parse_flow(missing_colon).expect_err("missing colon must fail");
    assert_eq!(err_a.line, 3);
    assert!(
        err_a.message.contains("line 3"),
        "expected 'line 3' in message, got: {}",
        err_a.message
    );

    let colon_in_quote =
        "flow broken_flow {\n    step bad_step {\n        action \"cork shade \\\"x: y\\\"\"\n    }\n}\n";
    let err_b = parse_flow(colon_in_quote).expect_err("colon inside quote without key colon must fail");
    assert_eq!(err_b.line, 3);

    let cork = env!("CARGO_BIN_EXE_cork");
    let root = repo_root();
    let cli_out = Command::new(cork)
        .args(["--flow", "e2e/tier2/f02_flow/malformed.flow"])
        .current_dir(&root)
        .output()
        .expect("run cork --flow e2e/tier2/f02_flow/malformed.flow");
    assert!(!cli_out.status.success(), "malformed.flow must exit non-zero");
    let stderr = String::from_utf8_lossy(&cli_out.stderr);
    assert!(
        stderr.contains("OBS-E0701") && stderr.contains("line 3"),
        "expected OBS-E0701 and 'line 3' in stderr, got: {}",
        stderr
    );
}

#[test]
fn flow_rejects_unrecognized_lines_in_flow_and_top_level() {
    let inside_flow =
        "flow broken {\n    totally invalid line here\n    step s1 {\n        action: \"cork --version\"\n    }\n}\n";
    let err_flow = parse_flow(inside_flow).expect_err("unrecognized line inside flow must fail");
    assert_eq!(err_flow.line, 2);

    let top_before = "garbage top level\nflow ok {\n}\n";
    let err_before = parse_flow(top_before).expect_err("top-level line before flow must fail");
    assert_eq!(err_before.line, 1);

    let orphan_step = "step orphan {\n    action: \"cork --version\"\n}\n";
    let err_orphan = parse_flow(orphan_step).expect_err("orphan step outside flow must fail");
    assert_eq!(err_orphan.line, 1);

    let top_after = "flow ok {\n}\nextra_garbage\n";
    let err_after = parse_flow(top_after).expect_err("top-level line after closed flow must fail");
    assert_eq!(err_after.line, 3);
}

#[test]
fn flow_rejects_unclosed_braces_and_unexpected_closing_braces() {
    let unclosed_step_eof = "flow broken {\n    step s1 {\n        action: \"cork --version\"\n";
    let err_step_eof = parse_flow(unclosed_step_eof).expect_err("unclosed step at EOF must fail");
    assert_eq!(err_step_eof.line, 2);

    let unclosed_step_next =
        "flow broken {\n    step s1 {\n        action: \"cork --version\"\n    step s2 {\n        action: \"cork --version\"\n    }\n}\n";
    let err_step_next =
        parse_flow(unclosed_step_next).expect_err("unclosed step before next step must fail");
    assert_eq!(err_step_next.line, 4);

    let unclosed_flow_eof =
        "flow broken {\n    step s1 {\n        action: \"cork --version\"\n    }\n";
    let err_flow_eof = parse_flow(unclosed_flow_eof).expect_err("unclosed flow at EOF must fail");
    assert_eq!(err_flow_eof.line, 1);

    let err_flow_no_brace = parse_flow("flow broken\n").expect_err("flow missing '{' must fail");
    assert_eq!(err_flow_no_brace.line, 1);

    let err_step_no_brace =
        parse_flow("flow ok {\n    step bad\n}\n").expect_err("step missing '{' must fail");
    assert_eq!(err_step_no_brace.line, 2);

    let err_top_close_before =
        parse_flow("}\nflow ok {\n}\n").expect_err("unexpected '}' before flow must fail");
    assert_eq!(err_top_close_before.line, 1);

    let err_top_close_after =
        parse_flow("flow ok {\n}\n}\n").expect_err("unexpected '}' after flow must fail");
    assert_eq!(err_top_close_after.line, 3);
}

#[test]
fn flow_json_surfaces_stderr_and_stdout_on_failed_step_only() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let root = repo_root();
    let tmp = temp_dir_for("json_failed_io");
    let flow_path = tmp.join("temp_fail.flow");
    let flow_src = concat!(
        "flow json_io_test {\n",
        "    step pass_step {\n",
        "        action: \"cork --version\"\n",
        "    }\n",
        "    step fail_step {\n",
        "        action: \"cork nonexistent_missing_file_12345.obs\"\n",
        "    }\n",
        "}\n",
    );
    fs::write(&flow_path, flow_src).expect("write temp_fail.flow");

    let out = Command::new(cork)
        .args(["--flow", flow_path.to_str().unwrap(), "--json"])
        .current_dir(&root)
        .output()
        .expect("run temp_fail.flow --json");
    assert!(!out.status.success());

    let parsed = parse_json(&String::from_utf8_lossy(&out.stdout)).expect("valid flow JSON");
    let steps = parsed
        .get("result")
        .and_then(|r| r.get("steps"))
        .and_then(|s| s.as_array())
        .expect("steps array");
    assert_eq!(steps.len(), 2);

    assert_eq!(steps[0].get("status").and_then(|v| v.as_str()), Some("passed"));
    assert!(steps[0].get("stdout").is_none(), "passed step must omit stdout");
    assert!(steps[0].get("stderr").is_none(), "passed step must omit stderr");

    assert_eq!(steps[1].get("status").and_then(|v| v.as_str()), Some("failed"));
    let failed_stdout = steps[1]
        .get("stdout")
        .and_then(|v| v.as_str())
        .expect("failed step must include stdout string");
    let _ = failed_stdout;
    let failed_stderr = steps[1]
        .get("stderr")
        .and_then(|v| v.as_str())
        .expect("failed step must include stderr string");
    assert!(
        !failed_stderr.is_empty()
            && (failed_stderr.contains("OBS-E") || failed_stderr.contains("Error")),
        "expected error text in failed step stderr, got: {}",
        failed_stderr
    );

    let _ = fs::remove_dir_all(&tmp);
}
