use std::collections::BTreeMap;
use std::fmt;

const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
    pub offset: usize,
    pub line: usize,
    pub col: usize,
}

impl JsonError {
    pub fn new(message: impl Into<String>, offset: usize, line: usize, col: usize) -> Self {
        Self {
            message: message.into(),
            offset,
            line,
            col,
        }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "JSON error at {}:{} (byte {}): {}", self.line, self.col, self.offset, self.message)
    }
}

impl std::error::Error for JsonError {}

impl JsonValue {
    pub fn parse(input: &str) -> Result<JsonValue, JsonError> {
        parse(input)
    }

    pub fn is_null(&self) -> bool {
        matches!(self, JsonValue::Null)
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonValue::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Float(f) => Some(*f),
            JsonValue::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            JsonValue::Object(obj) => Some(obj),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(obj) => obj.get(key),
            _ => None,
        }
    }

    pub fn to_compact_string(&self) -> String {
        let mut out = String::new();
        write_compact(self, &mut out);
        out
    }

    pub fn to_pretty_string(&self) -> String {
        let mut out = String::new();
        write_pretty(self, &mut out, 0);
        out
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_compact_string())
    }
}

impl From<bool> for JsonValue {
    fn from(v: bool) -> Self {
        JsonValue::Bool(v)
    }
}

impl From<i64> for JsonValue {
    fn from(v: i64) -> Self {
        JsonValue::Int(v)
    }
}

impl From<i32> for JsonValue {
    fn from(v: i32) -> Self {
        JsonValue::Int(v as i64)
    }
}

impl From<usize> for JsonValue {
    fn from(v: usize) -> Self {
        JsonValue::Int(v as i64)
    }
}

impl From<f64> for JsonValue {
    fn from(v: f64) -> Self {
        if v.is_finite() {
            JsonValue::Float(v)
        } else {
            JsonValue::Null
        }
    }
}

impl From<&str> for JsonValue {
    fn from(v: &str) -> Self {
        JsonValue::Str(v.to_string())
    }
}

impl From<String> for JsonValue {
    fn from(v: String) -> Self {
        JsonValue::Str(v)
    }
}

impl From<Vec<JsonValue>> for JsonValue {
    fn from(v: Vec<JsonValue>) -> Self {
        JsonValue::Array(v)
    }
}

impl From<BTreeMap<String, JsonValue>> for JsonValue {
    fn from(v: BTreeMap<String, JsonValue>) -> Self {
        JsonValue::Object(v)
    }
}

impl<T: Into<JsonValue>> From<Option<T>> for JsonValue {
    fn from(v: Option<T>) -> Self {
        match v {
            Some(inner) => inner.into(),
            None => JsonValue::Null,
        }
    }
}

pub fn parse(input: &str) -> Result<JsonValue, JsonError> {
    let mut parser = JsonParser::new(input);
    parser.skip_ws();
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        return Err(parser.err("unexpected trailing characters"));
    }
    Ok(val)
}

pub fn parse_json(input: &str) -> Result<JsonValue, JsonError> {
    parse(input)
}

pub fn escape_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_compact(val: &JsonValue, out: &mut String) {
    match val {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Int(i) => {
            use std::fmt::Write;
            let _ = write!(out, "{}", i);
        }
        JsonValue::Float(f) => {
            if f.is_finite() {
                use std::fmt::Write;
                let _ = write!(out, "{}", f);
            } else {
                out.push_str("null");
            }
        }
        JsonValue::Str(s) => escape_str(out, s),
        JsonValue::Array(arr) => {
            out.push('[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_compact(item, out);
            }
            out.push(']');
        }
        JsonValue::Object(obj) => {
            out.push('{');
            for (i, (k, v)) in obj.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                escape_str(out, k);
                out.push(':');
                write_compact(v, out);
            }
            out.push('}');
        }
    }
}

