use crate::token::{Span, Token, TokenKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub kind: LexErrorKind,
    pub span: Span,
}

impl LexError {
    pub fn new(kind: LexErrorKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LexErrorKind {
    UnexpectedChar(char),
    UnterminatedString,
    UnterminatedBlockComment,
    InvalidNumber(String),
}

pub struct Lexer<'a> {
    source: &'a str,
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    byte_offset: usize,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut chars = source.char_indices().peekable();
        let mut byte_offset = 0;
        if let Some(&(_, '\u{FEFF}')) = chars.peek() {
            chars.next();
            byte_offset = '\u{FEFF}'.len_utf8();
        }
        Self {
            source,
            chars,
            byte_offset,
            line: 1,
            col: 1,
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.chars.peek().map(|&(_, ch)| ch)
    }

    fn advance(&mut self) -> Option<char> {
        if let Some((idx, ch)) = self.chars.next() {
            self.byte_offset = idx + ch.len_utf8();
            if ch == '\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
            Some(ch)
        } else {
            self.byte_offset = self.source.len();
            None
        }
    }

    fn current_offset(&mut self) -> usize {
        self.chars.peek().map(|&(idx, _)| idx).unwrap_or(self.source.len())
    }

    fn skip_whitespace_and_comments(&mut self) -> Result<(), LexError> {
        loop {
            while let Some(ch) = self.peek() {
                if ch.is_whitespace() {
                    self.advance();
                } else {
                    break;
                }
            }

            let offset = self.current_offset();
            let remaining = &self.source[offset..];
            if remaining.starts_with("//") && (!remaining.starts_with("///") || remaining.starts_with("////")) {
                self.advance();
                self.advance();
                while let Some(ch) = self.peek() {
                    if ch == '\n' {
                        self.advance();
                        break;
                    }
                    self.advance();
                }
            } else if remaining.starts_with("/*") {
                let start_byte = offset;
                let start_line = self.line;
                let start_col = self.col;

                self.advance();
                self.advance();
                let mut depth = 1usize;

                while depth > 0 {
                    match self.peek() {
                        None => {
                            return Err(LexError::new(
                                LexErrorKind::UnterminatedBlockComment,
                                Span::new(start_byte, self.byte_offset, start_line, start_col),
                            ));
                        }
                        Some('/') => {
                            self.advance();
                            if self.peek() == Some('*') {
                                self.advance();
                                depth += 1;
                            }
                        }
                        Some('*') => {
                            self.advance();
                            if self.peek() == Some('/') {
                                self.advance();
                                depth -= 1;
                            }
                        }
                        Some(_) => {
                            self.advance();
                        }
                    }
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    fn scan_ident_or_keyword(&mut self, start_byte: usize, start_line: usize, start_col: usize) -> Token {
        let mut text = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_alphanumeric() || ch == '_' {
                text.push(ch);
                self.advance();
            } else {
                break;
            }
        }

        let kind = match text.as_str() {
            "ani" => TokenKind::Ani,
            "fn" => TokenKind::Fn,
            "let" => TokenKind::Let,
            "mut" => TokenKind::Mut,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "match" => TokenKind::Match,
            "out" | "emit" | "yield" | "return" => TokenKind::Return,
            "spin" | "loop" | "while" => TokenKind::While,
            "scan" | "each" | "for" => TokenKind::For,
            "over" | "thru" | "in" => TokenKind::In,
            "axiom" | "spec" | "type" => TokenKind::Type,
            "form" | "shape" | "struct" => TokenKind::Struct,
            "prism" | "phase" | "enum" => TokenKind::Enum,
            "canon" | "prime" | "iron" | "const" => TokenKind::Const,
            "tik" | "true" => TokenKind::True,
            "bhool" | "false" => TokenKind::False,
            "actor" => TokenKind::Actor,
            "spawn" => TokenKind::Spawn,
            "send" => TokenKind::Send,
            "msg" => TokenKind::Msg,
            "region" => TokenKind::Region,
            "comptime" => TokenKind::Comptime,
            "linear" => TokenKind::Linear,
            "asm" => TokenKind::Asm,
            "with" => TokenKind::With,
            "as" => TokenKind::As,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "impl" => TokenKind::Impl,
            "use" | "import" => TokenKind::Use,
            _ => TokenKind::Ident(text),
        };

        Token::new(kind, Span::new(start_byte, self.byte_offset, start_line, start_col))
    }

    fn scan_number(&mut self, start_byte: usize, start_line: usize, start_col: usize) -> Result<Token, LexError> {
        let mut raw = String::new();
        let mut is_float = false;

        let first = self.advance().unwrap();
        raw.push(first);

        if first == '0'
            && let Some(&(_, next_c)) = self.chars.peek()
            && (next_c == 'x' || next_c == 'X' || next_c == 'b' || next_c == 'B' || next_c == 'o' || next_c == 'O')
        {
            let prefix = self.advance().unwrap();
            raw.push(prefix);

            while let Some(ch) = self.peek() {
                let valid_digit = match prefix {
                    'x' | 'X' => ch.is_ascii_hexdigit() || ch == '_',
                    'b' | 'B' => matches!(ch, '0' | '1' | '_'),
                    'o' | 'O' => matches!(ch, '0'..='7' | '_'),
                    _ => false,
                };
                if valid_digit {
                    raw.push(ch);
                    self.advance();
                } else {
                    break;
                }
            }

            let suffix = self.scan_number_suffix();
            return Ok(Token::new(
                TokenKind::Int { raw, suffix },
                Span::new(start_byte, self.byte_offset, start_line, start_col),
            ));
        }

        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || ch == '_' {
                raw.push(ch);
                self.advance();
            } else {
                break;
            }
        }

        let offset = self.current_offset();
        let remaining = &self.source[offset..];
        if remaining.starts_with('.') {
            let mut iter = remaining.chars();
            iter.next(); // skip '.'
            if let Some(after_dot) = iter.next()
                && after_dot.is_ascii_digit()
            {
                is_float = true;
                raw.push(self.advance().unwrap()); // '.'
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_digit() || ch == '_' {
                        raw.push(ch);
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
        }

        if let Some(ch) = self.peek()
            && (ch == 'e' || ch == 'E')
        {
            is_float = true;
            raw.push(self.advance().unwrap());
            if let Some(sign) = self.peek()
                && (sign == '+' || sign == '-')
            {
                raw.push(self.advance().unwrap());
            }
            while let Some(ch) = self.peek() {
                if ch.is_ascii_digit() || ch == '_' {
                    raw.push(ch);
                    self.advance();
                } else {
                    break;
                }
            }
        }

        let suffix = self.scan_number_suffix();

        let kind = if is_float {
            TokenKind::Float { raw, suffix }
        } else {
            TokenKind::Int { raw, suffix }
        };

        Ok(Token::new(
            kind,
            Span::new(start_byte, self.byte_offset, start_line, start_col),
        ))
    }

    fn scan_number_suffix(&mut self) -> Option<String> {
        if let Some(ch) = self.peek()
            && ch.is_alphabetic()
        {
            let mut s = String::new();
            while let Some(c) = self.peek() {
                if c.is_alphanumeric() || c == '_' {
                    s.push(c);
                    self.advance();
                } else {
                    break;
                }
            }
            return Some(s);
        }
        None
    }

    fn scan_string(&mut self, start_byte: usize, start_line: usize, start_col: usize) -> Result<Token, LexError> {
        let offset = self.current_offset();
        let remaining = &self.source[offset..];

        // Raw string: """..."""
        if remaining.starts_with("\"\"\"") {
            self.advance();
            self.advance();
            self.advance();

            let mut content = String::new();
            loop {
                let cur = self.current_offset();
                if self.source[cur..].starts_with("\"\"\"") {
                    self.advance();
                    self.advance();
                    self.advance();
                    break;
                }

                match self.advance() {
                    Some('\r') => {
                        // Normalize \r\n to \n
                        if self.peek() == Some('\n') {
                            self.advance();
                        }
                        content.push('\n');
                    }
                    Some(c) => content.push(c),
                    None => {
                        return Err(LexError::new(
                            LexErrorKind::UnterminatedString,
                            Span::new(start_byte, self.byte_offset, start_line, start_col),
                        ));
                    }
                }
            }

            return Ok(Token::new(
                TokenKind::RawStr(content),
                Span::new(start_byte, self.byte_offset, start_line, start_col),
            ));
        }

        // Regular string: "..."
        self.advance(); // consume opening quote
        let mut content = String::new();

        loop {
            match self.peek() {
                None | Some('\n') => {
                    return Err(LexError::new(
                        LexErrorKind::UnterminatedString,
                        Span::new(start_byte, self.byte_offset, start_line, start_col),
                    ));
                }
                Some('"') => {
                    self.advance(); // consume closing quote
                    break;
                }
                Some('\\') => {
                    self.advance(); // consume '\'
                    match self.peek() {
                        Some('n') => {
                            self.advance();
                            content.push('\n');
                        }
                        Some('t') => {
                            self.advance();
                            content.push('\t');
                        }
                        Some('r') => {
                            self.advance();
                            content.push('\r');
                        }
                        Some('\\') => {
                            self.advance();
                            content.push('\\');
                        }
                        Some('"') => {
                            self.advance();
                            content.push('"');
                        }
                        Some('0') => {
                            self.advance();
                            content.push('\0');
                        }
                        Some(c) => {
                            self.advance();
                            content.push(c);
                        }
                        None => {
                            return Err(LexError::new(
                                LexErrorKind::UnterminatedString,
                                Span::new(start_byte, self.byte_offset, start_line, start_col),
                            ));
                        }
                    }
                }
                Some(_) => {
                    content.push(self.advance().unwrap());
                }
            }
        }

        Ok(Token::new(
            TokenKind::Str(content),
            Span::new(start_byte, self.byte_offset, start_line, start_col),
        ))
    }

    pub fn next_token(&mut self) -> Result<Token, LexError> {
        self.skip_whitespace_and_comments()?;

        let start_byte = self.current_offset();
        let start_line = self.line;
        let start_col = self.col;

        let ch = match self.peek() {
            Some(c) => c,
            None => {
                return Ok(Token::new(
                    TokenKind::Eof,
                    Span::new(start_byte, start_byte, start_line, start_col),
                ));
            }
        };

        if ch.is_alphabetic() || ch == '_' {
            return Ok(self.scan_ident_or_keyword(start_byte, start_line, start_col));
        }

        if ch.is_ascii_digit() {
            return self.scan_number(start_byte, start_line, start_col);
        }

        if ch == '"' {
            return self.scan_string(start_byte, start_line, start_col);
        }

        if ch == '@' {
            self.advance();
            let offset = self.current_offset();
            if self.source[offset..].starts_with("mode") {
                let after_mode = self.source[offset + 4..].chars().next();
                if !after_mode.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    for _ in 0..4 {
                        self.advance();
                    }
                    return Ok(Token::new(
                        TokenKind::AtMode,
                        Span::new(start_byte, self.byte_offset, start_line, start_col),
                    ));
                }
            }
            return Ok(Token::new(
                TokenKind::At,
                Span::new(start_byte, self.byte_offset, start_line, start_col),
            ));
        }

        if ch == '/'
            && self.source[start_byte..].starts_with("///")
            && !self.source[start_byte..].starts_with("////")
        {
            self.advance();
            self.advance();
            self.advance();
            let mut text = String::new();
            while let Some(c) = self.peek() {
                if c == '\n' {
                    self.advance();
                    break;
                }
                text.push(c);
                self.advance();
            }
            if text.ends_with('\r') {
                text.pop();
            }
            let cleaned = text.strip_prefix(' ').unwrap_or(&text).to_string();
            return Ok(Token::new(
                TokenKind::DocComment(cleaned),
                Span::new(start_byte, self.byte_offset, start_line, start_col),
            ));
        }

        // Operators & Punctuation
        self.advance();
        let kind = match ch {
            '+' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::PlusEq
                } else {
                    TokenKind::Plus
                }
            }
            '-' => {
                if self.peek() == Some('>') {
                    self.advance();
                    TokenKind::Arrow
                } else if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::MinusEq
                } else {
                    TokenKind::Minus
                }
            }
            '*' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::StarEq
                } else {
                    TokenKind::Star
                }
            }
            '/' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::SlashEq
                } else {
                    TokenKind::Slash
                }
            }
            '%' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::PercentEq
                } else {
                    TokenKind::Percent
                }
            }
            '=' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::EqEq
                } else if self.peek() == Some('>') {
                    self.advance();
                    TokenKind::FatArrow
                } else {
                    TokenKind::Eq
                }
            }
            '!' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::BangEq
                } else {
                    TokenKind::Bang
                }
            }
            '<' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::LtEq
                } else if self.peek() == Some('<') {
                    self.advance();
                    TokenKind::Shl
                } else {
                    TokenKind::Lt
                }
            }
            '>' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::GtEq
                } else if self.peek() == Some('>') {
                    self.advance();
                    TokenKind::PipeConsume
                } else {
                    TokenKind::Gt
                }
            }
            '&' => {
                if self.peek() == Some('&') {
                    self.advance();
                    TokenKind::AmpAmp
                } else {
                    TokenKind::Amp
                }
            }
            '|' => {
                if self.peek() == Some('|') {
                    self.advance();
                    TokenKind::PipePipe
                } else {
                    TokenKind::Pipe
                }
            }
            '^' => TokenKind::Caret,
            ':' => {
                if self.peek() == Some(':') {
                    self.advance();
                    TokenKind::ColonColon
                } else if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::BindImm
                } else if self.peek() == Some('~') {
                    self.advance();
                    TokenKind::BindMut
                } else {
                    TokenKind::Colon
                }
            }
            '?' => TokenKind::Question,
            '.' => {
                if self.peek() == Some('.') {
                    self.advance();
                    TokenKind::DotDot
                } else {
                    TokenKind::Dot
                }
            }
            ',' => TokenKind::Comma,
            ';' => TokenKind::Semicolon,
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            _ => {
                return Err(LexError::new(
                    LexErrorKind::UnexpectedChar(ch),
                    Span::new(start_byte, self.byte_offset, start_line, start_col),
                ));
            }
        };

        Ok(Token::new(
            kind,
            Span::new(start_byte, self.byte_offset, start_line, start_col),
        ))
    }
}

