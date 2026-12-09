use crate::ast::Program;
use crate::diagnostics::{envelope_to_json, Diagnostic, Severity};
use crate::flow::{execute_flow, parse_flow, FlowRunOptions};
use crate::json::JsonValue;
use crate::token::TokenKind;
use crate::types::TypedProgram;
use crate::{
    check_project_with_imports, check_recovering, check_source_with_imports, compile_to_bytecode,
    parse_recovering, run_vm_with_args, tokenize_all,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Default)]
struct CliOptions {
    deny_density: bool,
    allow_legacy: bool,
    dry_run: bool,
    json: bool,
    check: bool,
    write: bool,
    wasm_abi: crate::wasm_emitter::WasmAbi,
    positional: Vec<String>,
    script_args: Vec<String>,
}

fn parse_wasm_abi(val: &str) -> Result<crate::wasm_emitter::WasmAbi, String> {
    match val {
        "default" => Ok(crate::wasm_emitter::WasmAbi::Default),
        "pandora" => Ok(crate::wasm_emitter::WasmAbi::Pandora),
        other => Err(format!(
            "Unknown wasm ABI '{}' (expected 'default' or 'pandora')",
            other
        )),
    }
}

fn parse_cli_options(raw_args: &[String]) -> Result<CliOptions, String> {
    let mut opts = CliOptions::default();
    let args = if raw_args.len() > 1 {
        &raw_args[1..]
    } else {
        &[]
    };

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "--" => {
                opts.script_args = args[i + 1..].to_vec();
                break;
            }
            "--deny-density" => opts.deny_density = true,
            "--legacy-syntax" => opts.allow_legacy = true,
            "--dry-run" => opts.dry_run = true,
            "--json" => opts.json = true,
            "--check" => opts.check = true,
            "--write" => opts.write = true,
            "--wasm-abi" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "Missing value for '--wasm-abi' (expected 'default' or 'pandora')"
                            .to_string(),
                    );
                }
                opts.wasm_abi = parse_wasm_abi(&args[i])?;
            }
            s if s.starts_with("--wasm-abi=") => {
                let abi_val = &s["--wasm-abi=".len()..];
                opts.wasm_abi = parse_wasm_abi(abi_val)?;
            }
            "--diagnostic-format" => {
                i += 1;
                if i >= args.len() {
                    return Err("Missing value for '--diagnostic-format' (expected 'human' or 'json')".to_string());
                }
                match args[i].as_str() {
                    "json" => opts.json = true,
                    "human" => opts.json = false,
                    other => {
                        return Err(format!(
                            "Unknown diagnostic format '{}' (expected 'human' or 'json')",
                            other
                        ));
                    }
                }
            }
            s if s.starts_with("--diagnostic-format=") => {
                let fmt = &s["--diagnostic-format=".len()..];
                match fmt {
                    "json" => opts.json = true,
                    "human" => opts.json = false,
                    other => {
                        return Err(format!(
                            "Unknown diagnostic format '{}' (expected 'human' or 'json')",
                            other
                        ));
                    }
                }
            }
            "-h" | "--help" | "-v" | "--version" | "--live" | "--flow" | "--run" | "--shade"
            | "--eval" | "--emit-non" | "--emit-wasm" | "--emit-nox" | "--emit-exe" | "-o" => {
                opts.positional.push(arg.clone());
            }
            s if s.starts_with('-') && s.len() > 1 => {
                return Err(format!("Unknown flag '{}'", s));
            }
            _ => opts.positional.push(arg.clone()),
        }
        i += 1;
    }

    Ok(opts)
}

