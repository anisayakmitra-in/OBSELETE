use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use obselete::diagnostics::Severity;
use obselete::json::parse_json;
use obselete::{
    check_project_with_imports, check_source_with_imports, compile_to_bytecode,
    load_program_with_imports, run_vm, VmValue,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn make_temp_dir(label: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "obselete_mod_test_{}_{}_{}",
        label,
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn cork_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cork")
}

#[test]
fn test_module_relative_import_and_vm_run() {
    let dir = make_temp_dir("rel_vm");
    let helper = dir.join("helper.obs");
    let main = dir.join("main.obs");

    fs::write(
        &helper,
        "compute :: (x: quant) => quant {\n    out x * 2;\n}\n",
    )
    .unwrap();
    fs::write(
        &main,
        "use \"./helper.obs\";\n\napex :: () => quant {\n    out helper::compute(21);\n}\n",
    )
    .unwrap();

    let checked = check_project_with_imports(&main, false, false);
    assert!(
        checked
            .diagnostics
            .iter()
            .all(|d| d.severity != Severity::Error),
        "unexpected errors: {:?}",
        checked.diagnostics
    );
    let bc = compile_to_bytecode(&checked.typed).expect("bytecode compile");
    let val = run_vm(&bc).expect("vm run");
    assert_eq!(val, VmValue::Int(42));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_alias_and_name_collision() {
    let dir = make_temp_dir("alias_collision");
    fs::write(
        dir.join("mod_a.obs"),
        "foo :: () => quant {\n    out 40;\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("mod_b.obs"),
        "foo :: () => quant {\n    out 2;\n}\n",
    )
    .unwrap();
    let main = dir.join("main.obs");
    fs::write(
        &main,
        "use \"./mod_a.obs\" as ma;\nuse \"./mod_b.obs\" as mb;\n\napex :: () => quant {\n    out ma::foo() + mb::foo();\n}\n",
    )
    .unwrap();

    let checked = check_project_with_imports(&main, false, false);
    assert!(
        checked
            .diagnostics
            .iter()
            .all(|d| d.severity != Severity::Error),
        "unexpected errors: {:?}",
        checked.diagnostics
    );
    let bc = compile_to_bytecode(&checked.typed).expect("bytecode compile");
    let val = run_vm(&bc).expect("vm run");
    assert_eq!(val, VmValue::Int(42));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_vault_and_env_override() {
    let dir = make_temp_dir("vault_override");
    let custom_vault = dir.join("custom_vault");
    fs::create_dir_all(&custom_vault).unwrap();
    fs::write(
        custom_vault.join("math.obs"),
        "vault_probe :: () => quant {\n    out 77;\n}\n",
    )
    .unwrap();

    let main = dir.join("main.obs");
    fs::write(
        &main,
        "use vault::math;\n\napex :: () => quant {\n    out math::vault_probe();\n}\n",
    )
    .unwrap();

    // 1. Run via cork subprocess with OBSELETE_VAULT override
    let out = Command::new(cork_bin())
        .arg(&main)
        .env("OBSELETE_VAULT", &custom_vault)
        .output()
        .expect("run cork with OBSELETE_VAULT");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Int(77)"), "stdout: {stdout}");

    // 2. Repo vault::math::abs_val(-42) runs from external temp dir without OBSELETE_VAULT
    let repo_main = dir.join("repo_vault.obs");
    fs::write(
        &repo_main,
        "use vault::math;\n\napex :: () => quant {\n    out math::abs_val(-42);\n}\n",
    )
    .unwrap();
    let repo_out = Command::new(cork_bin())
        .arg(&repo_main)
        .env_remove("OBSELETE_VAULT")
        .output()
        .expect("run cork against repo vault");
    assert!(
        repo_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&repo_out.stderr)
    );
    let repo_stdout = String::from_utf8_lossy(&repo_out.stdout);
    assert!(repo_stdout.contains("Int(42)"), "stdout: {repo_stdout}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_entry_point_isolation() {
    let dir = make_temp_dir("entry_iso");
    fs::write(
        dir.join("lib.obs"),
        "good_helper :: () => quant {\n    out 42;\n}\n\napex :: () => quant {\n    moros(\"imported apex must never run\");\n    out 99;\n}\n",
    )
    .unwrap();
    let main = dir.join("main.obs");
    fs::write(
        &main,
        "use \"./lib.obs\";\n\napex :: () => quant {\n    out lib::good_helper();\n}\n",
    )
    .unwrap();

    let checked = check_project_with_imports(&main, false, false);
    assert!(checked.diagnostics.iter().all(|d| d.severity != Severity::Error));
    let bc = compile_to_bytecode(&checked.typed).expect("bytecode compile");
    let val = run_vm(&bc).expect("imported apex must not execute");
    assert_eq!(val, VmValue::Int(42));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_diamond_dependency() {
    let dir = make_temp_dir("diamond");
    fs::write(
        dir.join("d.obs"),
        "base :: () => quant {\n    out 21;\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("b.obs"),
        "use \"./d.obs\";\nfrom_b :: () => quant {\n    out d::base();\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("c.obs"),
        "use \"./d.obs\";\nfrom_c :: () => quant {\n    out d::base();\n}\n",
    )
    .unwrap();
    let a = dir.join("a.obs");
    fs::write(
        &a,
        "use \"./b.obs\";\nuse \"./c.obs\";\n\napex :: () => quant {\n    out b::from_b() + c::from_c();\n}\n",
    )
    .unwrap();

    let graph = load_program_with_imports(&a, false).expect("diamond load");
    assert_eq!(graph.modules.len(), 4, "d.obs must be loaded only once");

    let checked = check_project_with_imports(&a, false, false);
    assert!(checked.diagnostics.iter().all(|d| d.severity != Severity::Error));
    let bc = compile_to_bytecode(&checked.typed).expect("compile diamond");
    let val = run_vm(&bc).expect("run diamond");
    assert_eq!(val, VmValue::Int(42));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_cycles_missing_duplicate_alias_and_imported_errors() {
    let dir = make_temp_dir("errors");

    // 1. Self cycle A -> A
    let self_cyc = dir.join("self_cyc.obs");
    fs::write(
        &self_cyc,
        "use \"./self_cyc.obs\";\napex :: () => quant { out 0; }\n",
    )
    .unwrap();
    let sc_res = check_project_with_imports(&self_cyc, false, false);
    assert!(
        sc_res
            .diagnostics
            .iter()
            .any(|d| d.code == "OBS-E0402" && d.line == 1),
        "expected OBS-E0402 on line 1, got {:?}",
        sc_res.diagnostics
    );

    // 2. Mutual cycle A -> B -> A
    let cyc_a = dir.join("cyc_a.obs");
    let cyc_b = dir.join("cyc_b.obs");
    fs::write(&cyc_a, "use \"./cyc_b.obs\";\na :: () => quant { out 1; }\n").unwrap();
    fs::write(&cyc_b, "use \"./cyc_a.obs\";\nb :: () => quant { out 2; }\n").unwrap();
    let mc_res = check_project_with_imports(&cyc_a, false, false);
    assert!(
        mc_res
            .diagnostics
            .iter()
            .any(|d| d.code == "OBS-E0402" && d.line == 1),
        "expected OBS-E0402 on line 1, got {:?}",
        mc_res.diagnostics
    );

    // 3. Missing import
    let missing = dir.join("missing.obs");
    fs::write(
        &missing,
        "use \"./nope.obs\";\napex :: () => quant { out 0; }\n",
    )
    .unwrap();
    let m_res = check_project_with_imports(&missing, false, false);
    assert!(
        m_res
            .diagnostics
            .iter()
            .any(|d| d.code == "OBS-E0401" && d.line == 1),
        "expected OBS-E0401 on line 1, got {:?}",
        m_res.diagnostics
    );

    // 4. Duplicate alias
    fs::write(dir.join("x.obs"), "f :: () => quant { out 1; }\n").unwrap();
    fs::write(dir.join("y.obs"), "g :: () => quant { out 2; }\n").unwrap();
    let dup = dir.join("dup.obs");
    fs::write(
        &dup,
        "use \"./x.obs\" as same;\nuse \"./y.obs\" as same;\napex :: () => quant { out 0; }\n",
    )
    .unwrap();
    let d_res = check_project_with_imports(&dup, false, false);
    assert!(
        d_res.diagnostics.iter().any(|d| d.code == "OBS-E0402" && d.line == 2),
        "expected duplicate alias OBS-E0402 on line 2, got {:?}",
        d_res.diagnostics
    );

    // 5. Error inside imported file attributes exact file & line
    let bad_dep = dir.join("bad_dep.obs");
    fs::write(
        &bad_dep,
        "ok_fn :: () => quant { out 1; }\nbad_fn :: () => quant {\n    out \"wrong\";\n}\n",
    )
    .unwrap();
    let caller = dir.join("caller.obs");
    fs::write(
        &caller,
        "use \"./bad_dep.obs\";\napex :: () => quant { out bad_dep::ok_fn(); }\n",
    )
    .unwrap();
    let imp_err = check_project_with_imports(&caller, false, false);
    assert!(
        imp_err
            .diagnostics
            .iter()
            .any(|d| d.file.ends_with("bad_dep.obs") && d.line == 3),
        "expected error attributed to bad_dep.obs line 3, got {:?}",
        imp_err.diagnostics
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_cross_boundary_linear_cap_and_types() {
    let dir = make_temp_dir("cross_cap_types");
    let model = dir.join("model.obs");
    fs::write(
        &model,
        r#"
canon BONUS : quant = 2;

form Gauge {
    reading: quant,
}

impl Gauge {
    new :: (v: quant) => Gauge {
        out Gauge { reading: v };
    }

    score :: (self) => quant {
        out self.reading + BONUS;
    }
}

write_audit :: (cap: @FsCap, path: strand, payload: strand) => quant {
    _ := fs_write(cap, path, payload);
    out 1;
}
"#,
    )
    .unwrap();

    // Valid cross-module @FsCap move + Gauge form/impl/canon
    let ok_main = dir.join("ok_main.obs");
    fs::write(
        &ok_main,
        r#"
use "./model.obs";

apex :: () => quant {
    with @FsCap as fs {
        _ := model::write_audit(fs, "a.txt", "ok");
    }
    g := Gauge::new(40);
    out g.score();
}
"#,
    )
    .unwrap();
    let ok_res = check_project_with_imports(&ok_main, false, false);
    assert!(
        ok_res
            .diagnostics
            .iter()
            .all(|d| d.severity != Severity::Error),
        "unexpected errors: {:?}",
        ok_res.diagnostics
    );

    // Double use across module boundary -> OBS-E0205
    let bad_main = dir.join("bad_main.obs");
    fs::write(
        &bad_main,
        r#"
use "./model.obs";

apex :: () => quant {
    with @FsCap as fs {
        _ := model::write_audit(fs, "a.txt", "1");
        _ := model::write_audit(fs, "b.txt", "2");
    }
    out 0;
}
"#,
    )
    .unwrap();
    let bad_res = check_project_with_imports(&bad_main, false, false);
    assert!(
        bad_res.diagnostics.iter().any(|d| d.code == "OBS-E0205"),
        "expected OBS-E0205 on double cross-module move, got {:?}",
        bad_res.diagnostics
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_cli_json_and_inline_compat() {
    let dir = make_temp_dir("cli_json");
    let bad_import = dir.join("bad.obs");
    fs::write(
        &bad_import,
        "use \"./missing_mod.obs\";\napex :: () => quant { out 0; }\n",
    )
    .unwrap();

    let out = Command::new(cork_bin())
        .args(["check", "--json", bad_import.to_str().unwrap()])
        .output()
        .expect("run cork check --json");
    assert!(!out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed = parse_json(&stdout).expect("valid JSON envelope");
    assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(false));
    let diags = parsed
        .get("diagnostics")
        .and_then(|v| v.as_array())
        .expect("diagnostics array");
    assert_eq!(diags[0].get("code").and_then(|v| v.as_str()), Some("OBS-E0401"));
    assert_eq!(diags[0].get("line").and_then(|v| v.as_i64()), Some(1));

    // Inline compatibility without disk files
    let inline = check_source_with_imports(
        "<inline>",
        None,
        "apex :: () => quant { out 42; }",
        false,
        false,
    );
    assert!(inline.diagnostics.is_empty());

    let run_out = Command::new(cork_bin())
        .args(["--run", "apex :: () => quant { out 42; }"])
        .output()
        .expect("run cork --run");
    assert!(run_out.status.success());
    assert_eq!(String::from_utf8_lossy(&run_out.stdout).trim(), "Int(42)");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_colliding_forms_prisms_and_impls_disambiguated() {
    let dir = make_temp_dir("colliding_types");
    fs::write(
        dir.join("b.obs"),
        r#"
            form Point { x: quant }
            impl Point {
                make :: (v: quant) => Point { out Point { x: v }; }
                get :: (self) => quant { out self.x; }
            }
            prism Choice { Left(quant), Done }
        "#,
    )
    .unwrap();
    fs::write(
        dir.join("c.obs"),
        r#"
            form Point { y: strand }
            impl Point {
                make :: (s: strand) => Point { out Point { y: s }; }
                get :: (self) => strand { out self.y; }
            }
            prism Choice { Right(strand), Done }
        "#,
    )
    .unwrap();

    let ok_main = dir.join("ok_main.obs");
    fs::write(
        &ok_main,
        r#"
            use "./b.obs";
            use "./c.obs";

            read_b :: (p: b::Point) => quant { out p.x; }
            read_c :: (q: c::Point) => strand { out q.y; }

            apex :: () => quant {
                p := b::Point { x: 42 };
                q := c::Point { y: "hi" };
                pb := b::Point::make(10);
                qc := c::Point::make("ok");
                _ := pb.get();
                _ := qc.get();
                _ := read_c(q);
                cb := b::Choice::Left(7);
                cc := c::Choice::Right("ok");
                v1 := match cb {
                    b::Choice::Left(n) => n,
                    b::Choice::Done => 0,
                };
                v2 := match cc {
                    c::Choice::Right(_) => 1,
                    c::Choice::Done => 0,
                };
                out read_b(p) + v1 + v2;
            }
        "#,
    )
    .unwrap();
    let ok_res = check_project_with_imports(&ok_main, false, false);
    assert!(
        ok_res.diagnostics.iter().all(|d| d.severity != Severity::Error),
        "expected 0 errors for qualified colliding types, got {:?}",
        ok_res.diagnostics
    );

    // 1. Unqualified form literal -> OBS-E0208
    let amb_form = dir.join("amb_form.obs");
    fs::write(
        &amb_form,
        "use \"./b.obs\";\nuse \"./c.obs\";\napex :: () => quant { _ := Point { x: 42 }; out 0; }\n",
    )
    .unwrap();
    let af_res = check_project_with_imports(&amb_form, false, false);
    assert!(
        af_res
            .diagnostics
            .iter()
            .any(|d| d.code == "OBS-E0208" && d.message.contains("ambiguous imported form 'Point'")),
        "expected OBS-E0208 ambiguous form, got {:?}",
        af_res.diagnostics
    );

    // 2. Unqualified prism path -> OBS-E0208
    let amb_prism = dir.join("amb_prism.obs");
    fs::write(
        &amb_prism,
        "use \"./b.obs\";\nuse \"./c.obs\";\napex :: () => quant { _ := Choice::Done; out 0; }\n",
    )
    .unwrap();
    let ap_res = check_project_with_imports(&amb_prism, false, false);
    assert!(
        ap_res
            .diagnostics
            .iter()
            .any(|d| d.code == "OBS-E0208" && d.message.contains("ambiguous imported type 'Choice'")),
        "expected OBS-E0208 ambiguous prism, got {:?}",
        ap_res.diagnostics
    );

    // 3. Cross-module type mismatch (b::Point passed to c::Point) -> OBS-E0203
    let cross_form = dir.join("cross_form.obs");
    fs::write(
        &cross_form,
        r#"
            use "./b.obs";
            use "./c.obs";
            take_c :: (q: c::Point) => strand { out q.y; }
            apex :: () => quant {
                _ := take_c(b::Point { x: 1 });
                out 0;
            }
        "#,
    )
    .unwrap();
    let cf_res = check_project_with_imports(&cross_form, false, false);
    assert!(
        cf_res.diagnostics.iter().any(|d| d.code == "OBS-E0203"),
        "expected OBS-E0203 for b::Point -> c::Point, got {:?}",
        cf_res.diagnostics
    );

    // 4. Cross-module prism match arm mismatch -> OBS-E0203
    let cross_match = dir.join("cross_match.obs");
    fs::write(
        &cross_match,
        r#"
            use "./b.obs";
            use "./c.obs";
            apex :: () => quant {
                v := b::Choice::Left(1);
                out match v {
                    c::Choice::Left(n) => n,
                    _ => 0,
                };
            }
        "#,
    )
    .unwrap();
    let cm_res = check_project_with_imports(&cross_match, false, false);
    assert!(
        cm_res.diagnostics.iter().any(|d| d.code == "OBS-E0203"),
        "expected OBS-E0203 for c::Choice pattern on b::Choice, got {:?}",
        cm_res.diagnostics
    );

    // 5. Wrong field access on qualified form -> OBS-E0208 ("has no field 'y'")
    let bad_field = dir.join("bad_field.obs");
    fs::write(
        &bad_field,
        r#"
            use "./b.obs";
            use "./c.obs";
            apex :: () => quant {
                p := b::Point { x: 42 };
                _ := p.y;
                out 0;
            }
        "#,
    )
    .unwrap();
    let bf_res = check_project_with_imports(&bad_field, false, false);
    assert!(
        bf_res
            .diagnostics
            .iter()
            .any(|d| d.code == "OBS-E0208" && d.message.contains("has no field 'y'")),
        "expected OBS-E0208 missing field 'y', got {:?}",
        bf_res.diagnostics
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_module_imported_chained_canon_and_invalid_vault_path() {
    let dir = make_temp_dir("chained_canon");
    fs::write(
        dir.join("consts_a.obs"),
        "canon A : quant = 10;\ncanon B : quant = A + 5;\n",
    )
    .unwrap();
    fs::write(
        dir.join("consts_b.obs"),
        "use \"./consts_a.obs\";\nhelper :: () => quant { out 2; }\ncanon C : quant = consts_a::B * helper();\n",
    )
    .unwrap();
    let main_canon = dir.join("main_canon.obs");
    fs::write(
        &main_canon,
        "use \"./consts_b.obs\";\ncanon D : quant = consts_b::C + 12;\napex :: () => quant { out D; }\n",
    )
    .unwrap();

    let checked = check_project_with_imports(&main_canon, false, false);
    assert!(
        checked.diagnostics.iter().all(|d| d.severity != Severity::Error),
        "unexpected errors: {:?}",
        checked.diagnostics
    );
    let bc = compile_to_bytecode(&checked.typed).expect("bytecode compile");
    let val = run_vm(&bc).expect("vm run");
    assert_eq!(val, VmValue::Int(42));

    let bad_vault = dir.join("bad_vault.obs");
    fs::write(&bad_vault, "use vault::a::b;\napex :: () => quant { out 0; }\n").unwrap();
    let bv_res = check_project_with_imports(&bad_vault, false, false);
    assert!(
        bv_res.diagnostics.iter().any(|d| {
            d.code == "OBS-E0401"
                && d.line == 1
                && d.message.contains("invalid vault import path")
        }),
        "expected OBS-E0401 invalid vault import path on line 1, got {:?}",
        bv_res.diagnostics
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t5_mod_01_use_vault_actor_and_alias() {
    let dir = make_temp_dir("t5_vault_actor");
    let main = dir.join("main.obs");
    fs::write(
        &main,
        "use vault::actor;\nuse vault::actor as act;\n\napex :: () => quant {\n    h := actor::ActorHandle { actor_id: 1, mailbox_capacity: 4 };\n    r := act::route_actor_envelope(h.actor_id, 2, 3);\n    out r;\n}\n",
    )
    .unwrap();
    let checked = check_project_with_imports(&main, false, false);
    assert!(
        checked.diagnostics.iter().all(|d| d.severity != Severity::Error),
        "unexpected errors: {:?}",
        checked.diagnostics
    );
    let bc = compile_to_bytecode(&checked.typed).expect("bytecode");
    assert_eq!(run_vm(&bc).expect("vm"), VmValue::Int(121));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t5_mod_02_impl_on_imported_struct_canonical_mangling() {
    let dir = make_temp_dir("t5_impl_import");
    let helper = dir.join("box_mod.obs");
    let main = dir.join("main.obs");
    fs::write(&helper, "form Box {\n    val: quant,\n}\n").unwrap();
    fs::write(
        &main,
        "use \"./box_mod.obs\";\n\nimpl Box {\n    get :: (self: Box) => quant {\n        out self.val;\n    }\n}\n\napex :: () => quant {\n    b := Box { val: 42 };\n    out b.get();\n}\n",
    )
    .unwrap();
    let checked = check_project_with_imports(&main, false, false);
    assert!(
        checked.diagnostics.iter().all(|d| d.severity != Severity::Error),
        "unexpected errors: {:?}",
        checked.diagnostics
    );
    let bc = compile_to_bytecode(&checked.typed).expect("bytecode");
    assert_eq!(run_vm(&bc).expect("vm"), VmValue::Int(42));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t5_mod_03_three_segment_enum_path_via_axiom_alias() {
    let dir = make_temp_dir("t5_enum_alias");
    let types = dir.join("colors.obs");
    let main = dir.join("main.obs");
    fs::write(
        &types,
        "prism Color {\n    Red,\n    Blue(quant),\n}\n\naxiom Hue = Color;\n",
    )
    .unwrap();
    fs::write(
        &main,
        "use \"./colors.obs\";\n\napex :: () => quant {\n    c := colors::Hue::Red;\n    res := match c {\n        colors::Hue::Red => 42,\n        colors::Hue::Blue(v) => v,\n    };\n    out res;\n}\n",
    )
    .unwrap();
    let checked = check_project_with_imports(&main, false, false);
    assert!(
        checked.diagnostics.iter().all(|d| d.severity != Severity::Error),
        "unexpected errors: {:?}",
        checked.diagnostics
    );
    let bc = compile_to_bytecode(&checked.typed).expect("bytecode");
    assert_eq!(run_vm(&bc).expect("vm"), VmValue::Int(42));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t5_mod_04_lsp_unsaved_relative_and_parent_dotdot_overlay() {
    let fake_root = PathBuf::from(if cfg!(windows) {
        r"C:\nonexistent_tier5_overlay"
    } else {
        "/nonexistent_tier5_overlay"
    });
    let lib_path = fake_root.join("unsaved_lib.obs");
    let main_path = fake_root.join("main.obs");
    let sub_main = fake_root.join("sub").join("main2.obs");

    let mut overlay = std::collections::HashMap::new();
    overlay.insert(
        lib_path,
        "helper :: () => quant {\n    out 42;\n}\n".to_string(),
    );

    let main_src = "use \"./unsaved_lib.obs\";\n\napex :: () => quant {\n    out unsaved_lib::helper();\n}\n";
    let res1 = obselete::check_source_with_overlay(
        &main_path.to_string_lossy(),
        Some(&fake_root),
        main_src,
        &overlay,
        false,
        false,
    );
    assert!(
        res1.diagnostics.iter().all(|d| d.severity != Severity::Error),
        "dot-slash overlay failed: {:?}",
        res1.diagnostics
    );

    let sub_src = "use \"../unsaved_lib.obs\";\n\napex :: () => quant {\n    out unsaved_lib::helper();\n}\n";
    let sub_dir = fake_root.join("sub");
    let res2 = obselete::check_source_with_overlay(
        &sub_main.to_string_lossy(),
        Some(&sub_dir),
        sub_src,
        &overlay,
        false,
        false,
    );
    assert!(
        res2.diagnostics.iter().all(|d| d.severity != Severity::Error),
        "dot-dot parent overlay failed: {:?}",
        res2.diagnostics
    );
}
