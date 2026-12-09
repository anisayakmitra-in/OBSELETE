use obselete::{check, parse, tokenize};

fn check_src(src: &str) -> Result<(), String> {
    let tokens = tokenize(src).map_err(|e| format!("lex: {:?}", e))?;
    let prog = parse(&tokens).map_err(|e| format!("parse: {:?}", e))?;
    check(&prog)
        .map(|_| ())
        .map_err(|e| format!("{:?} at {}:{}", e.kind, e.span.line, e.span.col))
}

#[test]
fn rejects_leaked_linear_fscap() {
    let src = r#"
        leak_cap :: (cap: @FsCap) => quant {
            out 1;
        }
    "#;
    let err = check_src(src).expect_err("leaked @FsCap must fail");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");
}

#[test]
fn rejects_double_use_of_linear_fscap() {
    let src = r#"
        double_use :: (cap: @FsCap) => quant {
            a := cap >> scrub;
            b := cap >> scrub;
            out a + b;
        }
    "#;
    let err = check_src(src).expect_err("double-use of @FsCap must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_use_after_consume_of_linear_handle() {
    let src = r#"
        use_after_scrub :: (cap: @FsCap) => quant {
            @handle := cap;
            handle >> scrub;
            _ := handle;
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("use-after-consume of @handle must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_conditional_branch_consuming_linear_on_one_path() {
    let src = r#"
        partial_consume :: (cap: @FsCap, flag: bool) => quant {
            if flag {
                _ := cap >> scrub;
            }
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("one-sided branch consumption must fail");
    assert!(
        err.contains("LinearValueNotConsumed") || err.contains("LinearBranchMismatch"),
        "unexpected err: {err}"
    );
}

#[test]
fn rejects_linear_field_inside_non_linear_form() {
    let src = r#"
        form BadWrapper {
            cap: @FsCap,
            id: quant,
        }
        apex :: () => quant {
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("linear field in non-linear form must fail");
    assert!(
        err.contains("InvalidCapabilityType") || err.contains("Custom"),
        "unexpected err: {err}"
    );
}

#[test]
fn test_linear_cap_consumed_in_loop_rejected() {
    let src = r#"
        apex :: () => quant {
            with @FsCap as fs {
                i :~ 0;
                spin i < 2 {
                    _ := fs >> scrub;
                    i += 1;
                }
            }
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("moving @FsCap inside spin loop must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn test_linear_early_return_leak_rejected() {
    let src = r#"
        leak_early :: (cap: @FsCap, flag: bool) => quant {
            if flag {
                out 1;
            }
            _ := cap >> scrub;
            out 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let prog = parse(&tokens).unwrap();
    let err = check(&prog).expect_err("early return leaking cap must fail");
    let diag = obselete::diagnostics::Diagnostic::from_type_error("test.obs", src, &err);
    assert_eq!(diag.code, "OBS-E0204");
    assert!(diag.message.contains("Linear"), "{}", diag.message);
}

#[test]
fn test_nested_with_cap_and_multi_io_borrows_succeed() {
    let src = r#"
        apex :: () => quant {
            with @FsCap as a {
                with @FsCap as b {
                    _ := fs_write(b, "f1.txt", "hi");
                    _ := fs_read(b, "f1.txt");
                }
                _ := fs_exists(a, "f1.txt");
                _ := a >> scrub;
            }
            out 42;
        }
    "#;
    check_src(src).expect("nested with @Cap and sequential host I/O borrows should succeed");
}

#[test]
fn rejects_outer_linear_move_before_continue() {
    let src = r#"
        apex :: () => quant {
            q := q_alloc();
            i :~ 0;
            spin i < 3 {
                i += 1;
                if i == 1 {
                    q >> scrub;
                    continue;
                }
            }
            q >> scrub;
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("outer linear move before continue must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_outer_linear_move_before_break() {
    let src = r#"
        apex :: () => quant {
            q := q_alloc();
            i :~ 0;
            spin i < 3 {
                i += 1;
                if i == 1 {
                    q >> scrub;
                    break;
                }
            }
            q >> scrub;
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("outer linear move before break must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_asymmetric_outer_linear_move_both_break() {
    let src = r#"
        apex :: (flag: tik) => quant {
            q := q_alloc();
            spin true {
                if flag {
                    q >> scrub;
                    break;
                } else {
                    break;
                }
            }
            q >> scrub;
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("asymmetric break move must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_match_diverging_arm_outer_linear_move_before_break() {
    let src = r#"
        apex :: (b: tik) => quant {
            q := q_alloc();
            spin true {
                v := match b {
                    true => { q >> scrub; break; },
                    false => 1,
                };
                if v == 1 { break; }
            }
            q >> scrub;
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("match arm move before break must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_fscap_leak_via_break() {
    let src = r#"
        leak_via_break :: (cap: @FsCap, cond: bool) => quant {
            i :~ 0;
            spin i < 2 {
                if cond {
                    _ := cap >> scrub;
                    break;
                }
                i += 1;
            }
            _ := cap >> scrub;
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("@FsCap move before break must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_with_cap_outer_move_before_continue() {
    let src = r#"
        apex :: () => quant {
            with @FsCap as fs {
                i :~ 0;
                spin i < 2 {
                    if true {
                        _ := fs >> scrub;
                        continue;
                    }
                    i += 1;
                }
                _ := fs >> scrub;
            }
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("with-cap move before continue must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_nested_inner_loop_break_moving_outer_loop_linear() {
    let src = r#"
        apex :: (flag: tik) => quant {
            i :~ 0;
            spin i < 2 {
                q_outer := q_alloc();
                j :~ 0;
                spin j < 2 {
                    if flag {
                        q_outer >> scrub;
                        break;
                    }
                    j += 1;
                }
                q_outer >> scrub;
                i += 1;
            }
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("inner loop break moving outer-loop linear must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn allows_inner_loop_linear_with_break_continue_and_mixed_out() {
    let src = r#"
        valid_nested :: (flag: tik) => quant {
            scan i over 0..3 {
                j :~ 0;
                spin j < 3 {
                    q := q_alloc();
                    if j == 1 {
                        q >> scrub;
                        j += 1;
                        continue;
                    }
                    q >> scrub;
                    if flag && j == 2 {
                        break;
                    }
                    j += 1;
                }
            }
            out 0;
        }

        valid_break_vs_out :: (cond: tik) => quant {
            q := q_alloc();
            i :~ 0;
            spin i < 2 {
                if cond {
                    break;
                } else {
                    q >> scrub;
                    out 1;
                }
                i += 1;
            }
            q >> scrub;
            out 0;
        }
    "#;
    check_src(src).expect("valid inner-loop linear + break/continue/mixed-out must pass");
}

#[test]
fn rejects_same_scope_shadow_overwriting_unconsumed_linear() {
    let src = r#"
        apex :: () => quant {
            q := q_alloc();
            q := 42;
            out q;
        }
    "#;
    let err = check_src(src).expect_err("same-scope shadowing of unconsumed linear must fail");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");
}

#[test]
fn allows_same_scope_shadow_after_consume_and_nested_shadow() {
    let src = r#"
        apex :: () => quant {
            q := q_alloc();
            q := q_measure(q);
            q2 := q_alloc();
            {
                q2 := 99;
                _ := q2;
            }
            q2 >> scrub;
            out if q { 1 } else { 0 };
        }
    "#;
    check_src(src).expect("shadowing after move and nested-block shadowing must pass");
}

#[test]
fn rejects_shortcircuit_and_or_rhs_linear_move() {
    let src_and = r#"
        apex :: (cond: tik) => quant {
            q := q_alloc();
            if cond && q_measure(q) {
                out 1;
            }
            out 0;
        }
    "#;
    let err_and = check_src(src_and).expect_err("&& RHS linear move must fail");
    assert!(err_and.contains("LinearValueNotConsumed"), "unexpected err: {err_and}");

    let src_or = r#"
        apex :: (cond: tik) => quant {
            q := q_alloc();
            if cond || q_measure(q) {
                out 1;
            }
            out 0;
        }
    "#;
    let err_or = check_src(src_or).expect_err("|| RHS linear move must fail");
    assert!(err_or.contains("LinearValueNotConsumed"), "unexpected err: {err_or}");

    let valid = r#"
        ok :: (cond: tik) => quant {
            q := q_alloc();
            if q_measure(q) && cond {
                out 1;
            }
            if cond && q_measure(q_alloc()) {
                out 2;
            }
            out 0;
        }
    "#;
    check_src(valid).expect("LHS move and fresh RHS linear temporary must pass");
}

#[test]
fn rejects_vec_and_map_linear_indexing_and_get() {
    let src_idx = r#"
        apex :: () => quant {
            q := q_alloc();
            v := [q];
            a := v[0];
            b := v[0];
            a >> scrub;
            b >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let err_idx = check_src(src_idx).expect_err("v[0] on Vec<qubit> must fail");
    assert!(err_idx.contains("InvalidCapabilityType"), "unexpected err: {err_idx}");

    let src_vec_method = r#"
        apex :: () => quant {
            q := q_alloc();
            v := [q];
            a := v.get(0);
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let err_vm = check_src(src_vec_method).expect_err("v.get(0) on Vec<qubit> must fail");
    assert!(err_vm.contains("InvalidCapabilityType"), "unexpected err: {err_vm}");

    let src_vec_fn = r#"
        apex :: () => quant {
            q := q_alloc();
            v := [q];
            a := vec_get(v, 0);
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let err_vf = check_src(src_vec_fn).expect_err("vec_get(v, 0) on Vec<qubit> must fail");
    assert!(err_vf.contains("InvalidCapabilityType"), "unexpected err: {err_vf}");

    let src_map = r#"
        apex :: () => quant {
            q := q_alloc();
            m : Map<strand, qubit> :~ map_new();
            map_insert(m, "k", q);
            _ := map_get(m, "k");
            m >> scrub;
            out 0;
        }
    "#;
    let err_m = check_src(src_map).expect_err("map_get on Map<_, qubit> must fail");
    assert!(err_m.contains("InvalidCapabilityType"), "unexpected err: {err_m}");
}

#[test]
fn deduplicates_linear_not_consumed_in_recovering_mode() {
    let src = r#"
        apex :: () => quant {
            q := q_alloc();
            if false {
                q >> scrub;
            }
            out 0;
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let prog = parse(&tokens).unwrap();
    let (_typed, errs) = obselete::check_recovering(&prog);
    assert_eq!(errs.len(), 1, "expected single deduplicated OBS-E0204, got {:?}", errs);
    let diag = obselete::diagnostics::Diagnostic::from_type_error("test.obs", src, &errs[0]);
    assert_eq!(diag.code, "OBS-E0204");
}

fn check_code(src: &str) -> Result<(), (String, String)> {
    let tokens = tokenize(src).map_err(|e| ("LEX".to_string(), format!("{:?}", e)))?;
    let prog = parse(&tokens).map_err(|e| ("PARSE".to_string(), format!("{:?}", e)))?;
    check(&prog).map(|_| ()).map_err(|e| {
        let diag = obselete::diagnostics::Diagnostic::from_type_error("test.obs", src, &e);
        (diag.code, format!("{:?} at {}:{}", e.kind, e.span.line, e.span.col))
    })
}

#[test]
fn rejects_typevar_vec_new_push_leak_double_scan_double_consume_and_pre_unify_alias() {
    let vec_new_leak = r#"
        apex :: () => quant {
            q := q_alloc();
            v := Vec::new();
            v.push(q);
            out 0;
        }
    "#;
    let (code, err) = check_code(vec_new_leak).expect_err("Vec::new() + push(q) leak must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let double_scan = r#"
        apex :: () => quant {
            q := q_alloc();
            v := Vec::new();
            v.push(q);
            scan x over v {
                x >> scrub;
            }
            scan y over v {
                y >> scrub;
            }
            out 0;
        }
    "#;
    let (code, err_scan) =
        check_code(double_scan).expect_err("double scan on Vec::new() + push(q) must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_scan}");
    assert!(err_scan.contains("LinearValueUsedAfterMove"), "unexpected err: {err_scan}");

    let double_consume_fn = r#"
        consume_vec :: (v: Vec<qubit>) => quant {
            v >> scrub;
            out 0;
        }
        apex :: () => quant {
            q := q_alloc();
            v := Vec::new();
            v.push(q);
            _ := consume_vec(v);
            _ := consume_vec(v);
            out 0;
        }
    "#;
    let (code, err_dc) =
        check_code(double_consume_fn).expect_err("double consume_vec(v) must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_dc}");
    assert!(err_dc.contains("LinearValueUsedAfterMove"), "unexpected err: {err_dc}");

    let pre_unify_double_consume = r#"
        consume_vec :: (v: Vec<qubit>) => quant {
            v >> scrub;
            out 0;
        }
        apex :: () => quant {
            v := Vec::new();
            _ := consume_vec(v);
            _ := consume_vec(v);
            out 0;
        }
    "#;
    let (code, err_pdc) =
        check_code(pre_unify_double_consume).expect_err("pre-unify double consume_vec(v) must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_pdc}");

    let pre_unify_alias = r#"
        apex :: () => quant {
            q := q_alloc();
            v := Vec::new();
            v2 := v;
            v2.push(q);
            v2 >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err_pa) =
        check_code(pre_unify_alias).expect_err("pre-unify alias + move must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_pa}");
}

#[test]
fn rejects_typevar_map_new_insert_and_empty_array_push_leaks() {
    let map_leak = r#"
        apex :: () => quant {
            q := q_alloc();
            m := Map::new();
            m.insert("k", q);
            out 0;
        }
    "#;
    let (code, err_map) = check_code(map_leak).expect_err("Map::new() + insert(q) leak must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_map}");

    let empty_arr_leak = r#"
        apex :: () => quant {
            q := q_alloc();
            v := [];
            v.push(q);
            out 0;
        }
    "#;
    let (code, err_arr) = check_code(empty_arr_leak).expect_err("[] + push(q) leak must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_arr}");
}

#[test]
fn rejects_typevar_option_none_and_result_reassign_leaks_overwrite_and_double_move() {
    let opt_leak = r#"
        apex :: () => quant {
            x :~ Option::None;
            x = Option::Some(q_alloc());
            out 0;
        }
    "#;
    let (code, err_opt_leak) =
        check_code(opt_leak).expect_err("Option::None reassigned linear leak must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_opt_leak}");

    let opt_double_overwrite = r#"
        apex :: () => quant {
            x :~ Option::None;
            x = Option::Some(q_alloc());
            x = Option::Some(q_alloc());
            x >> scrub;
            out 0;
        }
    "#;
    let (code, err_opt_ow) = check_code(opt_double_overwrite)
        .expect_err("Option::None double overwrite of linear Option must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_opt_ow}");

    let opt_double_move = r#"
        take_opt :: (o: Option<qubit>) => quant {
            o >> scrub;
            out 0;
        }
        apex :: () => quant {
            x :~ Option::None;
            x = Option::Some(q_alloc());
            _ := take_opt(x);
            _ := take_opt(x);
            out 0;
        }
    "#;
    let (code, err_opt_dm) =
        check_code(opt_double_move).expect_err("Option::None reassigned double move must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_opt_dm}");

    let opt_pre_unify_double_move = r#"
        take_opt :: (o: Option<qubit>) => quant {
            o >> scrub;
            out 0;
        }
        apex :: () => quant {
            x := Option::None;
            _ := take_opt(x);
            _ := take_opt(x);
            out 0;
        }
    "#;
    let (code, err_opt_pudm) = check_code(opt_pre_unify_double_move)
        .expect_err("Option::None pre-unify double move must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_opt_pudm}");

    let res_err_leak = r#"
        apex :: () => quant {
            r :~ Result::Err("err");
            r = Result::Ok(q_alloc());
            out 0;
        }
    "#;
    let (code, err_res_leak) =
        check_code(res_err_leak).expect_err("Result::Err reassigned Result::Ok(q) leak must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_res_leak}");

    let res_ok_overwrite_leak = r#"
        apex :: () => quant {
            r :~ Result::Ok(1);
            r = Result::Err(q_alloc());
            r = Result::Ok(2);
            r >> scrub;
            out 0;
        }
    "#;
    let (code, err_res_ow) = check_code(res_ok_overwrite_leak)
        .expect_err("Result::Ok reassigned Result::Err(q) overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_res_ow}");
}

#[test]
fn rejects_typevar_promotion_across_branch_match_loop_shortcircuit_and_alias() {
    let if_then_only = r#"
        apex :: (cond: tik) => quant {
            q := q_alloc();
            v := Vec::new();
            if cond {
                v.push(q);
                v >> scrub;
            }
            out 0;
        }
    "#;
    let (code, err_if_then) =
        check_code(if_then_only).expect_err("TypeVar promoted & consumed in then branch only must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_if_then}");

    let if_else_only = r#"
        apex :: (cond: tik) => quant {
            v := Vec::new();
            if cond {
                _ := 1;
            } else {
                v.push(q_alloc());
                v >> scrub;
            }
            out 0;
        }
    "#;
    let (code, err_if_else) =
        check_code(if_else_only).expect_err("TypeVar promoted & consumed in else branch only must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_if_else}");

    let if_then_uaf_preserved_across_restore = r#"
        apex :: (cond: tik) => quant {
            v := Vec::new();
            if cond {
                a := v;
                b := v;
                a >> scrub;
                b >> scrub;
            } else {
                v.push(q_alloc());
                v >> scrub;
            }
            out 0;
        }
    "#;
    let err_uaf = check_src(if_then_uaf_preserved_across_restore)
        .expect_err("deferred UAF in then branch must not be masked by branch restore");
    assert!(err_uaf.contains("LinearValueUsedAfterMove"), "unexpected err: {err_uaf}");

    let match_arm_only = r#"
        apex :: (cond: tik) => quant {
            v := Vec::new();
            _ := match cond {
                true => 0,
                false => {
                    v.push(q_alloc());
                    v >> scrub;
                    1
                },
            };
            out 0;
        }
    "#;
    let (code, err_match) =
        check_code(match_arm_only).expect_err("TypeVar promoted & consumed in one match arm must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_match}");

    let spin_break_leak = r#"
        apex :: () => quant {
            v := Vec::new();
            i :~ 0;
            spin i < 2 {
                v.push(q_alloc());
                i += 1;
                break;
            }
            out 0;
        }
    "#;
    let (code, err_sb) =
        check_code(spin_break_leak).expect_err("TypeVar Vec promoted in spin+break and leaked must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_sb}");

    let spin_loop_move = r#"
        apex :: () => quant {
            v := Vec::new();
            i :~ 0;
            spin i < 2 {
                v.push(q_alloc());
                v >> scrub;
                i += 1;
            }
            out 0;
        }
    "#;
    let (code, err_loop) =
        check_code(spin_loop_move).expect_err("TypeVar promoted & moved inside spin loop must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_loop}");

    let shortcircuit_and_outer_q = r#"
        apex :: (cond: tik) => quant {
            q := q_alloc();
            v := Vec::new();
            if cond && { v.push(q); true } {
                out 1;
            }
            out 0;
        }
    "#;
    let (code, err_sc1) =
        check_code(shortcircuit_and_outer_q).expect_err("&& RHS moving outer q into TypeVar Vec must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_sc1}");

    let shortcircuit_and_vec = r#"
        apex :: (cond: tik) => quant {
            v := Vec::new();
            if cond && { v.push(q_alloc()); v >> scrub; true } {
                out 1;
            }
            out 0;
        }
    "#;
    let (code, err_sc2) =
        check_code(shortcircuit_and_vec).expect_err("&& RHS promoting and consuming TypeVar Vec must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err_sc2}");

    let deferred_alias = r#"
        apex :: () => quant {
            v := Vec::new();
            a := v;
            b := v;
            a.push(q_alloc());
            a >> scrub;
            b >> scrub;
            out 0;
        }
    "#;
    let (code, err_alias) =
        check_code(deferred_alias).expect_err("aliased TypeVar Vec promoted to linear must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err_alias}");
}

#[test]
fn rejects_vec_pop_vec_pop_builtin_and_deferred_borrow_copies_on_linear_elements() {
    let method_pop = r#"
        apex :: () => quant {
            q := q_alloc();
            v := [q];
            a := v.pop();
            b := v.pop();
            a >> scrub;
            b >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err_mp) = check_code(method_pop).expect_err("v.pop() on Vec<qubit> must fail");
    assert_eq!(code, "OBS-E0207", "unexpected err: {err_mp}");
    assert!(err_mp.contains("InvalidCapabilityType"), "unexpected err: {err_mp}");

    let builtin_pop = r#"
        apex :: () => quant {
            q := q_alloc();
            v := [q];
            a := vec_pop(v);
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err_bp) = check_code(builtin_pop).expect_err("vec_pop(v) on Vec<qubit> must fail");
    assert_eq!(code, "OBS-E0207", "unexpected err: {err_bp}");
    assert!(err_bp.contains("InvalidCapabilityType"), "unexpected err: {err_bp}");

    let deferred_pop = r#"
        apex :: () => quant {
            v := Vec::new();
            a := v.pop();
            v.push(q_alloc());
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err_dp) =
        check_code(deferred_pop).expect_err("deferred v.pop() before push(q_alloc()) must fail");
    assert_eq!(code, "OBS-E0207", "unexpected err: {err_dp}");

    let deferred_index = r#"
        apex :: () => quant {
            v := Vec::new();
            a := v[0];
            v.push(q_alloc());
            _ := q_measure(a);
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err_di) =
        check_code(deferred_index).expect_err("deferred v[0] before push(q_alloc()) must fail");
    assert_eq!(code, "OBS-E0207", "unexpected err: {err_di}");
}

#[test]
fn allows_valid_typevar_linear_containers_both_branches_and_non_linear_controls() {
    let valid = r#"
        take_int_vec :: (v: Vec<quant>) => quant {
            out v.len();
        }
        take_int_opt :: (o: Option<quant>) => quant {
            _ := o;
            out 0;
        }
        apex :: (cond: tik) => quant {
            q := q_alloc();
            v := Vec::new();
            v.push(q);
            v >> scrub;

            v_both := Vec::new();
            if cond {
                v_both.push(q_alloc());
                v_both >> scrub;
            } else {
                v_both.push(q_alloc());
                v_both >> scrub;
            }

            m := Map::new();
            m.insert("k", q_alloc());
            m >> scrub;

            o :~ Option::None;
            o = Option::Some(q_alloc());
            o >> scrub;

            r :~ Result::Err("e");
            r = Result::Ok(q_alloc());
            r >> scrub;

            nums := Vec::new();
            nums.push(10);
            nums.push(20);
            _ := nums.pop();
            _ := vec_pop(nums);

            nums2 := Vec::new();
            v2 := nums2;
            v3 := nums2;
            v2.push(1);
            _ := v3.len();

            nums3 := Vec::new();
            if cond {
                _ := take_int_vec(nums3);
            }
            nums3.push(1);

            oi := Option::None;
            _ := take_int_opt(oi);
            _ := take_int_opt(oi);
            out 0;
        }
    "#;
    check_src(valid).expect("valid TypeVar linear containers, branch parity, and non-linear controls must pass");
}

#[test]
fn rejects_exit_scope_and_early_return_typevar_closure_and_match_leaks_and_clones() {
    let p5_closure_early_return = r#"
        apex :: () => quant {
            f := |x, cond: tik| => {
                if cond {
                    out 1;
                }
                _ := q_measure(x);
                out 0;
            };
            out f(q_alloc(), true);
        }
    "#;
    let (code, err) =
        check_code(p5_closure_early_return).expect_err("closure early return TypeVar leak must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let closure_typevar_param_leak = r#"
        apex :: () => quant {
            f := |x| => 0;
            _ := f(q_alloc());
            out 0;
        }
    "#;
    let (code, err) =
        check_code(closure_typevar_param_leak).expect_err("closure TypeVar param leak must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let closure_typevar_param_clone = r#"
        apex :: () => quant {
            f := |x| => {
                a := x;
                b := x;
                a
            };
            q := f(q_alloc());
            q >> scrub;
            out 0;
        }
    "#;
    let (code, err) =
        check_code(closure_typevar_param_clone).expect_err("closure TypeVar param clone must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let typevar_vec_closure_clone_same_stmt = r#"
        apex :: () => quant {
            v := Vec::new();
            f := |x| => {
                a := x;
                b := x;
                a
            };
            v.push(q_alloc());
            w := f(v);
            w >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(typevar_vec_closure_clone_same_stmt)
        .expect_err("TypeVar Vec closure clone must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let match_typevar_pattern_clone = r#"
        apex :: () => quant {
            o :~ Option::None;
            _ := match o {
                Option::Some(q) => {
                    a := q;
                    b := q;
                    1
                },
                Option::None => 0,
            };
            o = Option::Some(q_alloc());
            o >> scrub;
            out 0;
        }
    "#;
    let (code, err) =
        check_code(match_typevar_pattern_clone).expect_err("match TypeVar pattern clone must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let same_scope_shadow_deferred_uaf = r#"
        apex :: () => quant {
            v := Vec::new();
            a := v;
            b := v;
            v := Vec::new();
            a.push(q_alloc());
            a >> scrub;
            b >> scrub;
            v.push(1);
            out 0;
        }
    "#;
    let (code, err) = check_code(same_scope_shadow_deferred_uaf)
        .expect_err("same-scope shadowed TypeVar deferred UAF must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_assign_rhs_borrow_unify_wiped_uaf_conditional_overwrite_and_spin_typevar_overwrites() {
    let p1_assign_rhs_borrow_unify = r#"
        apex :: () => quant {
            q := q_alloc();
            v :~ Vec::new();
            v = {
                v.push(q);
                [q_alloc()]
            };
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) =
        check_code(p1_assign_rhs_borrow_unify).expect_err("assign RHS borrow unify must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let p2_assign_wiped_deferred_uaf_straight = r#"
        apex :: () => quant {
            v :~ Vec::new();
            a := v;
            b := v;
            a >> scrub;
            b >> scrub;
            v = Vec::new();
            v.push(q_alloc());
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(p2_assign_wiped_deferred_uaf_straight)
        .expect_err("straight assign wiping deferred_uaf must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let p3b_assign_wipes_branch_deferred_uaf = r#"
        apex :: (cond: tik) => quant {
            a :~ Option::None;
            v :~ [a];
            if cond {
                v >> scrub;
            }
            v = [Option::None];
            a = Option::Some(q_alloc());
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(p3b_assign_wipes_branch_deferred_uaf)
        .expect_err("assign wiping branch deferred_uaf must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let if_then_reassign_typevar_before_promote = r#"
        apex :: (cond: tik) => quant {
            a :~ Option::None;
            v :~ [a];
            if cond {
                v = [Option::None];
            }
            a = Option::Some(q_alloc());
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(if_then_reassign_typevar_before_promote)
        .expect_err("conditional TypeVar overwrite before promote must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let spin_overwrite_before_push = r#"
        apex :: () => quant {
            v :~ Vec::new();
            i :~ 0;
            spin i < 2 {
                v = Vec::new();
                v.push(q_alloc());
                i += 1;
            }
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(spin_overwrite_before_push)
        .expect_err("spin TypeVar overwrite before push must fail");
    assert!(
        code == "OBS-E0204" || code == "OBS-E0205",
        "unexpected code {code}: {err}"
    );

    let spin_option_overwrite_before_some = r#"
        apex :: () => quant {
            x :~ Option::None;
            i :~ 0;
            spin i < 2 {
                x = Option::None;
                x = Option::Some(q_alloc());
                i += 1;
            }
            x >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(spin_option_overwrite_before_some)
        .expect_err("spin Option TypeVar overwrite before Some must fail");
    assert!(
        code == "OBS-E0204" || code == "OBS-E0205",
        "unexpected code {code}: {err}"
    );

    let spin_after_scrub_overwrite = r#"
        apex :: () => quant {
            v :~ Vec::new();
            v >> scrub;
            i :~ 0;
            spin i < 2 {
                v = [q_alloc()];
                i += 1;
            }
            out 0;
        }
    "#;
    let (code, err) = check_code(spin_after_scrub_overwrite)
        .expect_err("spin loop re-initializing scrubbed TypeVar outer binding must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
}

#[test]
fn rejects_shortcircuit_and_or_typevar_deferred_uaf() {
    let p4_and_rhs_typevar_reassign = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            if cond && { v >> scrub; true } {
                _ := 1;
            }
            v = [q_alloc()];
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(p4_and_rhs_typevar_reassign)
        .expect_err("short-circuit && RHS TypeVar move + reassign must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let and_rhs_array_lit_promoted_later = r#"
        apex :: (cond: tik) => quant {
            a :~ Option::None;
            v := [a];
            if cond && { v >> scrub; true } {
                _ := 1;
            }
            a = Option::Some(q_alloc());
            a >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(and_rhs_array_lit_promoted_later)
        .expect_err("short-circuit && RHS TypeVar array promoted later must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let and_rhs_vec_push_option_late_unify = r#"
        apex :: (cond: tik) => quant {
            v := Vec::new();
            x :~ Option::None;
            v.push(x);
            if cond && { v >> scrub; true } {
                _ := 1;
            }
            x = Option::Some(q_alloc());
            x >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(and_rhs_vec_push_option_late_unify)
        .expect_err("short-circuit && RHS Vec<Option<T>> promoted later must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");

    let or_rhs_vec_push_option_late_unify = r#"
        apex :: (cond: tik) => quant {
            v := Vec::new();
            x :~ Option::None;
            v.push(x);
            if cond || { v >> scrub; true } {
                _ := 1;
            }
            x = Option::Some(q_alloc());
            x >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(or_rhs_vec_push_option_late_unify)
        .expect_err("short-circuit || RHS Vec<Option<T>> promoted later must fail");
    assert_eq!(code, "OBS-E0205", "unexpected err: {err}");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn rejects_closure_outer_borrow_then_scrub_and_generic_linear_bypass() {
    let closure_borrow_concrete_vec_then_scrub = r#"
        apex :: () => quant {
            v := [q_alloc()];
            f := |x: quant| => {
                v.push(q_alloc());
                x
            };
            v >> scrub;
            _ := f(1);
            out 0;
        }
    "#;
    let (code, err) = check_code(closure_borrow_concrete_vec_then_scrub)
        .expect_err("closure borrowing outer concrete linear Vec must fail");
    assert!(
        code == "OBS-E0205" || code == "OBS-E0207",
        "unexpected code {code}: {err}"
    );

    let closure_borrow_typevar_vec_then_scrub = r#"
        apex :: () => quant {
            v := Vec::new();
            f := |x: quant| => {
                v.push(q_alloc());
                x
            };
            v >> scrub;
            _ := f(1);
            out 0;
        }
    "#;
    let (code, err) = check_code(closure_borrow_typevar_vec_then_scrub)
        .expect_err("closure borrowing outer TypeVar->linear Vec must fail");
    assert!(
        code == "OBS-E0205" || code == "OBS-E0207",
        "unexpected code {code}: {err}"
    );

    let closure_borrow_deferred_typevar_len = r#"
        apex :: () => quant {
            v := Vec::new();
            f := |x: quant| => {
                _ := v.len();
                x
            };
            v.push(q_alloc());
            v >> scrub;
            _ := f(1);
            out 0;
        }
    "#;
    let (code, err) = check_code(closure_borrow_deferred_typevar_len)
        .expect_err("closure borrowing deferred TypeVar Vec promoted later must fail");
    assert_eq!(code, "OBS-E0207", "unexpected err: {err}");

    let closure_borrow_with_fscap = r#"
        apex :: () => quant {
            with @FsCap as fs {
                f := |x: quant| => {
                    _ := fs_exists(fs, "a");
                    x
                };
                _ := f(1);
            }
            out 0;
        }
    "#;
    let (code, err) = check_code(closure_borrow_with_fscap)
        .expect_err("closure borrowing with @FsCap binding must fail");
    assert_eq!(code, "OBS-E0207", "unexpected err: {err}");

    let generic_fn_clones_linear_param = r#"
        id_clone<T> :: (x: T) => T {
            a := x;
            b := x;
            out a;
        }
        apex :: () => quant {
            q := id_clone(q_alloc());
            q >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(generic_fn_clones_linear_param)
        .expect_err("generic function cloning linear argument must fail");
    assert!(
        code == "OBS-E0207" || code == "OBS-E0205",
        "unexpected code {code}: {err}"
    );

    let generic_fn_leaks_linear_param = r#"
        drop_t<T> :: (x: T) => quant {
            out 0;
        }
        apex :: () => quant {
            _ := drop_t(q_alloc());
            out 0;
        }
    "#;
    let (code, err) = check_code(generic_fn_leaks_linear_param)
        .expect_err("generic function leaking linear argument must fail");
    assert!(
        code == "OBS-E0207" || code == "OBS-E0204",
        "unexpected code {code}: {err}"
    );
}

#[test]
fn allows_valid_typevar_closure_spin_shortcircuit_and_nonlinear_generic_controls() {
    let valid = r#"
        id_ok<T> :: (x: T) => T {
            out x;
        }
        dup<T> :: (x: T) => Vec<T> {
            out [x, x];
        }
        apex :: (cond: tik) => quant {
            f_lin := |x| => {
                x >> scrub;
                0
            };
            _ := f_lin(q_alloc());

            f_nl := |x| => {
                a := x;
                b := x;
                a + b
            };
            _ := f_nl(21);

            v_outer := Vec::new();
            f_early := |x: quant| => {
                out 0;
            };
            v_outer.push(q_alloc());
            v_outer >> scrub;
            _ := f_early(1);

            v_spin :~ Vec::new();
            i :~ 0;
            spin i < 2 {
                v_spin = Vec::new();
                v_spin.push(1);
                i += 1;
            }

            o_spin :~ Option::None;
            j :~ 0;
            spin j < 2 {
                o_spin = Option::None;
                o_spin = Option::Some(1);
                j += 1;
            }

            v_cap := Vec::new();
            f_cap := |x: quant| => {
                v_cap.push(x);
                x
            };
            _ := f_cap(1);

            v_and :~ Vec::new();
            if cond && { v_and >> scrub; true } {
                _ := 1;
            }
            v_and = [1];

            v_or :~ Vec::new();
            if cond || { v_or >> scrub; true } {
                _ := 1;
            }
            v_or = [2];

            _ := id_ok(42);
            d := dup(42);
            out d.len();
        }
    "#;
    check_src(valid).expect(
        "valid TypeVar closures, spin non-linear overwrites, short-circuit controls, and non-linear generics must pass",
    );
}

#[test]
fn allows_valid_empty_typevar_reassignment_positive_controls() {
    let pos09_valid_vec_new_then_reassign_then_push_q = r#"
        apex :: () => quant {
            v :~ Vec::new();
            v = Vec::new();
            v.push(q_alloc());
            v >> scrub;
            out 0;
        }
    "#;
    check_src(pos09_valid_vec_new_then_reassign_then_push_q)
        .expect("pos09: straight-line empty Vec::new() reassign before push(q_alloc()) must pass");

    let pos10_valid_opt_none_reassign_none_then_some_q = r#"
        apex :: () => quant {
            o :~ Option::None;
            o = Option::None;
            o = Option::Some(q_alloc());
            o >> scrub;
            out 0;
        }
    "#;
    check_src(pos10_valid_opt_none_reassign_none_then_some_q)
        .expect("pos10: straight-line empty Option::None reassign before Some(q_alloc()) must pass");

    let s22_pos_if_branch_reset_empty_typevar_vec_before_push_q = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            if cond {
                v = Vec::new();
            }
            v.push(q_alloc());
            v >> scrub;
            out 0;
        }
    "#;
    check_src(s22_pos_if_branch_reset_empty_typevar_vec_before_push_q)
        .expect("s22: if-branch reset of empty Vec::new() before push(q_alloc()) must pass");

    let loop_local_reassign = r#"
        apex :: () => quant {
            i :~ 0;
            spin i < 2 {
                v :~ Vec::new();
                v = Vec::new();
                v.push(q_alloc());
                v >> scrub;
                i += 1;
            }
            out 0;
        }
    "#;
    check_src(loop_local_reassign)
        .expect("loop_local_reassign: loop-local empty Vec::new() reassign and scrub must pass");
}

#[test]
fn rejects_populated_typevar_container_overwrites() {
    let array_lit_overwritten_with_vec_new = r#"
        apex :: () => quant {
            a :~ Option::None;
            v :~ [a];
            v = Vec::new();
            a = Option::Some(q_alloc());
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(array_lit_overwritten_with_vec_new)
        .expect_err("overwriting [a] with Vec::new() before promote must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let pushed_vec_overwritten_with_vec_new = r#"
        apex :: () => quant {
            v :~ Vec::new();
            a :~ Option::None;
            v.push(a);
            v = Vec::new();
            a = Option::Some(q_alloc());
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(pushed_vec_overwritten_with_vec_new)
        .expect_err("overwriting v after v.push(a) with Vec::new() before promote must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let rhs_push_then_vec_new_overwrite = r#"
        apex :: () => quant {
            v :~ Vec::new();
            a :~ Option::None;
            v = { v.push(a); Vec::new() };
            a = Option::Some(q_alloc());
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(rhs_push_then_vec_new_overwrite)
        .expect_err("v = { v.push(a); Vec::new() } before promote must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let if_branch_push_then_vec_new_overwrite = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            a :~ Option::None;
            if cond {
                v.push(a);
            } else {
                a >> scrub;
            }
            v = Vec::new();
            a = Option::Some(q_alloc());
            a >> scrub;
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(if_branch_push_then_vec_new_overwrite)
        .expect_err("if cond { v.push(a); } followed by v = Vec::new() before promote must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");
}

#[test]
fn rejects_loop_break_continue_match_and_map_empty_placeholder_bypasses() {
    let adv_if_break_push_opt_none_overwrite = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    v.push(Option::None);
                    break;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_if_break_push_opt_none_overwrite)
        .expect_err("if-break push(Option::None) then Vec::new() overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let adv_if_continue_push_opt_none_overwrite = r#"
        apex :: () => quant {
            v :~ Vec::new();
            i :~ 0;
            spin i < 2 {
                i += 1;
                if i == 1 {
                    v.push(Option::None);
                    continue;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_if_continue_push_opt_none_overwrite)
        .expect_err("if-continue push(Option::None) then Vec::new() overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let adv_for_break_push_opt_none_overwrite = r#"
        apex :: () => quant {
            v :~ Vec::new();
            scan i over 0..3 {
                if i == 1 {
                    v.push(Option::None);
                    break;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_for_break_push_opt_none_overwrite)
        .expect_err("scan/for-break push(Option::None) then Vec::new() overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let adv_match_break_real = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                _ := match cond {
                    true => {
                        v.push(Option::None);
                        break;
                    },
                    false => 0,
                };
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_match_break_real)
        .expect_err("match-break push(Option::None) then Vec::new() overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let adv_if_break_in_then_else_empty = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    v.push(Option::None);
                    break;
                } else {
                    _ := 0;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_if_break_in_then_else_empty)
        .expect_err("if-then-break with empty else push(Option::None) overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let adv_if_else_break_push_opt_none = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    _ := 0;
                } else {
                    v.push(Option::None);
                    break;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_if_else_break_push_opt_none)
        .expect_err("if-else-break push(Option::None) overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let adv_if_break_map_insert_overwrite = r#"
        apex :: (cond: tik) => quant {
            m :~ Map::new();
            spin cond {
                if cond {
                    m.insert("k", Option::None);
                    break;
                }
            }
            m = Map::new();
            m.insert("k", Option::Some(q_alloc()));
            m >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_if_break_map_insert_overwrite)
        .expect_err("if-break m.insert(Option::None) then Map::new() overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let adv_if_break_vec_push_fn_overwrite = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    vec_push(v, Option::None);
                    break;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(adv_if_break_vec_push_fn_overwrite)
        .expect_err("if-break vec_push(v, Option::None) then Vec::new() overwrite must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let both_diverge_if_break_push_opt_none = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    v.push(Option::None);
                    break;
                } else {
                    break;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(both_diverge_if_break_push_opt_none)
        .expect_err("both-diverge if-break push(Option::None) then Vec::new() must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let diverge_break_and_return_if = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    v.push(Option::None);
                    break;
                } else {
                    out 0;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(diverge_break_and_return_if)
        .expect_err("if-break + else-out push(Option::None) then Vec::new() must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let nested_if_break_inside_return_branch = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    if !cond {
                        v.push(Option::None);
                        break;
                    }
                    out 0;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(nested_if_break_inside_return_branch)
        .expect_err("nested if-break inside DivergesReturn branch must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let match_all_diverge_break_push_opt_none = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                _ := match cond {
                    true => {
                        v.push(Option::None);
                        break;
                    },
                    false => {
                        break;
                    },
                };
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(match_all_diverge_break_push_opt_none)
        .expect_err("all-diverging match-break push(Option::None) then Vec::new() must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");

    let nested_spin_inner_break_clears_loop_local_and_outer = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                w :~ Vec::new();
                spin cond {
                    if cond {
                        v.push(Option::None);
                        w.push(Option::None);
                        break;
                    }
                }
                w = Vec::new();
                w.push(Option::Some(q_alloc()));
                w >> scrub;
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    let (code, err) = check_code(nested_spin_inner_break_clears_loop_local_and_outer)
        .expect_err("nested spin inner break mutating outer v and w must fail");
    assert_eq!(code, "OBS-E0204", "unexpected err: {err}");
    assert!(err.contains("LinearValueNotConsumed"), "unexpected err: {err}");
}

#[test]
fn allows_loop_break_without_mutation_and_mutable_linear_reassignment_controls() {
    let spin_break_unmutated_then_reassign = r#"
        apex :: (cond: tik) => quant {
            v :~ Vec::new();
            spin cond {
                if cond {
                    break;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    check_src(spin_break_unmutated_then_reassign)
        .expect("spin if-break without mutating empty Vec must allow post-loop Vec::new() reassign");

    let scan_break_unmutated_then_reassign = r#"
        apex :: () => quant {
            v :~ Vec::new();
            scan i over 0..3 {
                if i == 1 {
                    break;
                }
            }
            v = Vec::new();
            v.push(Option::Some(q_alloc()));
            v >> scrub;
            out 0;
        }
    "#;
    check_src(scan_break_unmutated_then_reassign)
        .expect("scan if-break without mutating empty Vec must allow post-loop Vec::new() reassign");

    let loop_local_scrubbed_on_break_else_reassign = r#"
        apex :: (cond: tik) => quant {
            spin cond {
                v :~ Vec::new();
                if cond {
                    v.push(Option::None);
                    v >> scrub;
                    break;
                }
                v = Vec::new();
                v.push(Option::Some(q_alloc()));
                v >> scrub;
            }
            out 0;
        }
    "#;
    check_src(loop_local_scrubbed_on_break_else_reassign)
        .expect("loop-local Vec scrubbed on break must allow fallthrough Vec::new() reassign");

    let mut_qubit_reassign_after_scrub = r#"
        apex :: () => quant {
            q :~ q_alloc();
            q >> scrub;
            q = q_alloc();
            q >> scrub;
            out 0;
        }
    "#;
    check_src(mut_qubit_reassign_after_scrub)
        .expect("static mutable qubit reassign after scrub must pass");

    let mut_vec_promote_scrub_reassign = r#"
        apex :: () => quant {
            v :~ Vec::new();
            v.push(q_alloc());
            v >> scrub;
            v = Vec::new();
            v.push(q_alloc());
            v >> scrub;
            out 0;
        }
    "#;
    check_src(mut_vec_promote_scrub_reassign)
        .expect("static mutable promoted Vec reassign after scrub must pass");
}

#[test]
fn t5_lin_01_actor_rejects_qubit_and_cap_fields() {
    let bad_qubit_actor = r#"
        actor BadQ {
            q: qubit,
            msg noop() {}
        }
    "#;
    let err1 = check_src(bad_qubit_actor).expect_err("actor with qubit field must fail");
    assert!(err1.contains("InvalidCapabilityType"), "got: {err1}");

    let bad_cap_actor = r#"
        actor BadCap {
            cap: @FsCap,
            msg noop() {}
        }
    "#;
    let err2 = check_src(bad_cap_actor).expect_err("actor with @FsCap field must fail");
    assert!(err2.contains("InvalidCapabilityType"), "got: {err2}");
}

#[test]
fn t5_lin_02_repl_prism_rejects_linear_payload() {
    let mut s = obselete::live::LiveSession::new();
    let err = s
        .eval_input("prism Bad { Q(qubit) }")
        .expect_err("non-linear prism with qubit payload must fail in REPL");
    assert!(
        err.message.contains("InvalidCapabilityType"),
        "got: {:?}",
        err
    );
}

#[test]
fn t5_lin_03_vec_qubit_scrub_and_direct_scrub_zero_leaks() {
    let src = r#"
        apex :: () => quant {
            v :~ Vec::new();
            v.push(q_alloc());
            v >> scrub;
            q_alloc() >> scrub;
            out leaks();
        }
    "#;
    let tokens = tokenize(src).unwrap();
    let prog = parse(&tokens).unwrap();
    let typed = check(&prog).expect("vec<qubit> + direct scrub must typecheck");
    let bc = obselete::compile_to_bytecode(&typed).unwrap();
    let val = obselete::run_vm(&bc).unwrap();
    assert_eq!(val, obselete::VmValue::Int(0));
}

#[test]
fn t5_lin_04_unconsumed_qubit_across_branches_rejected() {
    let src = r#"
        branch_leak :: (q: qubit, flag: bool) => quant {
            if flag {
                q >> scrub;
            }
            out 0;
        }
    "#;
    let err = check_src(src).expect_err("partial qubit consume must fail");
    assert!(err.contains("LinearValueNotConsumed"), "got: {err}");
}




