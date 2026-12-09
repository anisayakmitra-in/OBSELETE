use crate::json::JsonValue;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowStep {
    pub name: String,
    pub entries: HashMap<String, String>,
    pub ordered_entries: Vec<(String, String)>,
    pub line: usize,
}

impl FlowStep {
    pub fn entry(&self, key: &str) -> Option<&str> {
        self.ordered_entries
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn entries_for(&self, key: &str) -> Vec<&str> {
        self.ordered_entries
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowDocument {
    pub name: String,
    pub steps: Vec<FlowStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowError {
    pub message: String,
    pub line: usize,
}

impl FlowError {
    pub fn new(message: impl Into<String>, line: usize) -> Self {
        Self {
            message: message.into(),
            line,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowStepKind {
    Action,
    Build,
    Declarative,
}

impl FlowStepKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            FlowStepKind::Action => "action",
            FlowStepKind::Build => "build",
            FlowStepKind::Declarative => "declarative",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowStepStatus {
    Passed,
    DryRun,
    Declarative,
    Failed,
}

impl FlowStepStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            FlowStepStatus::Passed => "passed",
            FlowStepStatus::DryRun => "dry_run",
            FlowStepStatus::Declarative => "declarative",
            FlowStepStatus::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowStepOutcome {
    pub name: String,
    pub kind: FlowStepKind,
    pub status: FlowStepStatus,
    pub command: Option<String>,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub message: Option<String>,
}

impl FlowStepOutcome {
    pub fn to_json(&self) -> JsonValue {
        let mut obj = BTreeMap::new();
        obj.insert("name".into(), JsonValue::Str(self.name.clone()));
        obj.insert("kind".into(), JsonValue::Str(self.kind.as_str().into()));
        obj.insert("status".into(), JsonValue::Str(self.status.as_str().into()));
        obj.insert(
            "command".into(),
            self.command
                .as_ref()
                .map(|c| JsonValue::Str(c.clone()))
                .unwrap_or(JsonValue::Null),
        );
        obj.insert(
            "exit_code".into(),
            self.exit_code
                .map(|c| JsonValue::Int(c as i64))
                .unwrap_or(JsonValue::Null),
        );
        obj.insert(
            "message".into(),
            self.message
                .as_ref()
                .map(|m| JsonValue::Str(m.clone()))
                .unwrap_or(JsonValue::Null),
        );
        if self.status == FlowStepStatus::Failed {
            obj.insert("stdout".into(), JsonValue::Str(self.stdout.clone()));
            obj.insert("stderr".into(), JsonValue::Str(self.stderr.clone()));
        }
        JsonValue::Object(obj)
    }
}

#[derive(Debug, Clone, Default)]
pub struct FlowRunOptions {
    pub dry_run: bool,
    pub capture_output: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowExecutionReport {
    pub flow_name: String,
    pub ok: bool,
    pub dry_run: bool,
    pub exit_code: i32,
    pub failed_step: Option<String>,
    pub steps: Vec<FlowStepOutcome>,
}

impl FlowExecutionReport {
    pub fn to_json(&self) -> JsonValue {
        let mut obj = BTreeMap::new();
        obj.insert("flow".into(), JsonValue::Str(self.flow_name.clone()));
        obj.insert("ok".into(), JsonValue::Bool(self.ok));
        obj.insert("dry_run".into(), JsonValue::Bool(self.dry_run));
        obj.insert("exit_code".into(), JsonValue::Int(self.exit_code as i64));
        obj.insert(
            "failed_step".into(),
            self.failed_step
                .as_ref()
                .map(|s| JsonValue::Str(s.clone()))
                .unwrap_or(JsonValue::Null),
        );
        obj.insert(
            "steps".into(),
            JsonValue::Array(self.steps.iter().map(FlowStepOutcome::to_json).collect()),
        );
        JsonValue::Object(obj)
    }
}

fn parse_flow_value(raw: &str, line_num: usize) -> Result<String, FlowError> {
    let trimmed = raw.trim();
    if let Some(first) = trimmed.chars().next()
        && (first == '"' || first == '\'')
    {
        let mut out = String::new();
        let mut chars = trimmed.char_indices();
        chars.next(); // consume opening quote

        let mut closed_at = None;
        while let Some((idx, ch)) = chars.next() {
            if ch == first {
                closed_at = Some(idx + ch.len_utf8());
                break;
            }
            if ch == '\\' {
                match chars.next() {
                    Some((_, '\\')) => out.push('\\'),
                    Some((_, '"')) => out.push('"'),
                    Some((_, '\'')) => out.push('\''),
                    Some((_, 'n')) => out.push('\n'),
                    Some((_, 'r')) => out.push('\r'),
                    Some((_, 't')) => out.push('\t'),
                    Some((_, '0')) => out.push('\0'),
                    Some((_, other)) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => {
                        return Err(FlowError::new(
                            "Unterminated escape sequence in flow entry",
                            line_num,
                        ));
                    }
                }
            } else {
                out.push(ch);
            }
        }

        let end_idx = match closed_at {
            Some(i) => i,
            None => {
                return Err(FlowError::new(
                    "Unterminated quoted string in flow entry",
                    line_num,
                ));
            }
        };

        let trailing = trimmed[end_idx..].trim();
        if !trailing.is_empty() && !trailing.starts_with("//") && !trailing.starts_with('#') {
            return Err(FlowError::new(
                "Unexpected trailing characters after quoted string",
                line_num,
            ));
        }
        return Ok(out);
    }

    // Unquoted value: strip optional inline comment preceded by whitespace
    let mut cut = trimmed.len();
    for (idx, _) in trimmed.char_indices() {
        let rest = &trimmed[idx..];
        let prev_is_ws = idx == 0 || trimmed[..idx].chars().next_back().is_some_and(|c| c.is_whitespace());
        if prev_is_ws && (rest.starts_with("//") || rest.starts_with('#')) {
            cut = idx;
            break;
        }
    }
    Ok(trimmed[..cut].trim().to_string())
}

fn strip_structural_comment(s: &str) -> &str {
    for (idx, _) in s.char_indices() {
        let rest = &s[idx..];
        let prev_is_ws =
            idx == 0 || s[..idx].chars().next_back().is_some_and(|c| c.is_whitespace());
        if prev_is_ws && (rest.starts_with("//") || rest.starts_with('#')) {
            return s[..idx].trim_end();
        }
    }
    s
}

fn parse_block_header(
    trimmed: &str,
    keyword: &str,
    line_num: usize,
) -> Result<Option<String>, FlowError> {
    let rest = if trimmed == keyword {
        ""
    } else if let Some(after) = trimmed.strip_prefix(keyword)
        && after.starts_with(|c: char| c.is_whitespace() || c == '{')
    {
        after
    } else {
        return Ok(None);
    };

    let header = strip_structural_comment(rest).trim();
    if header.is_empty() {
        return Err(FlowError::new(
            format!("Expected {} name on line {}", keyword, line_num),
            line_num,
        ));
    }

    let Some(name_part) = header.strip_suffix('{') else {
        return Err(FlowError::new(
            format!("Expected '{{' after {} name on line {}", keyword, line_num),
            line_num,
        ));
    };

    let name = name_part.trim();
    if name.is_empty() {
        return Err(FlowError::new(
            format!("Expected {} name on line {}", keyword, line_num),
            line_num,
        ));
    }
    if name.split_whitespace().count() > 1 || name.contains('{') || name.contains('}') {
        return Err(FlowError::new(
            format!(
                "Invalid {} header on line {}: expected '{} <name> {{'",
                keyword, line_num, keyword
            ),
            line_num,
        ));
    }

    Ok(Some(name.to_string()))
}

pub fn parse_flow(src: &str) -> Result<FlowDocument, FlowError> {
    let src = src.strip_prefix('\u{FEFF}').unwrap_or(src);

    let mut flow_name = String::new();
    let mut flow_line: usize = 0;
    let mut steps = Vec::new();

    let mut current_step: Option<FlowStep> = None;
    let mut in_flow = false;

    for (line_idx, line) in src.lines().enumerate() {
        let line_num = line_idx + 1;
        let trimmed = line.trim();

        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }

        if let Some(ref mut step) = current_step {
            if strip_structural_comment(trimmed) == "}" {
                if let Some(finished) = current_step.take() {
                    steps.push(finished);
                }
                continue;
            }

            if parse_block_header(trimmed, "step", line_num)?.is_some()
                || parse_block_header(trimmed, "flow", line_num)?.is_some()
            {
                return Err(FlowError::new(
                    format!(
                        "Unclosed 'step' block '{}' before line {} (missing '}}')",
                        step.name, line_num
                    ),
                    line_num,
                ));
            }

            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                if key.is_empty()
                    || key
                        .chars()
                        .any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '{' || c == '}')
                {
                    return Err(FlowError::new(
                        format!(
                            "Expected 'key: value' entry inside step '{}' on line {}",
                            step.name, line_num
                        ),
                        line_num,
                    ));
                }
                let val = parse_flow_value(v, line_num)?;
                step.ordered_entries.push((key.to_string(), val.clone()));
                step.entries.insert(key.to_string(), val);
                continue;
            }

            return Err(FlowError::new(
                format!(
                    "Expected 'key: value' entry inside step '{}' on line {}",
                    step.name, line_num
                ),
                line_num,
            ));
        }

        if in_flow {
            if strip_structural_comment(trimmed) == "}" {
                in_flow = false;
                continue;
            }

            if let Some(name) = parse_block_header(trimmed, "step", line_num)? {
                current_step = Some(FlowStep {
                    name,
                    entries: HashMap::new(),
                    ordered_entries: Vec::new(),
                    line: line_num,
                });
                continue;
            }

            if parse_block_header(trimmed, "flow", line_num)?.is_some() {
                return Err(FlowError::new(
                    format!(
                        "Nested 'flow' block is not allowed inside flow '{}' on line {}",
                        flow_name, line_num
                    ),
                    line_num,
                ));
            }

            return Err(FlowError::new(
                format!(
                    "Unexpected line inside flow '{}' outside of a 'step' block on line {}",
                    flow_name, line_num
                ),
                line_num,
            ));
        }

        if strip_structural_comment(trimmed) == "}" {
            return Err(FlowError::new(
                format!("Unexpected '}}' outside of any 'flow' block on line {}", line_num),
                line_num,
            ));
        }

        if let Some(name) = parse_block_header(trimmed, "flow", line_num)? {
            if !flow_name.is_empty() {
                return Err(FlowError::new(
                    format!(
                        "Unexpected second 'flow' definition '{}' on line {}",
                        name, line_num
                    ),
                    line_num,
                ));
            }
            flow_name = name;
            flow_line = line_num;
            in_flow = true;
            continue;
        }

        return Err(FlowError::new(
            format!("Unexpected top-level line outside 'flow' block on line {}", line_num),
            line_num,
        ));
    }

    if let Some(step) = current_step {
        return Err(FlowError::new(
            format!(
                "Unclosed 'step' block '{}' (missing closing '}}') opened on line {}",
                step.name, step.line
            ),
            step.line,
        ));
    }

    if in_flow {
        return Err(FlowError::new(
            format!(
                "Unclosed 'flow' block '{}' (missing closing '}}') opened on line {}",
                flow_name, flow_line
            ),
            flow_line,
        ));
    }

    if flow_name.is_empty() {
        return Err(FlowError::new("No 'flow <name>' definition found", 1));
    }

    Ok(FlowDocument {
        name: flow_name,
        steps,
    })
}

pub fn split_command_line(cmd: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut chars = cmd.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            if in_token {
                args.push(std::mem::take(&mut current));
                in_token = false;
            }
            continue;
        }

        if ch == '"' {
            in_token = true;
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == '"' {
                    closed = true;
                    break;
                }
                if c == '\\' {
                    match chars.peek().copied() {
                        Some('"') => {
                            chars.next();
                            current.push('"');
                        }
                        Some('\\') => {
                            chars.next();
                            current.push('\\');
                        }
                        _ => current.push('\\'),
                    }
                } else {
                    current.push(c);
                }
            }
            if !closed {
                return Err("Unterminated double quote in flow action".to_string());
            }
            continue;
        }

        if ch == '\'' {
            in_token = true;
            let mut closed = false;
            for c in chars.by_ref() {
                if c == '\'' {
                    closed = true;
                    break;
                }
                current.push(c);
            }
            if !closed {
                return Err("Unterminated single quote in flow action".to_string());
            }
            continue;
        }

        in_token = true;
        current.push(ch);
    }

    if in_token {
        args.push(current);
    }

    if args.is_empty() {
        return Err("Empty command in flow action".to_string());
    }
    Ok(args)
}

fn find_sibling_binary(base_name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let file_name = if cfg!(windows) {
        format!("{}.exe", base_name)
    } else {
        base_name.to_string()
    };

    let direct = exe_dir.join(&file_name);
    if direct.is_file() {
        return Some(direct);
    }

    // When invoked from target/<profile>/deps/<test_bin>.exe inside `cargo test`,
    // the compiled `cork.exe` / `obs.exe` binaries sit in the parent directory.
    if let Some(parent) = exe_dir.parent() {
        let up = parent.join(&file_name);
        if up.is_file() {
            return Some(up);
        }
    }

    None
}

pub fn resolve_tool_executable(program: &str) -> PathBuf {
    let lower = program.to_ascii_lowercase();
    if lower == "cork" || lower == "cork.exe" {
        if let Some(path) = find_sibling_binary("cork") {
            return path;
        }
    } else if (lower == "obs" || lower == "obs.exe")
        && let Some(path) = find_sibling_binary("obs")
    {
        return path;
    }
    PathBuf::from(program)
}

pub fn resolve_build_executable() -> PathBuf {
    if let Some(path) = find_sibling_binary("obs") {
        return path;
    }
    if let Some(path) = find_sibling_binary("cork") {
        return path;
    }
    if let Ok(exe) = std::env::current_exe() {
        return exe;
    }
    PathBuf::from("obs")
}

fn run_command(
    program: &Path,
    args: &[String],
    capture_output: bool,
) -> Result<(i32, String, String), String> {
    if capture_output {
        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("Failed to spawn '{}': {}", program.display(), e))?;
        let code = output.status.code().unwrap_or(1);
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        Ok((code, stdout, stderr))
    } else {
        let status = Command::new(program)
            .args(args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .map_err(|e| format!("Failed to spawn '{}': {}", program.display(), e))?;
        let code = status.code().unwrap_or(1);
        Ok((code, String::new(), String::new()))
    }
}

pub fn execute_flow(doc: &FlowDocument, opts: &FlowRunOptions) -> FlowExecutionReport {
    if !opts.capture_output {
        println!(
            "=== Executing Sovereign Flow: '{}' ({} step(s){}) ===",
            doc.name,
            doc.steps.len(),
            if opts.dry_run { ", dry-run" } else { "" }
        );
    }

    let mut outcomes = Vec::with_capacity(doc.steps.len());

    for (i, step) in doc.steps.iter().enumerate() {
        let actions = step.entries_for("action");

        if !actions.is_empty() {
            if !opts.capture_output {
                println!("  [{:02}] Step '{}' [action]:", i + 1, step.name);
            }

            let mut step_stdout = String::new();
            let mut step_stderr = String::new();
            let mut last_cmd = None;
            let mut step_failed: Option<(i32, String)> = None;

            for action_cmd in actions {
                last_cmd = Some(action_cmd.to_string());
                if !opts.capture_output {
                    println!("       > {}", action_cmd);
                }

                let argv = match split_command_line(action_cmd) {
                    Ok(a) => a,
                    Err(e) => {
                        step_failed = Some((1, e));
                        break;
                    }
                };

                if opts.dry_run {
                    continue;
                }

                let exe = resolve_tool_executable(&argv[0]);
                match run_command(&exe, &argv[1..], opts.capture_output) {
                    Ok((code, out, err)) => {
                        step_stdout.push_str(&out);
                        step_stderr.push_str(&err);
                        if code != 0 {
                            step_failed = Some((
                                code,
                                format!("Command '{}' exited with status {}", action_cmd, code),
                            ));
                            break;
                        }
                    }
                    Err(err) => {
                        step_failed = Some((1, err));
                        break;
                    }
                }
            }

            if let Some((code, msg)) = step_failed {
                if !opts.capture_output {
                    eprintln!("  [FAIL] Step '{}' failed: {}", step.name, msg);
                }
                outcomes.push(FlowStepOutcome {
                    name: step.name.clone(),
                    kind: FlowStepKind::Action,
                    status: FlowStepStatus::Failed,
                    command: last_cmd,
                    exit_code: Some(code),
                    stdout: step_stdout,
                    stderr: step_stderr,
                    message: Some(msg),
                });
                return FlowExecutionReport {
                    flow_name: doc.name.clone(),
                    ok: false,
                    dry_run: opts.dry_run,
                    exit_code: if code == 0 { 1 } else { code },
                    failed_step: Some(step.name.clone()),
                    steps: outcomes,
                };
            }

            outcomes.push(FlowStepOutcome {
                name: step.name.clone(),
                kind: FlowStepKind::Action,
                status: if opts.dry_run {
                    FlowStepStatus::DryRun
                } else {
                    FlowStepStatus::Passed
                },
                command: last_cmd,
                exit_code: if opts.dry_run { None } else { Some(0) },
                stdout: step_stdout,
                stderr: step_stderr,
                message: None,
            });
            continue;
        }

        if let (Some(src), Some(target)) = (step.entry("src"), step.entry("target")) {
            let cmd_desc = format!("obs build {} -o {}", src, target);
            if !opts.capture_output {
                println!("  [{:02}] Step '{}' [build]: {}", i + 1, step.name, cmd_desc);
            }

            if opts.dry_run {
                outcomes.push(FlowStepOutcome {
                    name: step.name.clone(),
                    kind: FlowStepKind::Build,
                    status: FlowStepStatus::DryRun,
                    command: Some(cmd_desc),
                    exit_code: None,
                    stdout: String::new(),
                    stderr: String::new(),
                    message: None,
                });
                continue;
            }

            if let Some(parent) = Path::new(target).parent()
                && !parent.as_os_str().is_empty()
                && !parent.exists()
                && let Err(e) = fs::create_dir_all(parent)
            {
                let msg = format!("Failed to create output directory '{}': {}", parent.display(), e);
                if !opts.capture_output {
                    eprintln!("  [FAIL] Step '{}' failed: {}", step.name, msg);
                }
                outcomes.push(FlowStepOutcome {
                    name: step.name.clone(),
                    kind: FlowStepKind::Build,
                    status: FlowStepStatus::Failed,
                    command: Some(cmd_desc),
                    exit_code: Some(1),
                    stdout: String::new(),
                    stderr: String::new(),
                    message: Some(msg),
                });
                return FlowExecutionReport {
                    flow_name: doc.name.clone(),
                    ok: false,
                    dry_run: opts.dry_run,
                    exit_code: 1,
                    failed_step: Some(step.name.clone()),
                    steps: outcomes,
                };
            }

            let exe = resolve_build_executable();
            let args = vec![
                "build".to_string(),
                src.to_string(),
                "-o".to_string(),
                target.to_string(),
            ];
            match run_command(&exe, &args, opts.capture_output) {
                Ok((0, out, err)) => {
                    outcomes.push(FlowStepOutcome {
                        name: step.name.clone(),
                        kind: FlowStepKind::Build,
                        status: FlowStepStatus::Passed,
                        command: Some(cmd_desc),
                        exit_code: Some(0),
                        stdout: out,
                        stderr: err,
                        message: None,
                    });
                }
                Ok((code, out, err)) => {
                    let msg = format!("Build command '{}' exited with status {}", cmd_desc, code);
                    if !opts.capture_output {
                        eprintln!("  [FAIL] Step '{}' failed: {}", step.name, msg);
                    }
                    outcomes.push(FlowStepOutcome {
                        name: step.name.clone(),
                        kind: FlowStepKind::Build,
                        status: FlowStepStatus::Failed,
                        command: Some(cmd_desc),
                        exit_code: Some(code),
                        stdout: out,
                        stderr: err,
                        message: Some(msg),
                    });
                    return FlowExecutionReport {
                        flow_name: doc.name.clone(),
                        ok: false,
                        dry_run: opts.dry_run,
                        exit_code: code,
                        failed_step: Some(step.name.clone()),
                        steps: outcomes,
                    };
                }
                Err(err) => {
                    if !opts.capture_output {
                        eprintln!("  [FAIL] Step '{}' failed: {}", step.name, err);
                    }
                    outcomes.push(FlowStepOutcome {
                        name: step.name.clone(),
                        kind: FlowStepKind::Build,
                        status: FlowStepStatus::Failed,
                        command: Some(cmd_desc),
                        exit_code: Some(1),
                        stdout: String::new(),
                        stderr: String::new(),
                        message: Some(err),
                    });
                    return FlowExecutionReport {
                        flow_name: doc.name.clone(),
                        ok: false,
                        dry_run: opts.dry_run,
                        exit_code: 1,
                        failed_step: Some(step.name.clone()),
                        steps: outcomes,
                    };
                }
            }
            continue;
        }

        // Declarative metadata step (e.g., ci/release.flow)
        if !opts.capture_output {
            println!("  [{:02}] Step '{}' [declarative]:", i + 1, step.name);
            for (k, v) in &step.ordered_entries {
                println!("       * {}: {}", k, v);
            }
        }
        outcomes.push(FlowStepOutcome {
            name: step.name.clone(),
            kind: FlowStepKind::Declarative,
            status: if opts.dry_run {
                FlowStepStatus::DryRun
            } else {
                FlowStepStatus::Declarative
            },
            command: None,
            exit_code: if opts.dry_run { None } else { Some(0) },
            stdout: String::new(),
            stderr: String::new(),
            message: None,
        });
    }

    if !opts.capture_output {
        println!(
            "[SUCCESS] Flow '{}' completed ({} step(s)).",
            doc.name,
            outcomes.len()
        );
    }

    FlowExecutionReport {
        flow_name: doc.name.clone(),
        ok: true,
        dry_run: opts.dry_run,
        exit_code: 0,
        failed_step: None,
        steps: outcomes,
    }
}
