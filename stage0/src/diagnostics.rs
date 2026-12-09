use crate::json::JsonValue;
use crate::lexer::{LexError, LexErrorKind};
use crate::parser::ParseError;
use crate::slop_filter::SlopError;
use crate::token::Span;
use crate::types::{TypeError, TypeErrorKind};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: String,
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub hint: Option<String>,
}

pub fn span_positions(source: Option<&str>, span: Span) -> (usize, usize, usize, usize) {
    let line = span.line.max(1);
    let col = span.col.max(1);
    if let Some(src) = source {
        let start = span.start.min(src.len());
        let end = span.end.min(src.len()).max(start);
        let mut end_line = line;
        let mut end_col = col;
        for ch in src[start..end].chars() {
            if ch == '\n' {
                end_line += 1;
                end_col = 1;
            } else {
                end_col += 1;
            }
        }
        (line, col, end_line, end_col)
    } else {
        (line, col, line, col + span.end.saturating_sub(span.start))
    }
}

impl Diagnostic {
    pub fn new(
        code: impl Into<String>,
        severity: Severity,
        message: impl Into<String>,
        file: impl Into<String>,
        source: Option<&str>,
        span: Span,
        hint: Option<String>,
    ) -> Self {
        let (line, col, end_line, end_col) = span_positions(source, span);
        Self {
            code: code.into(),
            severity,
            message: message.into(),
            file: file.into(),
            line,
            col,
            end_line,
            end_col,
            hint,
        }
    }

    pub fn from_lex_error(file: &str, source: &str, err: &LexError) -> Self {
        let (code, message, hint) = match &err.kind {
            LexErrorKind::UnexpectedChar(c) => (
                "OBS-E0001",
                format!("unexpected character '{}'", c),
                if *c == '~' {
                    Some("use ':~' for mutable binding or '!=' / '!' for negation".to_string())
                } else {
                    None
                },
            ),
            LexErrorKind::UnterminatedString => (
                "OBS-E0002",
                "unterminated string literal".to_string(),
                Some("add a closing '\"' (or '\"\"\"' for raw strings)".to_string()),
            ),
            LexErrorKind::UnterminatedBlockComment => (
                "OBS-E0003",
                "unterminated block comment".to_string(),
                Some("add matching '*/' to close the block comment".to_string()),
            ),
            LexErrorKind::InvalidNumber(s) => (
                "OBS-E0004",
                format!("invalid numeric literal '{}'", s),
                None,
            ),
        };
        Self::new(code, Severity::Error, message, file, Some(source), err.span, hint)
    }

    pub fn from_parse_error(file: &str, source: &str, err: &ParseError) -> Self {
        Self::new(
            "OBS-E0101",
            Severity::Error,
            err.message.clone(),
            file,
            Some(source),
            err.span,
            None,
        )
    }

    pub fn legacy_syntax(file: &str, source: &str, span: Span, msg: &str) -> Self {
        Self::new(
            "OBS-E0102",
            Severity::Error,
            format!("deprecated legacy syntax '{}'", msg),
            file,
            Some(source),
            span,
            Some("pass --legacy-syntax to allow, or use canonical sigil syntax".to_string()),
        )
    }

    pub fn from_type_error(file: &str, source: &str, err: &TypeError) -> Self {
        let (code, message, hint) = match &err.kind {
            TypeErrorKind::UndefinedSymbol(name) => (
                "OBS-E0201",
                format!("undefined symbol '{}'", name),
                Some(format!("declare '{}' with ':=' or ':~', or check spelling", name)),
            ),
            TypeErrorKind::CannotAssignImmutable(name) => (
                "OBS-E0202",
                format!("cannot assign to immutable binding '{}'", name),
                Some(format!("declare '{}' with ':~' instead of ':=' to allow mutation", name)),
            ),
            TypeErrorKind::TypeMismatch { expected, found } => (
                "OBS-E0203",
                format!("type mismatch: expected {:?}, found {:?}", expected, found),
                None,
            ),
            TypeErrorKind::LinearValueNotConsumed(name) => (
                "OBS-E0204",
                format!("Linear value '{}' was not consumed before leaving scope", name),
                Some(format!("consume '{}' exactly once (e.g. '{} >> scrub')", name, name)),
            ),
            TypeErrorKind::LinearValueUsedAfterMove(name) => (
                "OBS-E0205",
                format!("linear value '{}' used after move", name),
                Some("linear values can only be consumed once".to_string()),
            ),
            TypeErrorKind::MissingCapability(cap) => (
                "OBS-E0206",
                format!("operation requires linear capability '@{}'", cap),
                Some(format!("pass '@{}' as an argument or bind it with 'with @{} as cap {{ ... }}'", cap, cap)),
            ),
            TypeErrorKind::InvalidCapabilityType(msg) => (
                "OBS-E0207",
                format!("invalid capability type: {}", msg),
                Some("capabilities must be linear ('@CapType')".to_string()),
            ),
            TypeErrorKind::Custom(msg) => ("OBS-E0208", msg.clone(), None),
        };
        Self::new(code, Severity::Error, message, file, Some(source), err.span, hint)
    }