fn raw_args_request_json(raw_args: &[String]) -> bool {
    let args = if raw_args.len() > 1 {
        &raw_args[1..]
    } else {
        &[]
    };
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" | "--diagnostic-format=json" => json = true,
            "--diagnostic-format=human" => json = false,
            "--diagnostic-format" => {
                if let Some(next) = args.get(i + 1) {
                    match next.as_str() {
                        "json" => json = true,
                        "human" => json = false,
                        _ => {}
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    json
}

fn emit_cli_error(command: &str, file: &str, msg: impl Into<String>, json: bool) -> i32 {
    let diag = Diagnostic::io_error(file, msg);
    if json {
        println!(
            "{}",
            envelope_to_json(command, false, &[diag], None).to_pretty_string()
        );
    } else {
        eprintln!("{}", diag.render_human(None));
    }
    1
}

fn collect_frontend_diagnostics(
    file: &str,
    source: &str,
    allow_legacy: bool,
    deny_density: bool,
    run_semantic: bool,
) -> (Program, Option<TypedProgram>, Vec<Diagnostic>) {
    let mut diags = Vec::new();

    let (tokens, lex_errs) = tokenize_all(source);
    for err in &lex_errs {
        diags.push(Diagnostic::from_lex_error(file, source, err));
    }

    if !allow_legacy {
        for (idx, tok) in tokens.iter().enumerate() {
            let legacy_kw = match tok.kind {
                TokenKind::Fn
                    if !matches!(tokens.get(idx + 1).map(|t| &t.kind), Some(TokenKind::LParen)) =>
                {
                    Some("fn (use '::')")
                }
                TokenKind::Ani => Some("ani (use '::')"),
                TokenKind::Let => Some("let (use ':=' or ':~')"),
                TokenKind::Arrow => Some("-> (use '=>')"),
                TokenKind::Linear => Some("linear (use '@Type')"),
                _ => None,
            };
            if let Some(msg) = legacy_kw {
                diags.push(Diagnostic::legacy_syntax(file, source, tok.span, msg));
            }
        }
    }

    let (program, parse_errs) = parse_recovering(&tokens);
    for err in &parse_errs {
        diags.push(Diagnostic::from_parse_error(file, source, err));
    }

    let typed = if run_semantic && lex_errs.is_empty() && parse_errs.is_empty() {
        if let Err(slop_err) = crate::slop_filter::analyze_slop(&program, 0.20) {
            diags.push(Diagnostic::from_slop_error(
                file,
                source,
                &slop_err,
                deny_density,
            ));
        }

        let (typed_prog, type_errs) = check_recovering(&program);
        for err in &type_errs {
            diags.push(Diagnostic::from_type_error(file, source, err));
        }
        Some(typed_prog)
    } else {
        None
    };

    (program, typed, diags)
}

fn print_help(tool_name: &str) {
    let ver = env!("CARGO_PKG_VERSION");
    println!("OBSELETE Toolchain & Runtime ({}) v{}", tool_name, ver);
    println!("  - Phase 1: Lexer & Monotonic Tokenizer");
    println!("  - Phase 2: Pratt Precedence Parser & Error-Recovering AST");
    println!("  - Phase 3: Semantic Analyzer & Linear Type Checker");
    println!("  - Phase 4: Bytecode Compiler & Time-Travel Adjoint VM");
    println!("  - Phase 5: Codegen (.non Native Omni-Node & .nox Native Omnimodal eXecutable)");
    println!("  - Phase 6: Orchestration (.flow Fast Linear Orchestration Waveform)");
    println!("  - Phase 7: Quantum Affine No-Cloning Superposition");
    println!("  - Phase 8: Core Types (quant, strand, tik, sink, single)");
    println!("  - Phase 9: Standard Library Primordials & Structured IDE Diagnostics");
    println!("\nUsage:");
    println!("  cork / obs --version               Print toolchain version ({})", ver);
    println!("  cork / obs --live                  Launch L.I.V.E. (Stateful Time-Travel REPL)");
    println!("  cork / obs --flow <file.flow>      Execute .flow automation pipeline [--dry-run] [--json]");
    println!("  cork / obs check <file.obs>        Typecheck & validate linear safety [--json]");
    println!("  cork / obs ast <file.obs>          Dump parsed AST [--json]");
    println!("  cork / obs symbols <file.obs>      Dump declared symbols [--json]");
    println!("  cork / obs fmt <paths...>          Format .obs source files [--check] [--write] [--json]");
    println!("  cork / obs lint <paths...>         Run static & density lints [--deny-density] [--json]");
    println!("  cork / obs test <paths...>         Run native test :: blocks [--json]");
    println!("  cork / obs lsp                     Start stdio JSON-RPC 2.0 Language Server");
    println!("  cork / obs --run \"<code>\"          Execute code directly in Time-Travel VM [--json]");
    println!("  cork shade \"<code>\"                Execute code in S.H.A.D.E.");
    println!("  obs build <in.obs> -o <out.nox>    Emit native PE32+ (.nox) or Wasm (.non) binary");
    println!("  cork / obs <file.obs>              Compile & execute source file [--json]");
    println!("\nFlags:");
    println!("  --json | --diagnostic-format json  Emit structured JSON diagnostics & results");
    println!("  --deny-density                     Treat low AST information density as an error");
    println!("  --legacy-syntax                    Permit deprecated fn/ani/let/->/linear syntax");
    println!("  --dry-run                          Validate & preview .flow steps without running");
    println!("  --check                            Verify formatting without modifying files (fmt)");
    println!("  --write                            Overwrite files when formatting (fmt)");
    println!("  --wasm-abi <default|pandora>       Select WebAssembly ABI for .non builds");
}

pub fn run_with_tool(tool_name: &str, raw_args: &[String]) -> i32 {
    let opts = match parse_cli_options(raw_args) {
        Ok(o) => o,
        Err(msg) => {
            let json = raw_args_request_json(raw_args);
            return emit_cli_error("cli", "<cli>", msg, json);
        }
    };

    let args = &opts.positional;
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help(tool_name);
        return 0;
    }

    if args[0] == "--version" || args[0] == "-v" {
        println!(
            "OBSELETE Engine v{} ({})",
            env!("CARGO_PKG_VERSION"),
            tool_name
        );
        println!("Zero dependencies | Affine linear memory model | L.I.V.E. runtime");
        return 0;
    }

    if args[0] == "lsp" {
        return crate::lsp::run_lsp_stdio();
    }

    if args[0] == "fmt" {
        return crate::fmt::run_fmt_cli(&args[1..], opts.check, opts.write, opts.json);
    }

    if args[0] == "lint" {
        return crate::slop_filter::run_lint_cli(
            &args[1..],
            opts.allow_legacy,
            opts.deny_density,
            opts.json,
        );
    }

    if args[0] == "test" {
        return crate::test_runner::run_test_cli(&args[1..], opts.allow_legacy, opts.json);
    }

    if args[0] == "--live" || args[0] == "live" {
        crate::live::start_live_cockpit();
        return 0;
    }

    if args[0] == "--flow" {
        if args.len() < 2 {
            return emit_cli_error(
                "flow",
                "<cli>",
                "--flow requires path to .flow file.",
                opts.json,
            );
        }
        let flow_path = &args[1];
        let flow_content = match fs::read_to_string(flow_path) {
            Ok(c) => c,
            Err(e) => {
                return emit_cli_error(
                    "flow",
                    flow_path,
                    format!("Error reading .flow file '{}': {}", flow_path, e),
                    opts.json,
                );
            }
        };

        let doc = match parse_flow(&flow_content) {
            Ok(d) => d,
            Err(err) => {
                let diag = Diagnostic::flow_error(flow_path, err.line, err.message);
                if opts.json {
                    println!(
                        "{}",
                        envelope_to_json("flow", false, &[diag], None).to_pretty_string()
                    );
                } else {
                    eprintln!("{}", diag.render_human(Some(&flow_content)));
                }
                return 1;
            }
        };

        let report = execute_flow(
            &doc,
            &FlowRunOptions {
                dry_run: opts.dry_run,
                capture_output: opts.json,
            },
        );

        if opts.json {
            let mut diags = Vec::new();
            if !report.ok {
                let failed_line = report
                    .steps
                    .len()
                    .checked_sub(1)
                    .and_then(|idx| doc.steps.get(idx))
                    .map(|s| s.line)
                    .or_else(|| {
                        report.failed_step.as_deref().and_then(|name| {
                            doc.steps.iter().find(|s| s.name == name).map(|s| s.line)
                        })
                    })
                    .unwrap_or(1);
                let msg = report
                    .steps
                    .last()
                    .and_then(|s| s.message.clone())
                    .unwrap_or_else(|| "Flow execution failed".to_string());
                diags.push(Diagnostic::flow_error(flow_path, failed_line, msg));
            }
            println!(
                "{}",
                envelope_to_json("flow", report.ok, &diags, Some(report.to_json()))
                    .to_pretty_string()
            );
        }
        return report.exit_code;
    }

    if args[0] == "check" {
        if args.len() < 2 {
            return emit_cli_error(
                "check",
                "<cli>",
                "'check' requires an input .obs file.",
                opts.json,
            );
        }
        let path = &args[1];
        let checked = check_project_with_imports(Path::new(path), opts.allow_legacy, opts.deny_density);
        let ok = !checked
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error);
        if opts.json {
            println!(
                "{}",
                envelope_to_json("check", ok, &checked.diagnostics, None).to_pretty_string()
            );
        } else {
            for d in &checked.diagnostics {
                let src = checked.graph.source_for_file(&d.file);
                eprintln!("{}", d.render_human(src));
            }
            if ok {
                println!(
                    "[OK] Checked '{}' ({} function(s), 0 errors)",
                    path,
                    checked.typed.functions.len()
                );
            }
        }
        return if ok { 0 } else { 1 };
    }

    if args[0] == "ast" {
        if args.len() < 2 {
            return emit_cli_error(
                "ast",
                "<cli>",
                "'ast' requires an input .obs file.",
                opts.json,
            );
        }
        let path = &args[1];
        let source = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                return emit_cli_error(
                    "ast",
                    path,
                    format!("Error reading file '{}': {}", path, e),
                    opts.json,
                );
            }
        };

        let (program, _typed, diags) = collect_frontend_diagnostics(
            path,
            &source,
            opts.allow_legacy,
            opts.deny_density,
            false,
        );
        let ok = !diags.iter().any(|d| d.severity == Severity::Error);
        let ast_json = crate::ast::program_to_json(&program, path, &source);
        if opts.json {
            println!(
                "{}",
                envelope_to_json("ast", ok, &diags, Some(ast_json)).to_pretty_string()
            );
        } else {
            for d in &diags {
                eprintln!("{}", d.render_human(Some(&source)));
            }
            println!("{:#?}", program);
        }
        return if ok { 0 } else { 1 };
    }

    if args[0] == "symbols" {
        if args.len() < 2 {
            return emit_cli_error(
                "symbols",
                "<cli>",
                "'symbols' requires an input .obs file.",
                opts.json,
            );
        }
        let path = &args[1];
        let checked = check_project_with_imports(Path::new(path), opts.allow_legacy, opts.deny_density);
        let ok = !checked
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error);
        let syms = if let Some(root_mod) = checked.graph.modules.last() {
            crate::semantic::collect_symbols(&root_mod.program, &root_mod.source)
        } else {
            Vec::new()
        };
        let syms_json = crate::semantic::symbols_to_json(&syms, path);
        if opts.json {
            println!(
                "{}",
                envelope_to_json("symbols", ok, &checked.diagnostics, Some(syms_json))
                    .to_pretty_string()
            );
        } else {
            for d in &checked.diagnostics {
                let src = checked.graph.source_for_file(&d.file);
                eprintln!("{}", d.render_human(src));
            }
            for s in &syms {
                println!(
                    "{:<11} {:<20} {:<16} {}:{}",
                    s.kind, s.name, s.ty, s.line, s.col
                );
            }
        }
        return if ok { 0 } else { 1 };
    }

    let is_build_cmd = args[0] == "build";
    let legacy_emit_non = args[0] == "--emit-non" || args[0] == "--emit-wasm";
    let legacy_emit_nox = args[0] == "--emit-nox" || args[0] == "--emit-exe";
    let is_run_mode = args[0] == "--run";
    let is_eval_mode = args[0] == "--shade" || args[0] == "shade" || args[0] == "--eval";

    let mut is_emit_non = legacy_emit_non;
    let mut is_emit_nox = legacy_emit_nox;
    let cmd_name = if is_build_cmd || legacy_emit_non || legacy_emit_nox {
        "build"
    } else {
        "run"
    };

    let (source_label, source, output_target, is_inline) = if is_build_cmd {
        if args.len() < 2 {
            return emit_cli_error(
                cmd_name,
                "<cli>",
                "'build' requires an input .obs file (usage: obs build <in.obs> -o <out.nox|out.non>).",
                opts.json,
            );
        }
        let input_path = &args[1];
        let mut out_path: Option<String> = None;
        let mut i = 2;
        while i < args.len() {
            if args[i] == "-o" && i + 1 < args.len() {
                out_path = Some(args[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
        }
        let target = out_path.unwrap_or_else(|| {
            Path::new(input_path)
                .with_extension("nox")
                .to_string_lossy()
                .to_string()
        });
        if target.ends_with(".non") || target.ends_with(".wasm") {
            is_emit_non = true;
        } else {
            is_emit_nox = true;
        }
        let content = match fs::read_to_string(input_path) {
            Ok(c) => c,
            Err(e) => {
                return emit_cli_error(
                    cmd_name,
                    input_path,
                    format!("Error reading file '{}': {}", input_path, e),
                    opts.json,
                );
            }
        };
        (input_path.clone(), content, Some(target), false)
    } else if legacy_emit_non || legacy_emit_nox {
        if !opts.json {
            eprintln!(
                "  [WARN] '{}' is deprecated; use 'obs build <in.obs> -o <out>' instead.",
                args[0]
            );
        }
        if args.len() < 3 {
            return emit_cli_error(
                cmd_name,
                "<cli>",
                "--emit flag requires output file path and code argument.",
                opts.json,
            );
        }
        let code_or_path = &args[2];
        if Path::new(code_or_path).exists() {
            let content = fs::read_to_string(code_or_path).unwrap_or_else(|_| code_or_path.clone());
            (code_or_path.clone(), content, Some(args[1].clone()), false)
        } else {
            ("<inline>".to_string(), code_or_path.clone(), Some(args[1].clone()), true)
        }
    } else if is_run_mode || is_eval_mode {
        if args.len() < 2 {
            return emit_cli_error(
                cmd_name,
                "<inline>",
                "flag requires code string argument.",
                opts.json,
            );
        }
        if (args[0] == "shade" || args[0] == "--shade") && Path::new(&args[1]).is_file() {
            let path = &args[1];
            match fs::read_to_string(path) {
                Ok(content) => (path.clone(), content, None, false),
                Err(e) => {
                    return emit_cli_error(
                        cmd_name,
                        path,
                        format!("Error reading file '{}': {}", path, e),
                        opts.json,
                    );
                }
            }
        } else {
            ("<inline>".to_string(), args[1].clone(), None, true)
        }
    } else {
        let path = &args[0];
        match fs::read_to_string(path) {
            Ok(content) => (path.clone(), content, None, false),
            Err(e) => {
                return emit_cli_error(
                    cmd_name,
                    path,
                    format!("Error reading file '{}': {}", path, e),
                    opts.json,
                );
            }
        }
    };

    let quiet = is_run_mode || opts.json;
    if !quiet {
        println!("=== Stage 1: Tokenizing Source ===");
    }

    let checked = if is_inline {
        check_source_with_imports(
            &source_label,
            None,
            &source,
            opts.allow_legacy,
            opts.deny_density,
        )
    } else {
        check_project_with_imports(Path::new(&source_label), opts.allow_legacy, opts.deny_density)
    };
    let mut diags = checked.diagnostics;

    let has_errors = diags.iter().any(|d| d.severity == Severity::Error);
    if has_errors {
        if opts.json {
            println!(
                "{}",
                envelope_to_json(cmd_name, false, &diags, None).to_pretty_string()
            );
        } else {
            for d in &diags {
                let src = checked.graph.source_for_file(&d.file).or(Some(source.as_str()));
                eprintln!("{}", d.render_human(src));
            }
        }
        return 1;
    }

    let root_items_len = checked
        .graph
        .modules
        .last()
        .map(|m| m.program.items.len())
        .unwrap_or(0);
    if !quiet {
        println!(
            "  [OK] Successfully parsed {} top-level items.",
            root_items_len
        );
        for d in &diags {
            if d.severity == Severity::Warning {
                let src = checked.graph.source_for_file(&d.file).or(Some(source.as_str()));
                eprintln!("{}", d.render_human(src));
            }
        }
    }

    let typed_program = checked.typed;
    if !quiet && !is_emit_non && !is_emit_nox {
        println!(
            "  [OK] Successfully verified {} function(s) with full linear memory safety!",
            typed_program.functions.len()
        );
        for func in &typed_program.functions {
            println!("    * fn {}: return type {:?}", func.name, func.ret_type);
        }
    }

    if is_emit_non {
        let non_bytes = match crate::wasm_emitter::emit_wasm_with_abi(&typed_program, opts.wasm_abi) {
            Ok(bytes) => bytes,
            Err(e) => {
                diags.push(Diagnostic::codegen_error(
                    &source_label,
                    format!(".non (Native Omni-Node) Emission Error: {:?}", e),
                ));
                if opts.json {
                    println!(
                        "{}",
                        envelope_to_json("build", false, &diags, None).to_pretty_string()
                    );
                } else {
                    eprintln!("  [FAIL] .non (Native Omni-Node) Emission Error: {:?}", e);
                }
                return 1;
            }
        };
        let out_path = output_target.expect("target file path");
        if let Err(e) = fs::write(&out_path, &non_bytes) {
            return emit_cli_error(
                "build",
                &out_path,
                format!("Failed to write .non output: {}", e),
                opts.json,
            );
        }
        if opts.json {
            let mut res = BTreeMap::new();
            res.insert("output".into(), JsonValue::Str(out_path));
            res.insert("bytes".into(), JsonValue::Int(non_bytes.len() as i64));
            println!(
                "{}",
                envelope_to_json("build", true, &diags, Some(JsonValue::Object(res)))
                    .to_pretty_string()
            );
        } else {
            println!(
                "[SUCCESS] Emitted {} bytes of sovereign Native Omni-Node binary to '{}'",
                non_bytes.len(),
                out_path
            );
        }
        return 0;
    }

    if is_emit_nox {
        let nox_bytes = match crate::native_emitter::emit_pe_exe(&typed_program) {
            Ok(bytes) => bytes,
            Err(e) => {
                diags.push(Diagnostic::codegen_error(
                    &source_label,
                    format!(".nox (Native Omnimodal eXecutable) Emission Error: {:?}", e),
                ));
                if opts.json {
                    println!(
                        "{}",
                        envelope_to_json("build", false, &diags, None).to_pretty_string()
                    );
                } else {
                    eprintln!(
                        "  [FAIL] .nox (Native Omnimodal eXecutable) Emission Error: {:?}",
                        e
                    );
                }
                return 1;
            }
        };
        let out_path = output_target.expect("target file path");
        if let Err(e) = fs::write(&out_path, &nox_bytes) {
            return emit_cli_error(
                "build",
                &out_path,
                format!("Failed to write .nox output: {}", e),
                opts.json,
            );
        }
        if opts.json {
            let mut res = BTreeMap::new();
            res.insert("output".into(), JsonValue::Str(out_path));
            res.insert("bytes".into(), JsonValue::Int(nox_bytes.len() as i64));
            println!(
                "{}",
                envelope_to_json("build", true, &diags, Some(JsonValue::Object(res)))
                    .to_pretty_string()
            );
        } else {
            println!(
                "[SUCCESS] Emitted {} bytes of sovereign Native Omnimodal eXecutable binary to '{}'",
                nox_bytes.len(),
                out_path
            );
        }
        return 0;
    }

    if !quiet {
        println!("\n=== Stage 4: Bytecode Compilation ===");
    }
    let bytecode = match compile_to_bytecode(&typed_program) {
        Ok(bc) => {
            if !quiet {
                println!(
                    "  [OK] Compiled {} function(s) with {} constant(s).",
                    bc.functions.len(),
                    bc.constants.len()
                );
            }
            bc
        }
        Err(err) => {
            diags.push(Diagnostic::codegen_error(&source_label, err.message.clone()));
            if opts.json {
                println!(
                    "{}",
                    envelope_to_json("run", false, &diags, None).to_pretty_string()
                );
            } else {
                eprintln!("  [FAIL] Codegen Error: {}", err.message);
            }
            return 1;
        }
    };

    if !quiet {
        println!("\n=== Stage 5: VM Execution ===");
    }
    match run_vm_with_args(&bytecode, &opts.script_args) {
        Ok(val) => {
            if opts.json {
                let mut res = BTreeMap::new();
                res.insert("value".into(), JsonValue::Str(format!("{:?}", val)));
                println!(
                    "{}",
                    envelope_to_json("run", true, &diags, Some(JsonValue::Object(res)))
                        .to_pretty_string()
                );
            } else if is_run_mode {
                println!("{:?}", val);
            } else {
                println!("  [VM Result]: {:?}", val);
                println!("\n[SUCCESS] OBSELETE Stage 0 Compilation & VM Execution Complete!");
            }
            0
        }
        Err(err) => {
            diags.push(Diagnostic::vm_error(&source_label, err.message.clone()));
            if opts.json {
                println!(
                    "{}",
                    envelope_to_json("run", false, &diags, None).to_pretty_string()
                );
            } else {
                eprintln!("  [VM Runtime Error]: {}", err.message);
            }
            1
        }
    }
}