/// Tokenize an OBSELETE source string into a sequence of Tokens.
pub fn tokenize(source: &str) -> Result<Vec<Token>, LexError> {
    let mut lexer = Lexer::new(source);
    let mut tokens = Vec::new();

    loop {
        let token = lexer.next_token()?;
        let is_eof = token.kind == TokenKind::Eof;
        tokens.push(token);
        if is_eof {
            break;
        }
    }

    Ok(tokens)
}

/// Tokenize an OBSELETE source string, collecting all lex errors while recovering forward.
pub fn tokenize_all(source: &str) -> (Vec<Token>, Vec<LexError>) {
    let mut lexer = Lexer::new(source);
    let mut tokens = Vec::new();
    let mut errors = Vec::new();

    loop {
        let prev_offset = lexer.current_offset();
        match lexer.next_token() {
            Ok(tok) => {
                let is_eof = tok.kind == TokenKind::Eof;
                tokens.push(tok);
                if is_eof {
                    break;
                }
            }
            Err(err) => {
                errors.push(err);
                if lexer.current_offset() == prev_offset && lexer.peek().is_some() {
                    lexer.advance();
                }
                if lexer.peek().is_none() {
                    let end = source.len();
                    tokens.push(Token::new(
                        TokenKind::Eof,
                        Span::new(end, end, lexer.line, lexer.col),
                    ));
                    break;
                }
            }
        }
    }

    (tokens, errors)
}