fn write_pretty(val: &JsonValue, out: &mut String, indent: usize) {
    match val {
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            let child_indent = indent + 1;
            for (i, item) in arr.iter().enumerate() {
                for _ in 0..(child_indent * 2) {
                    out.push(' ');
                }
                write_pretty(item, out, child_indent);
                if i + 1 < arr.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..(indent * 2) {
                out.push(' ');
            }
            out.push(']');
        }
        JsonValue::Object(obj) => {
            if obj.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let child_indent = indent + 1;
            let len = obj.len();
            for (i, (k, v)) in obj.iter().enumerate() {
                for _ in 0..(child_indent * 2) {
                    out.push(' ');
                }
                escape_str(out, k);
                out.push_str(": ");
                write_pretty(v, out, child_indent);
                if i + 1 < len {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..(indent * 2) {
                out.push(' ');
            }
            out.push('}');
        }
        _ => write_compact(val, out),
    }
}

struct JsonParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
            depth: 0,
        }
    }

    fn err(&self, msg: impl Into<String>) -> JsonError {
        JsonError::new(msg, self.pos, self.line, self.col)
    }

    fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn advance_ascii(&mut self) -> Option<u8> {
        let b = self.peek_byte()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek_byte() {
            match b {
                b' ' | b'\t' | b'\n' | b'\r' => {
                    self.advance_ascii();
                }
                _ => break,
            }
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue, JsonError> {
        self.skip_ws();
        let b = match self.peek_byte() {
            Some(b) => b,
            None => return Err(self.err("unexpected end of JSON input")),
        };

        match b {
            b'n' => self.parse_null(),
            b't' => self.parse_bool(true),
            b'f' => self.parse_bool(false),
            b'"' => self.parse_string().map(JsonValue::Str),
            b'[' => self.parse_array(),
            b'{' => self.parse_object(),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(self.err(format!("unexpected character '{}'", b as char))),
        }
    }

    fn expect_literal(&mut self, lit: &[u8]) -> Result<(), JsonError> {
        for &expected in lit {
            match self.advance_ascii() {
                Some(b) if b == expected => {}
                _ => return Err(self.err(format!("expected literal '{}'", String::from_utf8_lossy(lit)))),
            }
        }
        Ok(())
    }

    fn parse_null(&mut self) -> Result<JsonValue, JsonError> {
        self.expect_literal(b"null")?;
        Ok(JsonValue::Null)
    }

    fn parse_bool(&mut self, expected: bool) -> Result<JsonValue, JsonError> {
        if expected {
            self.expect_literal(b"true")?;
            Ok(JsonValue::Bool(true))
        } else {
            self.expect_literal(b"false")?;
            Ok(JsonValue::Bool(false))
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        let mut val: u16 = 0;
        for _ in 0..4 {
            let b = self
                .advance_ascii()
                .ok_or_else(|| self.err("unterminated \\uXXXX escape"))?;
            let digit = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(self.err("invalid hex digit in \\uXXXX escape")),
            };
            val = (val << 4) | digit;
        }
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        match self.advance_ascii() {
            Some(b'"') => {}
            _ => return Err(self.err("expected '\"'")),
        }

        let mut out = String::new();
        loop {
            let b = match self.peek_byte() {
                Some(b) => b,
                None => return Err(self.err("unterminated JSON string")),
            };

            if b == b'"' {
                self.advance_ascii();
                return Ok(out);
            }

            if b == b'\\' {
                self.advance_ascii();
                let esc = self
                    .advance_ascii()
                    .ok_or_else(|| self.err("unterminated escape sequence"))?;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0C'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.advance_ascii() != Some(b'\\') || self.advance_ascii() != Some(b'u') {
                                return Err(self.err("unpaired high surrogate in \\uXXXX escape"));
                            }
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(self.err("invalid low surrogate in \\uXXXX escape"));
                            }
                            let cp = 0x10000 + ((((code as u32) - 0xD800) << 10) | ((low as u32) - 0xDC00));
                            let ch = char::from_u32(cp)
                                .ok_or_else(|| self.err("invalid unicode scalar from surrogate pair"))?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err(self.err("unexpected unpaired low surrogate in \\uXXXX escape"));
                        } else {
                            let ch = char::from_u32(code as u32)
                                .ok_or_else(|| self.err("invalid unicode scalar"))?;
                            out.push(ch);
                        }
                    }
                    _ => return Err(self.err(format!("invalid escape '\\{}'", esc as char))),
                }
                continue;
            }

            if b < 0x20 {
                return Err(self.err("unescaped control character in JSON string"));
            }

            if b < 0x80 {
                self.advance_ascii();
                out.push(b as char);
            } else {
                let ch = self.input[self.pos..]
                    .chars()
                    .next()
                    .ok_or_else(|| self.err("invalid UTF-8 in JSON string"))?;
                self.pos += ch.len_utf8();
                self.col += 1;
                out.push(ch);
            }
        }
    }

    fn parse_number(&mut self) -> Result<JsonValue, JsonError> {
        let start = self.pos;
        let mut is_float = false;

        if self.peek_byte() == Some(b'-') {
            self.advance_ascii();
        }

        match self.peek_byte() {
            Some(b'0') => {
                self.advance_ascii();
                if matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                    return Err(self.err("leading zeros are not allowed in JSON numbers"));
                }
            }
            Some(b'1'..=b'9') => {
                self.advance_ascii();
                while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                    self.advance_ascii();
                }
            }
            _ => return Err(self.err("invalid JSON number")),
        }

        if self.peek_byte() == Some(b'.') {
            is_float = true;
            self.advance_ascii();
            if !matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digits after decimal point"));
            }
            while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                self.advance_ascii();
            }
        }

        if matches!(self.peek_byte(), Some(b'e' | b'E')) {
            is_float = true;
            self.advance_ascii();
            if matches!(self.peek_byte(), Some(b'+' | b'-')) {
                self.advance_ascii();
            }
            if !matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digits in exponent"));
            }
            while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                self.advance_ascii();
            }
        }

        let slice = &self.input[start..self.pos];
        if !is_float && let Ok(i) = slice.parse::<i64>() {
            return Ok(JsonValue::Int(i));
        }
        let f = slice
            .parse::<f64>()
            .map_err(|_| self.err("invalid floating-point number"))?;
        if !f.is_finite() {
            return Err(self.err("non-finite floating-point number"));
        }
        Ok(JsonValue::Float(f))
    }

    fn parse_array(&mut self) -> Result<JsonValue, JsonError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.err("maximum JSON nesting depth exceeded"));
        }

        self.advance_ascii(); // '['
        self.skip_ws();
        let mut arr = Vec::new();

        if self.peek_byte() == Some(b']') {
            self.advance_ascii();
            self.depth -= 1;
            return Ok(JsonValue::Array(arr));
        }

        loop {
            let val = self.parse_value()?;
            arr.push(val);
            self.skip_ws();
            match self.peek_byte() {
                Some(b',') => {
                    self.advance_ascii();
                    self.skip_ws();
                    if self.peek_byte() == Some(b']') {
                        return Err(self.err("trailing comma in JSON array"));
                    }
                }
                Some(b']') => {
                    self.advance_ascii();
                    break;
                }
                _ => return Err(self.err("expected ',' or ']' in JSON array")),
            }
        }

        self.depth -= 1;
        Ok(JsonValue::Array(arr))
    }

    fn parse_object(&mut self) -> Result<JsonValue, JsonError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.err("maximum JSON nesting depth exceeded"));
        }

        self.advance_ascii(); // '{'
        self.skip_ws();
        let mut obj = BTreeMap::new();

        if self.peek_byte() == Some(b'}') {
            self.advance_ascii();
            self.depth -= 1;
            return Ok(JsonValue::Object(obj));
        }

        loop {
            self.skip_ws();
            if self.peek_byte() != Some(b'"') {
                return Err(self.err("expected string key in JSON object"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.advance_ascii() != Some(b':') {
                return Err(self.err("expected ':' after object key"));
            }
            let val = self.parse_value()?;
            obj.insert(key, val);
            self.skip_ws();
            match self.peek_byte() {
                Some(b',') => {
                    self.advance_ascii();
                    self.skip_ws();
                    if self.peek_byte() == Some(b'}') {
                        return Err(self.err("trailing comma in JSON object"));
                    }
                }
                Some(b'}') => {
                    self.advance_ascii();
                    break;
                }
                _ => return Err(self.err("expected ',' or '}' in JSON object")),
            }
        }

        self.depth -= 1;
        Ok(JsonValue::Object(obj))
    }
}