    pub fn from_slop_error(file: &str, source: &str, err: &SlopError, deny_density: bool) -> Self {
        if deny_density {
            Self::new(
                "OBS-E0301",
                Severity::Error,
                err.message.clone(),
                file,
                Some(source),
                err.span,
                Some("increase substantive operations or remove redundant forwarding".to_string()),
            )
        } else {
            Self::new(
                "OBS-W0001",
                Severity::Warning,
                err.message.clone(),
                file,
                Some(source),
                err.span,
                Some("pass --deny-density to treat low information density as an error".to_string()),
            )
        }
    }

    pub fn io_error(file: &str, msg: impl Into<String>) -> Self {
        Self::new(
            "OBS-E0401",
            Severity::Error,
            msg,
            file,
            None,
            Span::new(0, 0, 1, 1),
            None,
        )
    }

    pub fn codegen_error(file: &str, msg: impl Into<String>) -> Self {
        Self::new(
            "OBS-E0501",
            Severity::Error,
            msg,
            file,
            None,
            Span::new(0, 0, 1, 1),
            None,
        )
    }

    pub fn vm_error(file: &str, msg: impl Into<String>) -> Self {
        Self::new(
            "OBS-E0601",
            Severity::Error,
            msg,
            file,
            None,
            Span::new(0, 0, 1, 1),
            None,
        )
    }

    pub fn flow_error(file: &str, line: usize, msg: impl Into<String>) -> Self {
        let l = line.max(1);
        Self::new(
            "OBS-E0701",
            Severity::Error,
            msg,
            file,
            None,
            Span::new(0, 0, l, 1),
            None,
        )
    }

    pub fn render_human(&self, source: Option<&str>) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "{}[{}]: {}\n",
            self.severity.as_str(),
            self.code,
            self.message
        ));

        let line_str = self.line.to_string();
        let gutter_w = line_str.len();
        out.push_str(&format!(
            "{:w$}--> {}:{}:{}\n",
            "",
            self.file,
            self.line,
            self.col,
            w = gutter_w
        ));

        if let Some(src) = source
            && let Some(raw_line) = src.lines().nth(self.line.saturating_sub(1))
        {
            let display_line = raw_line.replace('\t', "    ");
            let mut visual_prefix = 0usize;
            for ch in raw_line.chars().take(self.col.saturating_sub(1)) {
                visual_prefix += if ch == '\t' { 4 } else { 1 };
            }
            let caret_len = if self.end_line == self.line {
                self.end_col.saturating_sub(self.col).max(1)
            } else {
                raw_line
                    .chars()
                    .count()
                    .saturating_sub(self.col.saturating_sub(1))
                    .max(1)
            };
            let prefix_spaces = " ".repeat(visual_prefix);
            let carets = "^".repeat(caret_len);

            out.push_str(&format!("{:w$} |\n", "", w = gutter_w));
            out.push_str(&format!("{} | {}\n", line_str, display_line));
            out.push_str(&format!("{:w$} | {}{}\n", "", prefix_spaces, carets, w = gutter_w));
        }

        if let Some(h) = &self.hint {
            out.push_str(&format!("{:w$} = hint: {}\n", "", h, w = gutter_w));
        }

        out.trim_end_matches('\n').to_string()
    }

    pub fn to_json(&self) -> JsonValue {
        let mut obj = BTreeMap::new();
        obj.insert("code".into(), JsonValue::Str(self.code.clone()));
        obj.insert(
            "severity".into(),
            JsonValue::Str(self.severity.as_str().into()),
        );
        obj.insert("message".into(), JsonValue::Str(self.message.clone()));
        obj.insert("file".into(), JsonValue::Str(self.file.clone()));
        obj.insert("line".into(), JsonValue::Int(self.line as i64));
        obj.insert("col".into(), JsonValue::Int(self.col as i64));
        obj.insert("end_line".into(), JsonValue::Int(self.end_line as i64));
        obj.insert("end_col".into(), JsonValue::Int(self.end_col as i64));
        obj.insert(
            "hint".into(),
            match &self.hint {
                Some(h) => JsonValue::Str(h.clone()),
                None => JsonValue::Null,
            },
        );
        JsonValue::Object(obj)
    }
}

pub fn envelope_to_json(
    command: &str,
    ok: bool,
    diagnostics: &[Diagnostic],
    result: Option<JsonValue>,
) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert(
        "version".into(),
        JsonValue::Str(env!("CARGO_PKG_VERSION").into()),
    );
    obj.insert("command".into(), JsonValue::Str(command.into()));
    obj.insert("ok".into(), JsonValue::Bool(ok));
    obj.insert(
        "diagnostics".into(),
        JsonValue::Array(diagnostics.iter().map(Diagnostic::to_json).collect()),
    );
    obj.insert("result".into(), result.unwrap_or(JsonValue::Null));
    JsonValue::Object(obj)
}
