use crate::diagnostics::{envelope_to_json, Diagnostic, Severity};
use crate::fmt::collect_obs_files;
use crate::json::JsonValue;
use crate::modules::check_project_with_imports;
use crate::types::{SemType, TypedFunction, TypedProgram};
use crate::vm::{compile_to_bytecode_with_entry, run_vm_captured};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct TestCaseResult {
    pub file: String,
    pub name: String,
    pub passed: bool,
    pub duration_ms: u64,
    pub error: Option<String>,
}

impl TestCaseResult {
    pub fn to_json(&self) -> JsonValue {
        let mut obj = BTreeMap::new();
        obj.insert("file".into(), JsonValue::Str(self.file.clone()));
        obj.insert("name".into(), JsonValue::Str(self.name.clone()));
        obj.insert("passed".into(), JsonValue::Bool(self.passed));
        obj.insert("duration_ms".into(), JsonValue::Int(self.duration_ms as i64));
        obj.insert(
            "error".into(),
            match &self.error {
                Some(e) => JsonValue::Str(e.clone()),
                None => JsonValue::Null,
            },
        );
        JsonValue::Object(obj)
    }
}

#[derive(Debug, Clone)]
pub struct TestSuiteReport {
    pub ok: bool,
    pub passed: usize,
    pub failed: usize,
    pub total: usize,
    pub duration_ms: u64,
    pub tests: Vec<TestCaseResult>,
    pub diagnostics: Vec<Diagnostic>,
}

impl TestSuiteReport {
    pub fn to_json(&self) -> JsonValue {
        let mut obj = BTreeMap::new();
        obj.insert("ok".into(), JsonValue::Bool(self.ok));
        obj.insert("passed".into(), JsonValue::Int(self.passed as i64));
        obj.insert("failed".into(), JsonValue::Int(self.failed as i64));
        obj.insert("total".into(), JsonValue::Int(self.total as i64));
        obj.insert("duration_ms".into(), JsonValue::Int(self.duration_ms as i64));
        obj.insert(
            "tests".into(),
            JsonValue::Array(self.tests.iter().map(TestCaseResult::to_json).collect()),
        );
        JsonValue::Object(obj)
    }
}

pub fn run_tests_on_paths(paths: &[PathBuf], allow_legacy: bool) -> TestSuiteReport {
    let suite_start = Instant::now();
    let files = match collect_obs_files(paths) {
        Ok(f) => f,
        Err(msg) => {
            let label = paths
                .first()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| ".".to_string());
            return TestSuiteReport {
                ok: false,
                passed: 0,
                failed: 0,
                total: 0,
                duration_ms: suite_start.elapsed().as_millis() as u64,
                tests: Vec::new(),
                diagnostics: vec![Diagnostic::io_error(&label, msg)],
            };
        }
    };

    let mut report = TestSuiteReport {
        ok: true,
        passed: 0,
        failed: 0,
        total: 0,
        duration_ms: 0,
        tests: Vec::new(),
        diagnostics: Vec::new(),
    };

    for file in files {
        let file_disp = file.to_string_lossy().into_owned();
        let checked = check_project_with_imports(&file, allow_legacy, false);
        let has_errors = checked
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error);
        report.diagnostics.extend(checked.diagnostics.clone());
        if has_errors {
            report.ok = false;
            continue;
        }

        // 1. Explicit `test :: "<name>" { ... }` blocks from root module
        for (idx, t) in checked.typed.tests.iter().enumerate() {
            let entry_name = format!("__obs_test_{}", idx);
            let mut fns = checked.typed.functions.clone();
            fns.push(TypedFunction {
                name: entry_name.clone(),
                params: Vec::new(),
                ret_type: SemType::Unit,
                body: t.body.clone(),
            });
            let prog = TypedProgram {
                functions: fns,
                actors: checked.typed.actors.clone(),
                tests: Vec::new(),
                ..Default::default()
            };
            let t_start = Instant::now();
            let outcome = compile_to_bytecode_with_entry(&prog, Some(&entry_name))
                .map_err(|e| e.message)
                .and_then(|bc| run_vm_captured(&bc).map(|_| ()).map_err(|e| e.message));
            let dur = t_start.elapsed().as_millis() as u64;
            match outcome {
                Ok(()) => {
                    report.passed += 1;
                    report.tests.push(TestCaseResult {
                        file: file_disp.clone(),
                        name: t.name.clone(),
                        passed: true,
                        duration_ms: dur,
                        error: None,
                    });
                }
                Err(err) => {
                    report.failed += 1;
                    report.ok = false;
                    report.tests.push(TestCaseResult {
                        file: file_disp.clone(),
                        name: t.name.clone(),
                        passed: false,
                        duration_ms: dur,
                        error: Some(err),
                    });
                }
            }
        }

        // 2. Root functions named `test` or `test_*` with 0 params
        for func in &checked.typed.functions {
            if !func.name.starts_with("__m")
                && (func.name == "test" || func.name.starts_with("test_"))
                && func.params.is_empty()
            {
                let prog = TypedProgram {
                    functions: checked.typed.functions.clone(),
                    actors: checked.typed.actors.clone(),
                    tests: Vec::new(),
                    ..Default::default()
                };
                let t_start = Instant::now();
                let outcome = compile_to_bytecode_with_entry(&prog, Some(&func.name))
                    .map_err(|e| e.message)
                    .and_then(|bc| run_vm_captured(&bc).map(|_| ()).map_err(|e| e.message));
                let dur = t_start.elapsed().as_millis() as u64;
                match outcome {
                    Ok(()) => {
                        report.passed += 1;
                        report.tests.push(TestCaseResult {
                            file: file_disp.clone(),
                            name: func.name.clone(),
                            passed: true,
                            duration_ms: dur,
                            error: None,
                        });
                    }
                    Err(err) => {
                        report.failed += 1;
                        report.ok = false;
                        report.tests.push(TestCaseResult {
                            file: file_disp.clone(),
                            name: func.name.clone(),
                            passed: false,
                            duration_ms: dur,
                            error: Some(err),
                        });
                    }
                }
            }
        }
    }

    report.total = report.passed + report.failed;
    report.duration_ms = suite_start.elapsed().as_millis() as u64;
    report
}

pub fn run_test_cli(args: &[String], allow_legacy: bool, json: bool) -> i32 {
    let paths: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
    let report = run_tests_on_paths(&paths, allow_legacy);

    if json {
        println!(
            "{}",
            envelope_to_json(
                "test",
                report.ok,
                &report.diagnostics,
                Some(report.to_json()),
            )
            .to_pretty_string()
        );
    } else {
        for d in &report.diagnostics {
            if d.severity == Severity::Error {
                eprintln!("{}", d.render_human(None));
            }
        }
        for tc in &report.tests {
            if tc.passed {
                println!("[PASS] {} :: {} ({}ms)", tc.file, tc.name, tc.duration_ms);
            } else {
                println!(
                    "[FAIL] {} :: {} ({}ms) — {}",
                    tc.file,
                    tc.name,
                    tc.duration_ms,
                    tc.error.as_deref().unwrap_or("failed")
                );
            }
        }
        println!(
            "\ntest result: {}. {} passed; {} failed; {} total ({}ms)",
            if report.ok { "ok" } else { "FAILED" },
            report.passed,
            report.failed,
            report.total,
            report.duration_ms
        );
    }

    if report.ok { 0 } else { 1 }
}
