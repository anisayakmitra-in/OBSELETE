use obselete::fmt::format_source;
use obselete::json::parse_json;
use obselete::slop_filter::analyze_slop;
use obselete::{parse, tokenize};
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
    let dir = std::env::temp_dir().join(format!("obselete_tooling_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn fmt_canonical_comments_nested_and_idempotence() {
    let messy = "/// Doc comment preserved\n/* outer /* nested */ comment */\napex::()=>quant{\n    // inline comment\nx:=42;\n    out x;\n}\n";
    let formatted = format_source(messy).expect("format_source should succeed");
    assert!(formatted.contains("/// Doc comment preserved"));
    assert!(formatted.contains("/* outer /* nested */ comment */"));
    assert!(formatted.contains("    // inline comment"));
    assert!(formatted.contains("    x := 42;"));
    let second = format_source(&formatted).expect("second pass idempotence");
    assert_eq!(formatted, second, "formatter must be idempotent");

    let broken = "apex :: () => quant {\n    x := ;\n}\n";
    assert!(format_source(broken).is_err(), "broken syntax must fail formatting");
}

#[test]
fn cli_fmt_check_write_and_json() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let tmp = temp_dir_for("fmt_cli");
    let file = tmp.join("messy.obs");
    fs::write(&file, "apex::()=>quant{\nx:=10;\nout x+32;\n}\n").unwrap();

    let check1 = Command::new(cork)
        .args(["fmt", "--check", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!check1.status.success(), "unformatted file should fail --check");

    let write_out = Command::new(cork)
        .args(["fmt", "--json", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(write_out.status.success());
    let wjson = parse_json(&String::from_utf8_lossy(&write_out.stdout)).unwrap();
    assert_eq!(wjson.get("command").and_then(|v| v.as_str()), Some("fmt"));
    assert_eq!(wjson.get("ok").and_then(|v| v.as_bool()), Some(true));

    let check2 = Command::new(cork)
        .args(["fmt", "--check", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(check2.status.success(), "formatted file should pass --check");

    // Broken file must not be mutated
    let broken = tmp.join("broken.obs");
    let broken_src = "apex :: () => quant { x := ; }\n";
    fs::write(&broken, broken_src).unwrap();
    let check_broken = Command::new(cork)
        .args(["fmt", broken.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!check_broken.status.success());
    assert_eq!(fs::read_to_string(&broken).unwrap(), broken_src);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn lint_unused_binding_warning_and_clean_zero_warnings() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let tmp = temp_dir_for("lint_cli");

    let unused_path = tmp.join("unused.obs");
    fs::write(
        &unused_path,
        "apex :: () => quant {\n    unused_val := 999;\n    _ignored := 1;\n    used_val := 42;\n    out used_val;\n}\n",
    )
    .unwrap();

    let out = Command::new(cork)
        .args(["lint", "--json", unused_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "warnings alone must exit 0");
    let parsed = parse_json(&String::from_utf8_lossy(&out.stdout)).unwrap();
    assert_eq!(parsed.get("command").and_then(|v| v.as_str()), Some("lint"));
    assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(true));
    let diags = parsed.get("diagnostics").unwrap().as_array().unwrap();
    assert_eq!(diags.len(), 1, "expected only unused_val warning, got {:?}", diags);
    assert_eq!(diags[0].get("code").and_then(|v| v.as_str()), Some("OBS-W0002"));
    assert_eq!(diags[0].get("severity").and_then(|v| v.as_str()), Some("warning"));

    let clean_path = tmp.join("clean.obs");
    fs::write(
        &clean_path,
        "compute :: (a: quant, b: quant) => quant {\n    if b > 0 {\n        out (a * 2) + b;\n    }\n    out a;\n}\n\napex :: () => quant {\n    out compute(16, 10);\n}\n",
    )
    .unwrap();
    let clean_out = Command::new(cork)
        .args(["lint", "--json", clean_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(clean_out.status.success());
    let cjson = parse_json(&String::from_utf8_lossy(&clean_out.stdout)).unwrap();
    assert_eq!(
        cjson
            .get("diagnostics")
            .and_then(|d| d.as_array())
            .map(|a| a.len()),
        Some(0)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn slop_filter_accepts_vault_vector_and_rejects_forwarding_slop() {
    let vec_src = fs::read_to_string(repo_root().join("vault/vector.obs")).unwrap();
    let vec_ast = parse(&tokenize(&vec_src).unwrap()).unwrap();
    let metrics = analyze_slop(&vec_ast, 0.20).expect("vault/vector.obs must pass density >= 0.20");
    assert!(metrics.density >= 0.20);

    let slop_src = r#"
        pass_through :: (x: quant) => quant {
            a := x;
            b := a;
            c := b;
            d := c;
            e := d;
            f := e;
            g := f;
            out g;
        }
        apex :: () => quant {
            out pass_through(42);
        }
    "#;
    let slop_ast = parse(&tokenize(slop_src).unwrap()).unwrap();
    let err = analyze_slop(&slop_ast, 0.20).expect_err("forwarding chain must be rejected");
    assert!(err.score < 0.20);
}

#[test]
fn test_runner_discovers_test_blocks_and_test_fns_json() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let tmp = temp_dir_for("test_runner");

    let pass_file = tmp.join("pass_tests.obs");
    fs::write(
        &pass_file,
        "add :: (a: quant, b: quant) => quant { out a + b; }\ntest :: \"block_42\" {\n    io_println(\"noise_that_must_not_break_json\");\n    guard(add(20, 22) == 42, \"bad\");\n}\ntest_fn_helper :: () => quant {\n    guard(add(1, 2) == 3, \"bad\");\n    out 0;\n}\n",
    )
    .unwrap();
    let pass_out = Command::new(cork)
        .args(["test", "--json", pass_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(pass_out.status.success());
    let pjson = parse_json(&String::from_utf8_lossy(&pass_out.stdout)).unwrap();
    assert_eq!(pjson.get("command").and_then(|v| v.as_str()), Some("test"));
    assert_eq!(pjson.get("ok").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        pjson.get("result").and_then(|r| r.get("passed")).and_then(|v| v.as_i64()),
        Some(2)
    );

    let fail_file = tmp.join("fail_tests.obs");
    fs::write(
        &fail_file,
        "test :: \"deliberate_fail_case\" {\n    guard(1 == 2, \"boom\");\n}\n",
    )
    .unwrap();
    let fail_out = Command::new(cork)
        .args(["test", "--json", fail_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!fail_out.status.success());
    let fail_stdout = String::from_utf8_lossy(&fail_out.stdout);
    assert!(fail_stdout.contains("deliberate_fail_case"));
    let fjson = parse_json(&fail_stdout).unwrap();
    assert_eq!(fjson.get("ok").and_then(|v| v.as_bool()), Some(false));

    let empty_dir = tmp.join("empty_tests");
    fs::create_dir_all(&empty_dir).unwrap();
    fs::write(empty_dir.join("lib.obs"), "helper :: (x: quant) => quant { out x + 1; }\n").unwrap();
    let empty_out = Command::new(cork)
        .args(["test", "--json", empty_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(empty_out.status.success(), "0 discovered tests must exit 0");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_unknown_flag_exits_nonzero_and_preserves_existing_flags() {
    let cork = env!("CARGO_BIN_EXE_cork");

    let bad = Command::new(cork).arg("--unknown-nonexistent-flag").output().unwrap();
    assert!(!bad.status.success());

    let help = Command::new(cork).arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    for kw in ["lsp", "fmt", "lint", "test", "--wasm-abi", "--check", "--write"] {
        assert!(text.contains(kw), "missing '{}' in --help:\n{}", kw, text);
    }
}

#[test]
fn t5_cli_01_fmt_try_question_block_comment_array_closure_and_if_array() {
    let try_src = "f :: (r: Result<quant, strand>) => Result<quant, strand> {\n    x := match r {\n        Result::Ok(v) => v,\n        Result::Err(e) => {\n            out Result::Err(e);\n        }\n    }?;\n    out Result::Ok(x);\n}\n";
    let fmt_try = format_source(try_src).expect("format match? must pass");
    assert_eq!(fmt_try, try_src);

    let blk_comment_src = "/* header comment */\napex :: () => quant {\n    x := 1; /* note */\n    out x;\n}\n";
    let fmt_blk = format_source(blk_comment_src).expect("format block comment must pass");
    assert_eq!(fmt_blk, blk_comment_src);

    let arr_closure = "apex :: () => quant {\n    fns := [|x: quant| => quant {\n        out x + 1;\n    }];\n    out 0;\n}\n";
    let fmt_ac = format_source(arr_closure).expect("format [|x|] closure must pass");
    assert_eq!(fmt_ac, arr_closure);

    let if_arr = "apex :: () => quant {\n    if [1, 2][0] == 1 {\n        out 1;\n    }\n    out 0;\n}\n";
    let fmt_ia = format_source(if_arr).expect("format if [1, 2][0] must pass");
    assert_eq!(fmt_ia, if_arr);
}

#[test]
fn t5_cli_02_check_and_run_use_vault_actor_module() {
    let cork = env!("CARGO_BIN_EXE_cork");
    let tmp = temp_dir_for("t5_vault_actor_cli");
    let file = tmp.join("actor_mod.obs");
    fs::write(
        &file,
        "use vault::actor;\nuse vault::actor as act;\n\napex :: () => quant {\n    h := actor::ActorHandle { actor_id: 1, mailbox_capacity: 4 };\n    out act::route_actor_envelope(h.actor_id, 2, 3);\n}\n",
    )
    .unwrap();
    let check_out = Command::new(cork)
        .current_dir(repo_root())
        .args(["check", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        check_out.status.success(),
        "cork check use vault::actor failed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );
    let run_out = Command::new(cork)
        .current_dir(repo_root())
        .arg(file.to_str().unwrap())
        .output()
        .unwrap();
    assert!(
        run_out.status.success(),
        "cork run use vault::actor failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    let _ = fs::remove_dir_all(&tmp);
}

