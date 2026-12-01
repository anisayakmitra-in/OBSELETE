use std::env;
use std::fs;
use obselete::{check, compile_to_bytecode, parse, run_vm, tokenize};

fn main() {
    let raw_args: Vec<String> = env::args().collect();
    let deny_density = raw_args.iter().any(|a| a == "--deny-density");
    let allow_legacy = raw_args.iter().any(|a| a == "--legacy-syntax");
    let args: Vec<String> = raw_args.into_iter().filter(|a| a != "--deny-density" && a != "--legacy-syntax").collect();
    if args.len() < 2 || args[1] == "--help" || args[1] == "-h" {
        println!("OBSELETE Toolchain & Runtime (cork/obs) v0.0.1");
        println!("  - Phase 1: Lexer & Monotonic Tokenizer");
        println!("  - Phase 2: Pratt Precedence Parser & Monomorphic AST");
        println!("  - Phase 3: Semantic Analyzer & Linear Type Checker");
        println!("  - Phase 4: Bytecode Compiler & Lightweight Adjoint VM");
        println!("  - Phase 5: Codegen (.non Native Omni-Node & .nox Native Omnimodal eXecutable)");
        println!("  - Phase 6: Orchestration (.flow Fast Linear Orchestration Waveform)");
        println!("  - Phase 7: Quantum Affine No-Cloning Superposition");
        println!("  - Phase 8: Core Types (quant, strand, tik, sink, single)");
        println!("  - Phase 9: 28 Standard Library Operations (achlys, nyx, moros, lethes, chaos)");
        println!("\nUsage:");
        println!("  cork / obs --live                  Launch L.I.V.E. (Live Invertible Vector Environment)");
        println!("  cork / obs --flow <file.flow>      Execute .flow automation pipeline");
        println!("  cork / obs --run \"<code>\"           Execute code directly in Time-Travel VM");
        println!("  cork shade \"<code>\"                Execute code in S.H.A.D.E.");
        println!("  obs build <in.obs> -o <out.nox>    Emit native PE32+ (.nox) or Wasm (.non) binary");
        println!("  cork / obs --emit-nox <out> <in>   (Deprecated alias for obs build)");
        println!("  cork / obs <file.obs>              Compile & execute source file");
        return;
    }

    if args[1] == "--version" || args[1] == "-v" {
        println!("OBSELETE Engine v0.0.1 (cork/obs)");
        println!("Zero dependencies | Affine linear memory model | L.I.V.E. runtime");
        return;
    }

    if args[1] == "--live" || args[1] == "live" {
        obselete::live::start_live_cockpit();
        return;
    }

    if args[1] == "--flow" {
        if args.len() < 3 {
            eprintln!("Error: --flow requires path to .flow file.");
            std::process::exit(1);
        }
        let flow_content = match fs::read_to_string(&args[2]) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("Error reading .flow file '{}': {}", args[2], e);
                std::process::exit(1);
            }
        };
        match obselete::flow::parse_flow(&flow_content) {
            Ok(doc) => {
                println!("=== Executing Sovereign Flow: '{}' ===", doc.name);
                for (i, step) in doc.steps.iter().enumerate() {
                    println!("  [{:02}] Step '{}':", i + 1, step.name);
                    for (k, v) in &step.entries {
                        println!("       * {}: {}", k, v);
                    }
                }
                println!("[SUCCESS] Flow '{}' orchestrated with {} steps!", doc.name, doc.steps.len());
                return;
            }
            Err(err) => {
                eprintln!("  [FAIL] Flow Syntax Error at line {}: {}", err.line, err.message);
                std::process::exit(1);
            }
        }
    }

    let is_build_cmd = args[1] == "build";
    let legacy_emit_non = args[1] == "--emit-non" || args[1] == "--emit-wasm";
    let legacy_emit_nox = args[1] == "--emit-nox" || args[1] == "--emit-exe";
    let is_run_mode = args[1] == "--run";
    let is_eval_mode = args[1] == "--shade" || args[1] == "shade" || args[1] == "--eval";

    let mut is_emit_non = legacy_emit_non;
    let mut is_emit_nox = legacy_emit_nox;

    let (source, output_target) = if is_build_cmd {
        if args.len() < 3 {
            eprintln!("Error: 'build' requires an input .obs file (usage: obs build <in.obs> -o <out.nox|out.non>).");
            std::process::exit(1);
        }
        let input_path = &args[2];
        let mut out_path: Option<String> = None;
        let mut i = 3;
        while i < args.len() {
            if args[i] == "-o" && i + 1 < args.len() {
                out_path = Some(args[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
        }
        let target = out_path.unwrap_or_else(|| {
            std::path::Path::new(input_path)
                .with_extension("nox")
                .to_string_lossy()
                .to_string()
        });
        if target.ends_with(".non") || target.ends_with(".wasm") {
            is_emit_non = true;
        } else {
            is_emit_nox = true;
        }
        let content = fs::read_to_string(input_path).unwrap_or_else(|e| {
            eprintln!("Error reading file '{}': {}", input_path, e);
            std::process::exit(1);
        });
        (content, Some(target))
    } else if legacy_emit_non || legacy_emit_nox {
        eprintln!(
            "  [WARN] '{}' is deprecated; use 'obs build <in.obs> -o <out>' instead.",
            args[1]
        );
        if args.len() < 4 {
            eprintln!("Error: --emit flag requires output file path and code argument.");
            std::process::exit(1);
        }
        let code_or_path = &args[3];
        let content = if std::path::Path::new(code_or_path).exists() {
            fs::read_to_string(code_or_path).unwrap_or_else(|_| code_or_path.clone())
        } else {
            code_or_path.clone()
        };
        (content, Some(args[2].clone()))
    } else if is_run_mode || is_eval_mode {
        if args.len() < 3 {
            eprintln!("Error: flag requires code string argument.");
            std::process::exit(1);
        }
        (args[2].clone(), None)
    } else {
        match fs::read_to_string(&args[1]) {
            Ok(content) => (content, None),
            Err(e) => {
                eprintln!("Error reading file '{}': {}", args[1], e);
                std::process::exit(1);
            }
        }
    };

    if !is_run_mode {
        println!("=== Stage 1: Tokenizing Source ===");
    }
let tokens = match tokenize(&source) {
        Ok(t) => {
            if !allow_legacy {
                for tok in &t {
                    let legacy_kw = match tok.kind {
                        obselete::token::TokenKind::Fn => Some("fn (use '::')"),
                        obselete::token::TokenKind::Ani => Some("ani (use '::')"),
                        obselete::token::TokenKind::Let => Some("let (use ':=' or ':~')"),
                        obselete::token::TokenKind::Arrow => Some("-> (use '=>')"),
                        obselete::token::TokenKind::Linear => Some("linear (use '@Type')"),
                        _ => None,
                    };
                    if let Some(msg) = legacy_kw {
                        eprintln!(
                            "  [FAIL] Deprecated legacy syntax '{}' at line {}:{} (pass --legacy-syntax to allow)",
                            msg, tok.span.line, tok.span.col
                        );
                        std::process::exit(1);
                    }
                }
            }
            if !is_run_mode {
                println!("  [OK] Successfully lexed {} tokens.", t.len());
            }
            t
        }
        Err(err) => {
            eprintln!(
                "  [FAIL] Lexer Error: {:?} at line {}:{} (bytes {}..{})",
                err.kind, err.span.line, err.span.col, err.span.start, err.span.end
            );
            std::process::exit(1);
        }
    };

    if !is_run_mode {
        println!("\n=== Stage 2: Parsing into AST ===");
    }
    let program = match parse(&tokens) {
        Ok(p) => {
            if !is_run_mode {
                println!("  [OK] Successfully parsed {} top-level items.", p.items.len());
            }
            p
        }
        Err(err) => {
            eprintln!(
                "  [FAIL] Parser Error: {} at line {}:{} (bytes {}..{})",
                err.message, err.span.line, err.span.col, err.span.start, err.span.end
            );
            std::process::exit(1);
        }
    };

    if !is_run_mode {
        println!("\n=== Stage 2.5: Anti-Slop AST Density Analysis ===");
    }
    match obselete::slop_filter::analyze_slop(&program, 0.20) {
        Ok(metrics) => {
            if !is_run_mode {
                println!(
                    "  [OK] AST Information Density: {:.2} (Total Nodes: {}, Unique Transitions: {})",
                    metrics.density, metrics.total_nodes, metrics.unique_transitions
                );
            }
        }
        Err(err) => {
            if deny_density {
                eprintln!("  [REJECTED] Anti-Slop Violation: {}", err.message);
                std::process::exit(1);
            } else if !is_run_mode {
                eprintln!(
                    "  [WARN] Low AST Information Density: {} (pass --deny-density to fail)",
                    err.message
                );
            }
        }
    }

    if !is_run_mode {
        println!("\n=== Stage 3: Semantic & Linear Safety Verification ===");
    }
    let typed_program = match check(&program) {
        Ok(tp) => {
            if !is_run_mode && !is_emit_non && !is_emit_nox {
                println!(
                    "  [OK] Successfully verified {} function(s) with full linear memory safety!",
                    tp.functions.len()
                );
                for func in &tp.functions {
                    println!("    * fn {}: return type {:?}", func.name, func.ret_type);
                }
            }
            tp
        }
        Err(err) => {
            eprintln!(
                "  [FAIL] Type/Semantic Error: {:?} at line {}:{} (bytes {}..{})",
                err.kind, err.span.line, err.span.col, err.span.start, err.span.end
            );
            std::process::exit(1);
        }
    };

    if is_emit_non {
        let non_bytes = match obselete::wasm_emitter::emit_wasm(&typed_program) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("  [FAIL] .non (Native Omni-Node) Emission Error: {:?}", e);
                std::process::exit(1);
            }
        };
        let out_path = output_target.expect("target file path");
        fs::write(&out_path, &non_bytes).expect("Failed to write .non output");
        println!("[SUCCESS] Emitted {} bytes of sovereign Native Omni-Node binary to '{}'", non_bytes.len(), out_path);
        return;
    }

    if is_emit_nox {
        let nox_bytes = match obselete::native_emitter::emit_pe_exe(&typed_program) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("  [FAIL] .nox (Native Omnimodal eXecutable) Emission Error: {:?}", e);
                std::process::exit(1);
            }
        };
        let out_path = output_target.expect("target file path");
        fs::write(&out_path, &nox_bytes).expect("Failed to write .nox output");
        println!("[SUCCESS] Emitted {} bytes of sovereign Native Omnimodal eXecutable binary to '{}'", nox_bytes.len(), out_path);
        return;
    }

    if !is_run_mode {
        println!("\n=== Stage 4: Bytecode Compilation ===");
    }
    let bytecode = match compile_to_bytecode(&typed_program) {
        Ok(bc) => {
            if !is_run_mode {
                println!(
                    "  [OK] Compiled {} function(s) with {} constant(s).",
                    bc.functions.len(),
                    bc.constants.len()
                );
            }
            bc
        }
        Err(err) => {
            eprintln!("  [FAIL] Codegen Error: {}", err.message);
            std::process::exit(1);
        }
    };

    if !is_run_mode {
        println!("\n=== Stage 5: VM Execution ===");
    }
    match run_vm(&bytecode) {
        Ok(val) => {
            if is_run_mode {
                println!("{:?}", val);
            } else {
                println!("  [VM Result]: {:?}", val);
                println!("\n[SUCCESS] OBSELETE Stage 0 Compilation & VM Execution Complete!");
            }
        }
        Err(err) => {
            eprintln!("  [VM Runtime Error]: {}", err.message);
            std::process::exit(1);
        }
    }
}
