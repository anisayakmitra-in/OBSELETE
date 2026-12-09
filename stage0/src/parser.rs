use crate::ast::*;
use crate::token::{Span, Token, TokenKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub span: Span,
}

impl ParseError {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Precedence {
    None,
    Assignment, // = += -= *= /= %=
    Pipe,       // >>
    Range,      // ..
    Or,         // ||
    And,        // &&
    BitOr,      // |
    BitXor,     // ^
    BitAnd,     // &
    Equality,   // == !=
    Comparison, // < <= > >=
    Shift,      // <<
    Term,       // + -
    Factor,     // * / %
    Unary,      // ! -
    Call,       // . () [] ?
}

pub struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    recovering: bool,
    errors: Vec<ParseError>,
    allow_struct_lit: bool,
    pending_gt_span: Option<Span>,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        Self {
            tokens,
            pos: 0,
            recovering: false,
            errors: Vec::new(),
            allow_struct_lit: true,
            pending_gt_span: None,
        }
    }

    fn peek(&self) -> &'a Token {
        if self.pos < self.tokens.len() {
            &self.tokens[self.pos]
        } else {
            self.tokens.last().expect("token stream must end with EOF")
        }
    }

    fn advance(&mut self) -> &'a Token {
        let tok = self.peek();
        if self.pos < self.tokens.len() && tok.kind != TokenKind::Eof {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, expected: TokenKind) -> Result<Span, ParseError> {
        let tok = self.peek();
        if tok.kind == expected {
            let span = tok.span;
            self.advance();
            Ok(span)
        } else {
            Err(ParseError::new(
                format!("Expected {:?}, found {:?}", expected, tok.kind),
                tok.span,
            ))
        }
    }

    fn take_doc_comments(&mut self) -> Option<String> {
        let mut lines = Vec::new();
        while let TokenKind::DocComment(text) = &self.peek().kind {
            lines.push(text.clone());
            self.advance();
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    fn expect_type_gt(&mut self) -> Result<Span, ParseError> {
        if let Some(span) = self.pending_gt_span.take() {
            return Ok(span);
        }
        let tok = self.peek();
        match tok.kind {
            TokenKind::Gt => {
                let span = tok.span;
                self.advance();
                Ok(span)
            }
            TokenKind::PipeConsume => {
                let s = tok.span;
                self.advance();
                let first = Span::new(s.start, (s.start + 1).min(s.end), s.line, s.col);
                let second = Span::new((s.start + 1).min(s.end), s.end, s.line, s.col + 1);
                self.pending_gt_span = Some(second);
                Ok(first)
            }
            _ => Err(ParseError::new(
                format!("Expected Gt, found {:?}", tok.kind),
                tok.span,
            )),
        }
    }

    fn is_type_close(&self) -> bool {
        self.pending_gt_span.is_some()
            || matches!(self.peek().kind, TokenKind::Gt | TokenKind::PipeConsume)
    }

    fn token_precedence(kind: &TokenKind) -> Precedence {
        match kind {
            TokenKind::Eq
            | TokenKind::PlusEq
            | TokenKind::MinusEq
            | TokenKind::StarEq
            | TokenKind::SlashEq
            | TokenKind::PercentEq => Precedence::Assignment,
            TokenKind::PipeConsume => Precedence::Pipe,
            TokenKind::DotDot => Precedence::Range,
            TokenKind::PipePipe => Precedence::Or,
            TokenKind::AmpAmp => Precedence::And,
            TokenKind::Pipe => Precedence::BitOr,
            TokenKind::Caret => Precedence::BitXor,
            TokenKind::Amp => Precedence::BitAnd,
            TokenKind::EqEq | TokenKind::BangEq => Precedence::Equality,
            TokenKind::Lt | TokenKind::LtEq | TokenKind::Gt | TokenKind::GtEq => Precedence::Comparison,
            TokenKind::Shl => Precedence::Shift,
            TokenKind::Plus | TokenKind::Minus => Precedence::Term,
            TokenKind::Star | TokenKind::Slash | TokenKind::Percent => Precedence::Factor,
            TokenKind::Dot | TokenKind::LParen | TokenKind::LBracket | TokenKind::Question => {
                Precedence::Call
            }
            _ => Precedence::None,
        }
    }

    pub fn parse_expression(&mut self, precedence: Precedence) -> Result<Expr, ParseError> {
        let mut left = self.parse_prefix()?;

        while precedence < Self::token_precedence(&self.peek().kind) {
            left = self.parse_infix(left)?;
        }

        Ok(left)
    }

    fn parse_expression_with_struct(
        &mut self,
        precedence: Precedence,
        allow: bool,
    ) -> Result<Expr, ParseError> {
        let prev = self.allow_struct_lit;
        self.allow_struct_lit = allow;
        let res = self.parse_expression(precedence);
        self.allow_struct_lit = prev;
        res
    }

    fn looks_like_struct_lit_at_brace(&self) -> bool {
        if self.peek().kind != TokenKind::LBrace {
            return false;
        }
        let mut idx = self.pos + 1;
        match self.tokens.get(idx).map(|t| &t.kind) {
            Some(TokenKind::RBrace) => return true,
            Some(TokenKind::Ident(_)) => {
                if !matches!(self.tokens.get(idx + 1).map(|t| &t.kind), Some(TokenKind::Colon)) {
                    return false;
                }
                idx += 2;
            }
            _ => return false,
        }
        let mut depth = 0usize;
        while let Some(tok) = self.tokens.get(idx) {
            match tok.kind {
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RBrace => {
                    if depth == 0 {
                        return true;
                    }
                    depth -= 1;
                }
                TokenKind::RParen | TokenKind::RBracket => {
                    depth = depth.saturating_sub(1);
                }
                TokenKind::Comma if depth == 0 => return true,
                TokenKind::Semicolon | TokenKind::BindImm | TokenKind::BindMut if depth == 0 => {
                    return false;
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            idx += 1;
        }
        false
    }

    fn parse_prefix(&mut self) -> Result<Expr, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Int { raw, suffix } => {
                self.advance();
                Ok(Expr::new(ExprKind::Int { raw, suffix }, tok.span))
            }
            TokenKind::Float { raw, suffix } => {
                self.advance();
                Ok(Expr::new(ExprKind::Float { raw, suffix }, tok.span))
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Expr::new(ExprKind::Str(s), tok.span))
            }
            TokenKind::RawStr(s) => {
                self.advance();
                Ok(Expr::new(ExprKind::RawStr(s), tok.span))
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr::new(ExprKind::Bool(true), tok.span))
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr::new(ExprKind::Bool(false), tok.span))
            }
            TokenKind::Ident(name) => {
                let start_span = tok.span;
                self.advance();
                let mut segments = vec![name];
                let mut end_span = start_span;
                while self.peek().kind == TokenKind::ColonColon {
                    self.advance();
                    let (seg, seg_span) = self.expect_ident_or_path_kw()?;
                    end_span = seg_span;
                    segments.push(seg);
                }
                if self.allow_struct_lit && self.peek().kind == TokenKind::LBrace {
                    self.advance(); // consume '{'
                    let mut fields = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        let (fname, _) = self.expect_ident()?;
                        self.expect(TokenKind::Colon)?;
                        let fval = self.parse_expression_with_struct(Precedence::None, true)?;
                        fields.push((fname, fval));
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    let close_span = self.expect(TokenKind::RBrace)?;
                    let span = Span::new(start_span.start, close_span.end, start_span.line, start_span.col);
                    return Ok(Expr::new(
                        ExprKind::StructLit {
                            name: segments.join("::"),
                            fields,
                        },
                        span,
                    ));
                }
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                if segments.len() == 1 {
                    Ok(Expr::new(ExprKind::Ident(segments.into_iter().next().unwrap()), span))
                } else {
                    Ok(Expr::new(ExprKind::Path(segments), span))
                }
            }
            TokenKind::Actor
                if self.tokens.get(self.pos + 1).map(|t| &t.kind)
                    == Some(&TokenKind::ColonColon) =>
            {
                let start_span = tok.span;
                self.advance();
                let mut segments = vec!["actor".to_string()];
                let mut end_span = start_span;
                while self.peek().kind == TokenKind::ColonColon {
                    self.advance();
                    let (seg, seg_span) = self.expect_ident_or_path_kw()?;
                    end_span = seg_span;
                    segments.push(seg);
                }
                if self.allow_struct_lit && self.peek().kind == TokenKind::LBrace {
                    self.advance(); // consume '{'
                    let mut fields = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        let (fname, _) = self.expect_ident()?;
                        self.expect(TokenKind::Colon)?;
                        let fval = self.parse_expression_with_struct(Precedence::None, true)?;
                        fields.push((fname, fval));
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    let close_span = self.expect(TokenKind::RBrace)?;
                    let span = Span::new(start_span.start, close_span.end, start_span.line, start_span.col);
                    return Ok(Expr::new(
                        ExprKind::StructLit {
                            name: segments.join("::"),
                            fields,
                        },
                        span,
                    ));
                }
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Expr::new(ExprKind::Path(segments), span))
            }
            TokenKind::LBracket => {
                let start_span = tok.span;
                self.advance(); // consume '['
                let mut elems = Vec::new();
                while self.peek().kind != TokenKind::RBracket && self.peek().kind != TokenKind::Eof {
                    elems.push(self.parse_expression_with_struct(Precedence::None, true)?);
                    if self.peek().kind == TokenKind::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let end_span = self.expect(TokenKind::RBracket)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Expr::new(ExprKind::ArrayLit(elems), span))
            }
            TokenKind::LBrace => {
                let blk = self.parse_block()?;
                let span = blk.span;
                Ok(Expr::new(ExprKind::Block(blk), span))
            }
            TokenKind::Pipe | TokenKind::PipePipe => {
                let start_span = tok.span;
                let mut params = Vec::new();
                if tok.kind == TokenKind::Pipe {
                    self.advance(); // consume '|'
                    while self.peek().kind != TokenKind::Pipe && self.peek().kind != TokenKind::Eof {
                        let (pname, pstart) = self.expect_ident()?;
                        let ty = if self.peek().kind == TokenKind::Colon {
                            self.advance();
                            Some(self.parse_type()?)
                        } else {
                            None
                        };
                        let pend = self.tokens[self.pos - 1].span.end;
                        params.push(ClosureParam {
                            name: pname,
                            ty,
                            span: Span::new(pstart.start, pend, pstart.line, pstart.col),
                        });
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect(TokenKind::Pipe)?;
                } else {
                    self.advance(); // consume '||'
                }

                let (ret_type, body) = if matches!(self.peek().kind, TokenKind::FatArrow | TokenKind::Arrow) {
                    self.advance();
                    let saved = (self.pos, self.pending_gt_span);
                    if let Ok(ty) = self.parse_type()
                        && self.peek().kind == TokenKind::LBrace
                        && !self.looks_like_struct_lit_at_brace()
                    {
                        let blk = self.parse_block()?;
                        let bspan = blk.span;
                        (Some(ty), Expr::new(ExprKind::Block(blk), bspan))
                    } else {
                        self.pos = saved.0;
                        self.pending_gt_span = saved.1;
                        let body = self.parse_expression_with_struct(Precedence::None, true)?;
                        (None, body)
                    }
                } else if self.peek().kind == TokenKind::LBrace {
                    let blk = self.parse_block()?;
                    let bspan = blk.span;
                    (None, Expr::new(ExprKind::Block(blk), bspan))
                } else {
                    let body = self.parse_expression_with_struct(Precedence::None, true)?;
                    (None, body)
                };

                let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
                Ok(Expr::new(
                    ExprKind::Closure {
                        params,
                        ret_type,
                        body: Box::new(body),
                    },
                    span,
                ))
            }
            TokenKind::Bang => {
                self.advance();
                let inner = self.parse_expression(Precedence::Unary)?;
                let span = Span::new(tok.span.start, inner.span.end, tok.span.line, tok.span.col);
                Ok(Expr::new(
                    ExprKind::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(inner),
                    },
                    span,
                ))
            }
            TokenKind::Minus => {
                self.advance();
                let inner = self.parse_expression(Precedence::Unary)?;
                let span = Span::new(tok.span.start, inner.span.end, tok.span.line, tok.span.col);
                Ok(Expr::new(
                    ExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(inner),
                    },
                    span,
                ))
            }
            TokenKind::LParen => {
                let start_span = tok.span;
                self.advance(); // consume '('
                let expr = self.parse_expression_with_struct(Precedence::None, true)?;
                let end_span = self.expect(TokenKind::RParen)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Expr::new(expr.kind, span))
            }
            TokenKind::If => {
                let start_span = tok.span;
                self.advance(); // consume 'if'
                let cond = self.parse_expression_with_struct(Precedence::None, false)?;
                let then_branch = self.parse_block()?;
                let (else_branch, end_span) = if self.peek().kind == TokenKind::Else {
                    self.advance(); // consume 'else'
                    if self.peek().kind == TokenKind::If {
                        let else_if = self.parse_prefix()?;
                        let else_span = else_if.span;
                        (
                            Some(Block {
                                stmts: vec![Stmt::Expr {
                                    expr: else_if,
                                    has_semicolon: false,
                                    span: else_span,
                                }],
                                span: else_span,
                            }),
                            else_span,
                        )
                    } else {
                        let blk = self.parse_block()?;
                        let s = blk.span;
                        (Some(blk), s)
                    }
                } else {
                    (None, then_branch.span)
                };
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Expr::new(
                    ExprKind::If {
                        cond: Box::new(cond),
                        then_branch,
                        else_branch,
                    },
                    span,
                ))
            }
            TokenKind::Match => {
                let start_span = tok.span;
                self.advance(); // consume 'match'
                let target = self.parse_expression_with_struct(Precedence::None, false)?;
                self.expect(TokenKind::LBrace)?;
                let mut arms = Vec::new();
                while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                    let pattern = self.parse_expression_with_struct(Precedence::None, false)?;
                    self.expect(TokenKind::FatArrow)?;
                    let body = self.parse_expression_with_struct(Precedence::None, true)?;
                    let arm_span = Span::new(pattern.span.start, body.span.end, pattern.span.line, pattern.span.col);
                    arms.push(MatchArm {
                        pattern,
                        body,
                        span: arm_span,
                    });
                    if self.peek().kind == TokenKind::Comma {
                        self.advance();
                    }
                }
                let end_span = self.expect(TokenKind::RBrace)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Expr::new(
                    ExprKind::Match {
                        target: Box::new(target),
                        arms,
                    },
                    span,
                ))
            }
            TokenKind::Spawn => {
                let start_span = tok.span;
                self.advance(); // consume 'spawn'
                let target = self.parse_expression(Precedence::Unary)?;
                let span = Span::new(start_span.start, target.span.end, start_span.line, start_span.col);
                Ok(Expr::new(ExprKind::Spawn(Box::new(target)), span))
            }
            TokenKind::Send => {
                let start_span = tok.span;
                self.advance(); // consume 'send'
                let target = self.parse_expression_with_struct(Precedence::None, true)?;
                self.expect(TokenKind::Comma)?;
                let msg = self.parse_expression_with_struct(Precedence::None, true)?;
                let span = Span::new(start_span.start, msg.span.end, start_span.line, start_span.col);
                Ok(Expr::new(
                    ExprKind::Send {
                        target: Box::new(target),
                        msg: Box::new(msg),
                        target_actor: None,
                    },
                    span,
                ))
            }
            TokenKind::Msg => {
                let start_span = tok.span;
                self.advance(); // consume 'msg'
                if let TokenKind::Ident(name) = self.peek().kind.clone() {
                    let name_span = self.advance().span;
                    let mut args = Vec::new();
                    if self.peek().kind == TokenKind::LParen {
                        self.advance();
                        while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                            args.push(self.parse_expression_with_struct(Precedence::None, true)?);
                            if self.peek().kind == TokenKind::Comma {
                                self.advance();
                            }
                        }
                        self.expect(TokenKind::RParen)?;
                    }
                    let end_pos = if args.is_empty() { name_span.end } else { self.tokens[self.pos - 1].span.end };
                    let span = Span::new(start_span.start, end_pos, start_span.line, start_span.col);
                    Ok(Expr::new(
                        ExprKind::Call {
                            callee: Box::new(Expr::new(ExprKind::Ident(format!("msg_{}", name)), name_span)),
                            args,
                        },
                        span,
                    ))
                } else {
                    Ok(Expr::new(ExprKind::Ident("msg".into()), tok.span))
                }
            }
            _ => Err(ParseError::new(
                format!("Unexpected token in expression: {:?}", tok.kind),
                tok.span,
            )),
        }
    }

    fn parse_infix(&mut self, left: Expr) -> Result<Expr, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Dot => {
                self.advance();
                let next_tok = self.peek().clone();
                if let TokenKind::Ident(field) = next_tok.kind {
                    self.advance();
                    let span = Span::new(left.span.start, next_tok.span.end, left.span.line, left.span.col);
                    Ok(Expr::new(
                        ExprKind::MemberAccess {
                            target: Box::new(left),
                            field,
                        },
                        span,
                    ))
                } else {
                    Err(ParseError::new(
                        format!("Expected identifier after '.', found {:?}", next_tok.kind),
                        next_tok.span,
                    ))
                }
            }
            TokenKind::LParen => {
                self.advance(); // consume '('
                let mut args = Vec::new();
                if self.peek().kind != TokenKind::RParen {
                    loop {
                        args.push(self.parse_expression_with_struct(Precedence::None, true)?);
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                let end_span = self.expect(TokenKind::RParen)?;
                let span = Span::new(left.span.start, end_span.end, left.span.line, left.span.col);
                Ok(Expr::new(
                    ExprKind::Call {
                        callee: Box::new(left),
                        args,
                    },
                    span,
                ))
            }
            TokenKind::LBracket => {
                self.advance(); // consume '['
                let index = self.parse_expression_with_struct(Precedence::None, true)?;
                let end_span = self.expect(TokenKind::RBracket)?;
                let span = Span::new(left.span.start, end_span.end, left.span.line, left.span.col);
                Ok(Expr::new(
                    ExprKind::Index {
                        target: Box::new(left),
                        index: Box::new(index),
                    },
                    span,
                ))
            }
            TokenKind::Question => {
                let end_span = self.advance().span;
                let span = Span::new(left.span.start, end_span.end, left.span.line, left.span.col);
                Ok(Expr::new(ExprKind::Try(Box::new(left)), span))
            }
            TokenKind::DotDot => {
                self.advance();
                let right = self.parse_expression(Precedence::Range)?;
                let span = Span::new(left.span.start, right.span.end, left.span.line, left.span.col);
                Ok(Expr::new(
                    ExprKind::Range {
                        start: Box::new(left),
                        end: Box::new(right),
                    },
                    span,
                ))
            }
            TokenKind::PipeConsume => {
                self.advance(); // consume '>>'
                let right = self.parse_expression(Precedence::Pipe)?;
                let span = Span::new(left.span.start, right.span.end, left.span.line, left.span.col);
                let kind = match right.kind {
                    ExprKind::Call { callee, mut args } => {
                        args.insert(0, left);
                        ExprKind::Call { callee, args }
                    }
                    _ => ExprKind::Call {
                        callee: Box::new(right),
                        args: vec![left],
                    },
                };
                Ok(Expr::new(kind, span))
            }
            _ => {
                let op = match tok.kind {
                    TokenKind::Plus => BinaryOp::Add,
                    TokenKind::Minus => BinaryOp::Sub,
                    TokenKind::Star => BinaryOp::Mul,
                    TokenKind::Slash => BinaryOp::Div,
                    TokenKind::Percent => BinaryOp::Rem,
                    TokenKind::Amp => BinaryOp::BitAnd,
                    TokenKind::Pipe => BinaryOp::BitOr,
                    TokenKind::Caret => BinaryOp::BitXor,
                    TokenKind::Shl => BinaryOp::Shl,
                    TokenKind::EqEq => BinaryOp::Eq,
                    TokenKind::BangEq => BinaryOp::NotEq,
                    TokenKind::Lt => BinaryOp::Lt,
                    TokenKind::LtEq => BinaryOp::LtEq,
                    TokenKind::Gt => BinaryOp::Gt,
                    TokenKind::GtEq => BinaryOp::GtEq,
                    TokenKind::AmpAmp => BinaryOp::And,
                    TokenKind::PipePipe => BinaryOp::Or,
                    TokenKind::Eq => BinaryOp::Assign,
                    TokenKind::PlusEq => BinaryOp::AddAssign,
                    TokenKind::MinusEq => BinaryOp::SubAssign,
                    TokenKind::StarEq => BinaryOp::MulAssign,
                    TokenKind::SlashEq => BinaryOp::DivAssign,
                    TokenKind::PercentEq => BinaryOp::RemAssign,
                    _ => {
                        return Err(ParseError::new(
                            format!("Unexpected infix token: {:?}", tok.kind),
                            tok.span,
                        ));
                    }
                };

                self.advance();
                let prec = Self::token_precedence(&tok.kind);
                let right = if prec == Precedence::Assignment {
                    self.parse_expression_with_struct(Precedence::None, true)?
                } else {
                    self.parse_expression(prec)?
                };
                let span = Span::new(left.span.start, right.span.end, left.span.line, left.span.col);
                Ok(Expr::new(
                    ExprKind::Binary {
                        op,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    span,
                ))
            }
        }
    }
    pub fn parse_block(&mut self) -> Result<Block, ParseError> {
        let start_span = self.expect(TokenKind::LBrace)?;
        let mut stmts = Vec::new();

        while {
            let next_pos = self.first_non_doc_pos(self.pos);
            let next_kind = self.tokens.get(next_pos).map(|t| &t.kind);
            !matches!(next_kind, Some(TokenKind::RBrace | TokenKind::Eof) | None)
                && !(self.recovering && self.is_unambiguous_top_level_starter_at(next_pos))
        } {
            if self.recovering {
                let before = self.pos;
                match self.parse_statement() {
                    Ok(stmt) => stmts.push(stmt),
                    Err(e) => {
                        self.errors.push(e);
                        self.synchronize_stmt(before);
                    }
                }
            } else {
                stmts.push(self.parse_statement()?);
            }
        }

        let next_pos = self.first_non_doc_pos(self.pos);
        if matches!(
            self.tokens.get(next_pos).map(|t| &t.kind),
            Some(TokenKind::RBrace | TokenKind::Eof) | None
        ) {
            self.take_doc_comments();
        }

        let end_span = if self.recovering && self.peek().kind != TokenKind::RBrace {
            let tok = self.peek().clone();
            self.errors.push(ParseError::new(
                format!("Expected RBrace, found {:?}", tok.kind),
                tok.span,
            ));
            tok.span
        } else {
            self.expect(TokenKind::RBrace)?
        };
        let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
        Ok(Block { stmts, span })
    }

    pub fn parse_statement(&mut self) -> Result<Stmt, ParseError> {
        self.take_doc_comments();
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Let => {
                let start_span = tok.span;
                self.advance(); // consume 'let'
                let is_mut = if self.peek().kind == TokenKind::Mut {
                    self.advance();
                    true
                } else {
                    false
                };

                let name = match self.peek().kind.clone() {
                    TokenKind::Ident(n) => {
                        self.advance();
                        n
                    }
                    _ => {
                        return Err(ParseError::new(
                            format!("Expected variable name after let, found {:?}", self.peek().kind),
                            self.peek().span,
                        ));
                    }
                };

                let ty = if self.peek().kind == TokenKind::Colon {
                    self.advance();
                    Some(self.parse_type()?)
                } else {
                    None
                };

                let value = if self.peek().kind == TokenKind::Eq {
                    self.advance();
                    Some(self.parse_expression_with_struct(Precedence::None, true)?)
                } else {
                    None
                };

                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Let {
                    name,
                    is_mut,
                    ty,
                    value,
                    span,
                })
            }
            TokenKind::Ident(name)
                if matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::BindImm | TokenKind::BindMut)
                ) =>
            {
                let start_span = tok.span;
                self.advance(); // consume ident
                let is_mut = self.advance().kind == TokenKind::BindMut;
                let value = Some(self.parse_expression_with_struct(Precedence::None, true)?);
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Let {
                    name,
                    is_mut,
                    ty: None,
                    value,
                    span,
                })
            }
            TokenKind::Ident(name)
                if matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Colon)
                ) =>
            {
                let start_span = tok.span;
                self.advance(); // consume ident
                self.advance(); // consume ':'
                let ty = Some(self.parse_type()?);
                let is_mut = match self.peek().kind {
                    TokenKind::BindImm => {
                        self.advance();
                        false
                    }
                    TokenKind::BindMut => {
                        self.advance();
                        true
                    }
                    _ => {
                        return Err(ParseError::new(
                            format!("Expected ':=' or ':~' after type annotation, found {:?}", self.peek().kind),
                            self.peek().span,
                        ));
                    }
                };
                let value = Some(self.parse_expression_with_struct(Precedence::None, true)?);
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Let {
                    name,
                    is_mut,
                    ty,
                    value,
                    span,
                })
            }
            TokenKind::Const => {
                let start_span = tok.span;
                self.advance(); // consume 'canon'/'const'
                let (name, _) = self.expect_ident()?;
                let ty = if self.peek().kind == TokenKind::Colon {
                    self.advance();
                    Some(self.parse_type()?)
                } else {
                    None
                };
                if matches!(self.peek().kind, TokenKind::Eq | TokenKind::BindImm) {
                    self.advance();
                } else {
                    return Err(ParseError::new(
                        format!("Expected '=' or ':=' in canon declaration, found {:?}", self.peek().kind),
                        self.peek().span,
                    ));
                }
                let value = Some(self.parse_expression_with_struct(Precedence::None, true)?);
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Let {
                    name,
                    is_mut: false,
                    ty,
                    value,
                    span,
                })
            }
            TokenKind::At => {
                let start_span = tok.span;
                self.advance(); // consume '@'
                let (name, _) = self.expect_ident()?;
                let is_mut = match self.peek().kind {
                    TokenKind::BindImm => {
                        self.advance();
                        false
                    }
                    TokenKind::BindMut => {
                        self.advance();
                        true
                    }
                    _ => {
                        return Err(ParseError::new(
                            format!("Expected ':=' or ':~' after @{}, found {:?}", name, self.peek().kind),
                            self.peek().span,
                        ));
                    }
                };
                let value = Some(self.parse_expression_with_struct(Precedence::None, true)?);
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Let {
                    name,
                    is_mut,
                    ty: None,
                    value,
                    span,
                })
            }
            TokenKind::Return => {
                let start_span = tok.span;
                self.advance();
                let value = if self.peek().kind != TokenKind::Semicolon {
                    Some(self.parse_expression_with_struct(Precedence::None, true)?)
                } else {
                    None
                };
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Return { value, span })
            }
            TokenKind::While => {
                let start_span = tok.span;
                self.advance(); // consume 'spin'/'while'
                let cond = if self.peek().kind == TokenKind::LBrace {
                    Expr::new(ExprKind::Bool(true), tok.span)
                } else {
                    self.parse_expression_with_struct(Precedence::None, false)?
                };
                let body = self.parse_block()?;
                let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
                Ok(Stmt::While { cond, body, span })
            }
            TokenKind::For => {
                let start_span = tok.span;
                self.advance(); // consume 'scan'/'for'
                let (var, _) = self.expect_ident()?;
                self.expect(TokenKind::In)?;
                let iter = self.parse_expression_with_struct(Precedence::None, false)?;
                let body = self.parse_block()?;
                let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
                Ok(Stmt::For {
                    var,
                    iter,
                    body,
                    span,
                })
            }
            TokenKind::Break => {
                let start_span = tok.span;
                self.advance();
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Break { span })
            }
            TokenKind::Continue => {
                let start_span = tok.span;
                self.advance();
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Continue { span })
            }
            TokenKind::With => {
                let start_span = tok.span;
                self.advance(); // consume 'with'
                let cap_type = self.parse_type()?;
                self.expect(TokenKind::As)?;
                let (binding, _) = self.expect_ident()?;
                let body = self.parse_block()?;
                let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
                Ok(Stmt::WithCap {
                    cap_type,
                    binding,
                    body,
                    span,
                })
            }
            TokenKind::Region => {
                let start_span = tok.span;
                self.advance();
                let name = match self.peek().kind.clone() {
                    TokenKind::Ident(n) => {
                        self.advance();
                        n
                    }
                    _ => {
                        return Err(ParseError::new(
                            format!("Expected region name, found {:?}", self.peek().kind),
                            self.peek().span,
                        ));
                    }
                };
                let body = self.parse_block()?;
                let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
                Ok(Stmt::Region { name, body, span })
            }
            _ => {
                let expr = self.parse_expression_with_struct(Precedence::None, true)?;
                let (has_semicolon, end_span) = if self.peek().kind == TokenKind::Semicolon {
                    let s = self.advance().span;
                    (true, s)
                } else {
                    (false, expr.span)
                };
                let span = Span::new(expr.span.start, end_span.end, expr.span.line, expr.span.col);
                Ok(Stmt::Expr {
                    expr,
                    has_semicolon,
                    span,
                })
            }
        }
    }

    pub fn parse_type(&mut self) -> Result<Type, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Linear | TokenKind::At => {
                self.advance();
                let inner = self.parse_type()?;
                Ok(Type::Linear(Box::new(inner)))
            }
            TokenKind::Fn | TokenKind::Ani => {
                self.advance();
                self.expect(TokenKind::LParen)?;
                let mut params = Vec::new();
                while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                    params.push(self.parse_type()?);
                    if self.peek().kind == TokenKind::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect(TokenKind::RParen)?;
                let ret = if matches!(self.peek().kind, TokenKind::FatArrow | TokenKind::Arrow) {
                    self.advance();
                    Box::new(self.parse_type()?)
                } else {
                    Box::new(Type::Named("unit".to_string()))
                };
                Ok(Type::Function { params, ret })
            }
            TokenKind::Ident(mut name) => {
                self.advance();
                while self.peek().kind == TokenKind::ColonColon {
                    self.advance();
                    let (seg, _) = self.expect_ident_or_path_kw()?;
                    name.push_str("::");
                    name.push_str(&seg);
                }
                if self.peek().kind == TokenKind::Lt {
                    self.advance();
                    let mut args = Vec::new();
                    while !self.is_type_close() && self.peek().kind != TokenKind::Eof {
                        args.push(self.parse_type()?);
                        if self.pending_gt_span.is_none() && self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_type_gt()?;
                    Ok(Type::Generic { name, args })
                } else {
                    Ok(Type::Named(name))
                }
            }
            TokenKind::Actor
                if self.tokens.get(self.pos + 1).map(|t| &t.kind)
                    == Some(&TokenKind::ColonColon) =>
            {
                self.advance();
                let mut name = "actor".to_string();
                while self.peek().kind == TokenKind::ColonColon {
                    self.advance();
                    let (seg, _) = self.expect_ident_or_path_kw()?;
                    name.push_str("::");
                    name.push_str(&seg);
                }
                if self.peek().kind == TokenKind::Lt {
                    self.advance();
                    let mut args = Vec::new();
                    while !self.is_type_close() && self.peek().kind != TokenKind::Eof {
                        args.push(self.parse_type()?);
                        if self.pending_gt_span.is_none() && self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_type_gt()?;
                    Ok(Type::Generic { name, args })
                } else {
                    Ok(Type::Named(name))
                }
            }
            TokenKind::True => {
                self.advance();
                Ok(Type::Named("tik".to_string()))
            }
            _ => Err(ParseError::new(
                format!("Expected type name, found {:?}", tok.kind),
                tok.span,
            )),
        }
    }
    pub fn expect_ident(&mut self) -> Result<(String, Span), ParseError> {
        let tok = self.peek().clone();
        if let TokenKind::Ident(name) = tok.kind {
            self.advance();
            Ok((name, tok.span))
        } else {
            Err(ParseError::new(
                format!("Expected identifier, found {:?}", tok.kind),
                tok.span,
            ))
        }
    }

    fn expect_ident_or_path_kw(&mut self) -> Result<(String, Span), ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(name) => {
                self.advance();
                Ok((name, tok.span))
            }
            TokenKind::Actor => {
                self.advance();
                Ok(("actor".to_string(), tok.span))
            }
            _ => Err(ParseError::new(
                format!("Expected identifier, found {:?}", tok.kind),
                tok.span,
            )),
        }
    }

    fn parse_type_params(&mut self) -> Result<Vec<String>, ParseError> {
        let mut params = Vec::new();
        if self.peek().kind == TokenKind::Lt {
            self.advance();
            while !self.is_type_close() && self.peek().kind != TokenKind::Eof {
                let (tp, _) = self.expect_ident()?;
                params.push(tp);
                if self.pending_gt_span.is_none() && self.peek().kind == TokenKind::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
            self.expect_type_gt()?;
        }
        Ok(params)
    }

    fn parse_fn_params(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
            let mut is_mut = if self.peek().kind == TokenKind::Mut {
                self.advance();
                true
            } else {
                false
            };
            let mut is_linear = if self.peek().kind == TokenKind::Linear {
                self.advance();
                true
            } else {
                false
            };
            let (p_name, p_start) = self.expect_ident()?;
            let (ty, p_end) = if p_name == "self" && self.peek().kind != TokenKind::Colon {
                (Type::Named("Self".to_string()), p_start.end)
            } else {
                self.expect(TokenKind::Colon)?;
                if self.peek().kind == TokenKind::Mut {
                    self.advance();
                    is_mut = true;
                }
                let ty = self.parse_type()?;
                is_linear = is_linear || matches!(ty, Type::Linear(_));
                (ty, self.tokens[self.pos - 1].span.end)
            };
            let p_span = Span::new(p_start.start, p_end, p_start.line, p_start.col);
            params.push(Param {
                name: p_name,
                is_mut,
                is_linear,
                ty,
                span: p_span,
            });
            if self.peek().kind == TokenKind::Comma {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RParen)?;
        Ok(params)
    }

    fn parse_fn_item(&mut self, doc: Option<String>) -> Result<Function, ParseError> {
        let tok = self.peek().clone();
        let start_span = tok.span;
        let (name, type_params) = if matches!(tok.kind, TokenKind::Ani | TokenKind::Fn) {
            self.advance();
            let (name, _) = self.expect_ident()?;
            let type_params = self.parse_type_params()?;
            (name, type_params)
        } else {
            let (name, _) = self.expect_ident()?;
            let mut type_params = self.parse_type_params()?;
            self.expect(TokenKind::ColonColon)?;
            if type_params.is_empty() && self.peek().kind == TokenKind::Lt {
                type_params = self.parse_type_params()?;
            }
            (name, type_params)
        };
        let params = self.parse_fn_params()?;
        let ret_type = if matches!(self.peek().kind, TokenKind::Arrow | TokenKind::FatArrow) {
            self.advance();
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
        Ok(Function {
            name,
            type_params,
            params,
            ret_type,
            body,
            doc,
            span,
        })
    }

    fn parse_item(&mut self, items: &mut Vec<Item>) -> Result<(), ParseError> {
        let doc = self.take_doc_comments();
        if self.peek().kind != TokenKind::Eof {
            let tok = self.peek().clone();
            match tok.kind {
                TokenKind::AtMode => {
                    let start_span = tok.span;
                    self.advance(); // consume '@mode'
                    let (mode, end_span) = self.expect_ident()?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::ModePragma { mode, span });
                }
                TokenKind::Use => {
                    let start_span = tok.span;
                    self.advance(); // consume 'use'
                    let target = match self.peek().kind.clone() {
                        TokenKind::Str(path) => {
                            self.advance();
                            UseTarget::FilePath(path)
                        }
                        TokenKind::Ident(first) => {
                            self.advance();
                            let mut segs = vec![first];
                            while self.peek().kind == TokenKind::ColonColon {
                                self.advance();
                                let (seg, _) = self.expect_ident_or_path_kw()?;
                                segs.push(seg);
                            }
                            UseTarget::ModulePath(segs)
                        }
                        TokenKind::Actor => {
                            self.advance();
                            let mut segs = vec!["actor".to_string()];
                            while self.peek().kind == TokenKind::ColonColon {
                                self.advance();
                                let (seg, _) = self.expect_ident_or_path_kw()?;
                                segs.push(seg);
                            }
                            UseTarget::ModulePath(segs)
                        }
                        _ => {
                            return Err(ParseError::new(
                                format!("Expected import path or module after use, found {:?}", self.peek().kind),
                                self.peek().span,
                            ));
                        }
                    };
                    let alias = if self.peek().kind == TokenKind::As {
                        self.advance();
                        let (a, _) = self.expect_ident_or_path_kw()?;
                        Some(a)
                    } else {
                        None
                    };
                    let end_span = self.expect(TokenKind::Semicolon)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::Use(UseDecl {
                        target,
                        alias,
                        doc,
                        span,
                    }));
                }
                TokenKind::Const => {
                    let start_span = tok.span;
                    self.advance(); // consume 'canon'/'const'
                    let (name, _) = self.expect_ident()?;
                    let ty = if self.peek().kind == TokenKind::Colon {
                        self.advance();
                        Some(self.parse_type()?)
                    } else {
                        None
                    };
                    if matches!(self.peek().kind, TokenKind::Eq | TokenKind::BindImm) {
                        self.advance();
                    } else {
                        return Err(ParseError::new(
                            format!("Expected '=' or ':=' in canon declaration, found {:?}", self.peek().kind),
                            self.peek().span,
                        ));
                    }
                    let value = self.parse_expression_with_struct(Precedence::None, true)?;
                    let end_span = self.expect(TokenKind::Semicolon)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::Const(ConstDecl {
                        name,
                        ty,
                        value,
                        doc,
                        span,
                    }));
                }
                TokenKind::Type => {
                    let start_span = tok.span;
                    self.advance(); // consume 'axiom'/'type'
                    let (name, _) = self.expect_ident()?;
                    let type_params = self.parse_type_params()?;
                    self.expect(TokenKind::Eq)?;
                    let ty = self.parse_type()?;
                    let end_span = self.expect(TokenKind::Semicolon)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::TypeDecl(TypeDecl::Alias {
                        name,
                        type_params,
                        ty,
                        doc,
                        span,
                    }));
                }
                TokenKind::Struct => {
                    let start_span = tok.span;
                    self.advance(); // consume 'form'/'struct'
                    let (name, _) = self.expect_ident()?;
                    let type_params = self.parse_type_params()?;
                    self.expect(TokenKind::LBrace)?;
                    let mut fields = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        let _f_doc = self.take_doc_comments();
                        if self.peek().kind == TokenKind::RBrace {
                            break;
                        }
                        let (f_name, f_start) = self.expect_ident()?;
                        self.expect(TokenKind::Colon)?;
                        let ty = self.parse_type()?;
                        let f_span = Span::new(f_start.start, self.tokens[self.pos - 1].span.end, f_start.line, f_start.col);
                        fields.push(Field {
                            name: f_name,
                            ty,
                            span: f_span,
                        });
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        }
                    }
                    let end_span = self.expect(TokenKind::RBrace)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::TypeDecl(TypeDecl::Struct {
                        name,
                        type_params,
                        fields,
                        doc,
                        span,
                    }));
                }
                TokenKind::Enum => {
                    let start_span = tok.span;
                    self.advance(); // consume 'prism'/'enum'
                    let (name, _) = self.expect_ident()?;
                    let type_params = self.parse_type_params()?;
                    self.expect(TokenKind::LBrace)?;
                    let mut variants = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        let v_doc = self.take_doc_comments();
                        if self.peek().kind == TokenKind::RBrace {
                            break;
                        }
                        let (v_name, v_start) = self.expect_ident()?;
                        let mut fields = Vec::new();
                        if self.peek().kind == TokenKind::LParen {
                            self.advance();
                            while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                                fields.push(self.parse_type()?);
                                if self.peek().kind == TokenKind::Comma {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            self.expect(TokenKind::RParen)?;
                        }
                        let v_end = self.tokens[self.pos - 1].span.end;
                        variants.push(EnumVariant {
                            name: v_name,
                            fields,
                            doc: v_doc,
                            span: Span::new(v_start.start, v_end, v_start.line, v_start.col),
                        });
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        }
                    }
                    let end_span = self.expect(TokenKind::RBrace)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::TypeDecl(TypeDecl::Enum {
                        name,
                        type_params,
                        variants,
                        doc,
                        span,
                    }));
                }
                TokenKind::Impl => {
                    let start_span = tok.span;
                    self.advance(); // consume 'impl'
                    let type_params = self.parse_type_params()?;
                    if !matches!(self.peek().kind, TokenKind::Ident(_)) {
                        return Err(ParseError::new(
                            format!("Expected identifier, found {:?}", self.peek().kind),
                            self.peek().span,
                        ));
                    }
                    let target_span = self.peek().span;
                    let target = match self.parse_type()? {
                        Type::Named(name) | Type::Generic { name, .. } => name,
                        other => {
                            return Err(ParseError::new(
                                format!("Expected nominal type name in impl, found {:?}", other),
                                target_span,
                            ));
                        }
                    };
                    self.expect(TokenKind::LBrace)?;
                    let mut methods = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        let m_doc = self.take_doc_comments();
                        if self.peek().kind == TokenKind::RBrace {
                            break;
                        }
                        methods.push(self.parse_fn_item(m_doc)?);
                    }
                    let end_span = self.expect(TokenKind::RBrace)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::Impl(ImplBlock {
                        target,
                        type_params,
                        methods,
                        doc,
                        span,
                    }));
                }
                TokenKind::Ani | TokenKind::Fn => {
                    items.push(Item::Function(self.parse_fn_item(doc)?));
                }
                TokenKind::Ident(ref name)
                    if name == "test"
                        && matches!(
                            self.tokens.get(self.pos + 1).map(|t| &t.kind),
                            Some(TokenKind::ColonColon)
                        )
                        && matches!(
                            self.tokens.get(self.pos + 2).map(|t| &t.kind),
                            Some(TokenKind::Str(_))
                        ) =>
                {
                    let start_span = tok.span;
                    self.advance(); // consume 'test'
                    self.advance(); // consume '::'
                    let test_name = match self.advance().kind.clone() {
                        TokenKind::Str(s) => s,
                        _ => unreachable!(),
                    };
                    let body = self.parse_block()?;
                    let span = Span::new(
                        start_span.start,
                        body.span.end,
                        start_span.line,
                        start_span.col,
                    );
                    items.push(Item::Test(TestDecl {
                        name: test_name,
                        body,
                        doc,
                        span,
                    }));
                }
                TokenKind::Ident(_)
                    if matches!(
                        self.tokens.get(self.pos + 1).map(|t| &t.kind),
                        Some(TokenKind::ColonColon | TokenKind::Lt)
                    ) =>
                {
                    items.push(Item::Function(self.parse_fn_item(doc)?));
                }
                TokenKind::Actor => {
                    let start_span = tok.span;
                    self.advance(); // consume 'actor'
                    let (name, _) = self.expect_ident()?;
                    self.expect(TokenKind::LBrace)?;
                    let mut state = Vec::new();
                    let mut handlers = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        let _member_doc = self.take_doc_comments();
                        if self.peek().kind == TokenKind::RBrace {
                            break;
                        }
                        if self.peek().kind == TokenKind::Msg {
                            let msg_start = self.advance().span; // consume 'msg'
                            let (h_name, _) = self.expect_ident()?;
                            let h_params = self.parse_fn_params()?;
                            let body = if self.peek().kind == TokenKind::LBrace {
                                Some(self.parse_block()?)
                            } else {
                                None
                            };
                            let end_pos = body.as_ref().map(|b| b.span.end).unwrap_or(self.tokens[self.pos - 1].span.end);
                            let h_span = Span::new(msg_start.start, end_pos, msg_start.line, msg_start.col);
                            handlers.push(MsgHandler {
                                name: h_name,
                                params: h_params,
                                body,
                                span: h_span,
                            });
                        } else {
                            // Actor field: name: Type,
                            let (f_name, f_start) = self.expect_ident()?;
                            self.expect(TokenKind::Colon)?;
                            let ty = self.parse_type()?;
                            let f_span = Span::new(f_start.start, self.tokens[self.pos - 1].span.end, f_start.line, f_start.col);
                            state.push(Field {
                                name: f_name,
                                ty,
                                span: f_span,
                            });
                            if self.peek().kind == TokenKind::Comma {
                                self.advance();
                            }
                        }
                    }
                    let end_span = self.expect(TokenKind::RBrace)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::Actor(Actor {
                        name,
                        state,
                        handlers,
                        span,
                    }));
                }
                _ => {
                    return Err(ParseError::new(
                        format!("Unexpected top-level token: {:?}", tok.kind),
                        tok.span,
                    ));
                }
            }
        }

        Ok(())
    }

    fn first_non_doc_pos(&self, mut pos: usize) -> usize {
        while matches!(
            self.tokens.get(pos).map(|t| &t.kind),
            Some(TokenKind::DocComment(_))
        ) {
            pos += 1;
        }
        pos
    }

    fn looks_like_ident_fn_starter_at(&self, pos: usize) -> bool {
        if !matches!(self.tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Ident(_))) {
            return false;
        }
        match self.tokens.get(pos + 1).map(|t| &t.kind) {
            Some(TokenKind::ColonColon) => matches!(
                self.tokens.get(pos + 2).map(|t| &t.kind),
                Some(TokenKind::LParen | TokenKind::Lt | TokenKind::Str(_))
            ),
            Some(TokenKind::Lt) => {
                let mut idx = pos + 2;
                if !matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Ident(_))) {
                    return false;
                }
                idx += 1;
                while matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Comma)) {
                    idx += 1;
                    if matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Gt)) {
                        break;
                    }
                    if !matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Ident(_))) {
                        return false;
                    }
                    idx += 1;
                }
                matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Gt))
                    && matches!(
                        self.tokens.get(idx + 1).map(|t| &t.kind),
                        Some(TokenKind::ColonColon)
                    )
            }
            _ => false,
        }
    }

    fn is_unambiguous_top_level_starter_at(&self, pos: usize) -> bool {
        let is_actor_decl = matches!(self.tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Actor))
            && !matches!(
                self.tokens.get(pos + 1).map(|t| &t.kind),
                Some(TokenKind::ColonColon)
            );
        is_actor_decl
            || matches!(
                self.tokens.get(pos).map(|t| &t.kind),
                Some(
                    TokenKind::AtMode
                        | TokenKind::Use
                        | TokenKind::Type
                        | TokenKind::Struct
                        | TokenKind::Enum
                        | TokenKind::Impl
                        | TokenKind::Ani
                        | TokenKind::Fn
                )
            )
            || self.looks_like_ident_fn_starter_at(pos)
    }

    fn is_block_exit_starter(&self) -> bool {
        let pos = self.first_non_doc_pos(self.pos);
        self.is_unambiguous_top_level_starter_at(pos)
    }

    fn is_top_level_starter(&self) -> bool {
        let pos = self.first_non_doc_pos(self.pos);
        matches!(self.tokens.get(pos).map(|t| &t.kind), Some(TokenKind::Const))
            || self.is_unambiguous_top_level_starter_at(pos)
    }

    fn synchronize_top_level(&mut self, failed_pos: usize) {
        self.pending_gt_span = None;
        if self.pos == failed_pos && self.peek().kind != TokenKind::Eof {
            self.advance();
        }
        while self.peek().kind != TokenKind::Eof && !self.is_top_level_starter() {
            self.advance();
        }
    }

    fn synchronize_stmt(&mut self, failed_pos: usize) {
        self.pending_gt_span = None;
        if self.pos == failed_pos
            && !matches!(self.peek().kind, TokenKind::Eof | TokenKind::RBrace)
        {
            self.advance();
        }
        while self.peek().kind != TokenKind::Eof {
            match &self.peek().kind {
                TokenKind::Semicolon => {
                    self.advance();
                    return;
                }
                TokenKind::RBrace => return,
                TokenKind::Let
                | TokenKind::Const
                | TokenKind::Return
                | TokenKind::With
                | TokenKind::Region
                | TokenKind::If
                | TokenKind::Match
                | TokenKind::While
                | TokenKind::For
                | TokenKind::Break
                | TokenKind::Continue => return,
                TokenKind::Ident(_)
                    if matches!(
                        self.tokens.get(self.pos + 1).map(|t| &t.kind),
                        Some(TokenKind::BindImm | TokenKind::BindMut | TokenKind::Colon)
                    ) =>
                {
                    return;
                }
                _ if self.is_block_exit_starter() => return,
                _ => {
                    self.advance();
                }
            }
        }
    }

    pub fn parse_program(&mut self) -> Result<Program, ParseError> {
        let mut items = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            self.parse_item(&mut items)?;
        }
        Ok(Program { items })
    }

    pub fn parse_program_recovering(&mut self) -> (Program, Vec<ParseError>) {
        if self.tokens.is_empty() {
            return (Program { items: Vec::new() }, Vec::new());
        }
        self.recovering = true;
        self.errors.clear();
        let mut items = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            let before = self.pos;
            if let Err(e) = self.parse_item(&mut items) {
                self.errors.push(e);
                self.synchronize_top_level(before);
            }
        }
        self.recovering = false;
        (Program { items }, std::mem::take(&mut self.errors))
    }

    pub fn parse_repl_statements(&mut self) -> Result<Vec<Stmt>, ParseError> {
        if self.tokens.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmts = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            stmts.push(self.parse_statement()?);
        }
        Ok(stmts)
    }
}

pub fn parse_expr(tokens: &[Token]) -> Result<Expr, ParseError> {
    let mut parser = Parser::new(tokens);
    parser.parse_expression(Precedence::None)
}

pub fn parse_block(tokens: &[Token]) -> Result<Block, ParseError> {
    let mut parser = Parser::new(tokens);
    parser.parse_block()
}

pub fn parse(tokens: &[Token]) -> Result<Program, ParseError> {
    let mut parser = Parser::new(tokens);
    parser.parse_program()
}

pub fn parse_recovering(tokens: &[Token]) -> (Program, Vec<ParseError>) {
    let mut parser = Parser::new(tokens);
    parser.parse_program_recovering()
}

pub fn parse_repl_statements(tokens: &[Token]) -> Result<Vec<Stmt>, ParseError> {
    let mut parser = Parser::new(tokens);
    parser.parse_repl_statements()
}
