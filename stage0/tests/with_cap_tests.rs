use obselete::{check, compile_to_bytecode, parse, run_vm, tokenize};

fn run_src(src: &str) -> Result<i64, String> {
    let tokens = tokenize(src).map_err(|e| format!("lex: {:?}", e))?;
    let prog = parse(&tokens).map_err(|e| format!("parse: {:?}", e))?;
    let typed = check(&prog).map_err(|e| format!("sem: {:?}", e.kind))?;
    let bc = compile_to_bytecode(&typed).map_err(|e| format!("bc: {:?}", e))?;
    match run_vm(&bc).map_err(|e| format!("vm: {:?}", e))? {
        obselete::vm::VmValue::Int(v) => Ok(v),
        other => Err(format!("unexpected result: {:?}", other)),
    }
}

#[test]
fn with_cap_auto_consumes_at_block_exit() {
    let src = r#"
        apex :: () => quant {
            with @FsCap as fs {
                _ := acheron("os://fs/tmp");
            }
            out 42;
        }
    "#;
    assert_eq!(run_src(src).expect("with block should auto-consume"), 42);
}

#[test]
fn with_cap_allows_explicit_pipe_consume() {
    let src = r#"
        apex :: () => quant {
            res :~ 0;
            with @FsCap as fs {
                res = fs >> scrub;
            }
            out res + 7;
        }
    "#;
    assert_eq!(run_src(src).expect("explicit consume in with block"), 7);
}

#[test]
fn with_cap_rejects_use_after_consume() {
    let src = r#"
        apex :: () => quant {
            with @FsCap as fs {
                _ := fs >> scrub;
                _ := fs;
            }
            out 0;
        }
    "#;
    let err = run_src(src).expect_err("use-after-consume inside with block must fail");
    assert!(err.contains("LinearValueUsedAfterMove"), "unexpected err: {err}");
}

#[test]
fn module_qualified_runtime_calls_work() {
    let src = r#"
        apex :: () => quant {
            c0 := cpu.cycles();
            guard(c0 >= 0, "cycles non-negative");
            guard(mem.leaks() == 0, "no leaks");
            r := mem.reclaim();
            out r + 10;
        }
    "#;
    assert!(run_src(src).expect("module-qualified runtime calls") >= 10);
}

#[test]
fn with_cap_loop_break_and_continue_scrub_without_leaks() {
    let src = r#"
        apex :: () => quant {
            acc :~ 0;
            i :~ 0;
            while i < 5 {
                i = i + 1;
                with @FsCap as _fs {
                    if i == 2 { continue; }
                    if i == 4 { break; }
                    acc = acc + i;
                }
            }
            with @NetworkCap as _net {
                scan k in 0..4 {
                    with @ProcessCap as _proc {
                        if k == 1 { continue; }
                        if k == 2 { break; }
                        acc = acc + 10;
                    }
                }
                guard(tears() == 1, "outer @NetworkCap must stay live after inner loop break");
            }
            guard(tears() == 0, "all with-caps must be scrubbed on break/continue/exit");
            out acc;
        }
    "#;
    // while: i=1 (+1), i=2 (continue), i=3 (+3), i=4 (break) => 4; scan: k=0 (+10), k=1 (continue), k=2 (break) => 10; total = 14
    assert_eq!(
        run_src(src).expect("with_cap break/continue should scrub cleanly"),
        14
    );
}

