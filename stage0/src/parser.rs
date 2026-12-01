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
    Assignment, // =
    Pipe,       // >>
    Or,         // ||
    And,        // &&
    Equality,   // == !=
    Comparison, // < <= > >=
    Term,       // + -
    Factor,     // * / %
    Unary,      // ! -
    Call,       // . ()
}

pub struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0 }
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

    fn token_precedence(kind: &TokenKind) -> Precedence {
        match kind {
            TokenKind::Eq => Precedence::Assignment,
            TokenKind::PipeConsume => Precedence::Pipe,
            TokenKind::PipePipe => Precedence::Or,
            TokenKind::AmpAmp => Precedence::And,
            TokenKind::EqEq | TokenKind::BangEq => Precedence::Equality,
            TokenKind::Lt | TokenKind::LtEq | TokenKind::Gt | TokenKind::GtEq => Precedence::Comparison,
            TokenKind::Plus | TokenKind::Minus => Precedence::Term,
            TokenKind::Star | TokenKind::Slash | TokenKind::Percent => Precedence::Factor,
            TokenKind::Dot | TokenKind::LParen => Precedence::Call,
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
                self.advance();
                Ok(Expr::new(ExprKind::Ident(name), tok.span))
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
                let expr = self.parse_expression(Precedence::None)?;
                let end_span = self.expect(TokenKind::RParen)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Expr::new(expr.kind, span))
            }
            TokenKind::If => {
                let start_span = tok.span;
                self.advance(); // consume 'if'
                let cond = self.parse_expression(Precedence::None)?;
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
                let target = self.parse_expression(Precedence::None)?;
                self.expect(TokenKind::LBrace)?;
                let mut arms = Vec::new();
                while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                    let pattern = self.parse_expression(Precedence::None)?;
                    self.expect(TokenKind::FatArrow)?;
                    let body = self.parse_expression(Precedence::None)?;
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
                let target = self.parse_expression(Precedence::None)?;
                self.expect(TokenKind::Comma)?;
                let msg = self.parse_expression(Precedence::None)?;
                let span = Span::new(start_span.start, msg.span.end, start_span.line, start_span.col);
                Ok(Expr::new(
                    ExprKind::Send {
                        target: Box::new(target),
                        msg: Box::new(msg),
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
                            args.push(self.parse_expression(Precedence::None)?);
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
                        args.push(self.parse_expression(Precedence::None)?);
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
            TokenKind::PipeConsume => {
                self.advance(); // consume '>>'
                let right = self.parse_expression(Precedence::Pipe)?;
                let span = Span::new(left.span.start, right.span.end, left.span.line, left.span.col);
                Ok(Expr::new(
                    ExprKind::Call {
                        callee: Box::new(right),
                        args: vec![left],
                    },
                    span,
                ))
            }
            _ => {
                let op = match tok.kind {
                    TokenKind::Plus => BinaryOp::Add,
                    TokenKind::Minus => BinaryOp::Sub,
                    TokenKind::Star => BinaryOp::Mul,
                    TokenKind::Slash => BinaryOp::Div,
                    TokenKind::Percent => BinaryOp::Rem,
                    TokenKind::EqEq => BinaryOp::Eq,
                    TokenKind::BangEq => BinaryOp::NotEq,
                    TokenKind::Lt => BinaryOp::Lt,
                    TokenKind::LtEq => BinaryOp::LtEq,
                    TokenKind::Gt => BinaryOp::Gt,
                    TokenKind::GtEq => BinaryOp::GtEq,
                    TokenKind::AmpAmp => BinaryOp::And,
                    TokenKind::PipePipe => BinaryOp::Or,
                    TokenKind::Eq => BinaryOp::Assign,
                    _ => {
                        return Err(ParseError::new(
                            format!("Unexpected infix token: {:?}", tok.kind),
                            tok.span,
                        ));
                    }
                };

                self.advance();
                let prec = Self::token_precedence(&tok.kind);
                let right = self.parse_expression(prec)?;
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

        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            stmts.push(self.parse_statement()?);
        }

        let end_span = self.expect(TokenKind::RBrace)?;
        let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
        Ok(Block { stmts, span })
    }

    pub fn parse_statement(&mut self) -> Result<Stmt, ParseError> {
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
                    Some(self.parse_expression(Precedence::None)?)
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
                let value = Some(self.parse_expression(Precedence::None)?);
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
                let value = Some(self.parse_expression(Precedence::None)?);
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
                    Some(self.parse_expression(Precedence::None)?)
                } else {
                    None
                };
                let end_span = self.expect(TokenKind::Semicolon)?;
                let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                Ok(Stmt::Return { value, span })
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
                let expr = self.parse_expression(Precedence::None)?;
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
            TokenKind::Ident(name) => {
                self.advance();
                Ok(Type::Named(name))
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

    pub fn parse_program(&mut self) -> Result<Program, ParseError> {
        let mut items = Vec::new();

        while self.peek().kind != TokenKind::Eof {
            let tok = self.peek().clone();
            match tok.kind {
                TokenKind::AtMode => {
                    let start_span = tok.span;
                    self.advance(); // consume '@mode'
                    let (mode, end_span) = self.expect_ident()?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::ModePragma { mode, span });
                }
                TokenKind::Struct => {
                    let start_span = tok.span;
                    self.advance(); // consume 'struct'
                    let (name, _) = self.expect_ident()?;
                    self.expect(TokenKind::LBrace)?;
                    let mut fields = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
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
                    items.push(Item::TypeDecl(TypeDecl::Struct { name, fields, span }));
                }
                TokenKind::Enum => {
                    let start_span = tok.span;
                    self.advance(); // consume 'enum'
                    let (name, _) = self.expect_ident()?;
                    self.expect(TokenKind::LBrace)?;
                    let mut variants = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        let (v_name, _) = self.expect_ident()?;
                        variants.push(v_name);
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        }
                    }
                    let end_span = self.expect(TokenKind::RBrace)?;
                    let span = Span::new(start_span.start, end_span.end, start_span.line, start_span.col);
                    items.push(Item::TypeDecl(TypeDecl::Enum { name, variants, span }));
                }
                TokenKind::Ani | TokenKind::Fn => {
                    let start_span = tok.span;
                    self.advance(); // consume 'ani' or 'fn'
                    let (name, _) = self.expect_ident()?;
                    self.expect(TokenKind::LParen)?;
                    let mut params = Vec::new();
                    while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                        let is_mut = if self.peek().kind == TokenKind::Mut {
                            self.advance();
                            true
                        } else {
                            false
                        };
                        let is_linear = if self.peek().kind == TokenKind::Linear {
                            self.advance();
                            true
                        } else {
                            false
                        };
                        let (p_name, p_start) = self.expect_ident()?;
                        self.expect(TokenKind::Colon)?;
                        let ty = self.parse_type()?;
                        let is_linear = is_linear || matches!(ty, Type::Linear(_));
                        let p_span = Span::new(p_start.start, self.tokens[self.pos - 1].span.end, p_start.line, p_start.col);
                        params.push(Param {
                            name: p_name,
                            is_mut,
                            is_linear,
                            ty,
                            span: p_span,
                        });
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        }
                    }
                    self.expect(TokenKind::RParen)?;
                    let ret_type = if self.peek().kind == TokenKind::Arrow {
                        self.advance();
                        Some(self.parse_type()?)
                    } else {
                        None
                    };
                    let body = self.parse_block()?;
                    let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
                    items.push(Item::Function(Function {
                        name,
                        params,
                        ret_type,
                        body,
                        span,
                    }));
                }
                TokenKind::Ident(name)
                    if matches!(
                        self.tokens.get(self.pos + 1).map(|t| &t.kind),
                        Some(TokenKind::ColonColon)
                    ) =>
                {
                    let start_span = tok.span;
                    self.advance(); // consume name
                    self.advance(); // consume '::'
                    self.expect(TokenKind::LParen)?;
                    let mut params = Vec::new();
                    while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                        let is_mut = if self.peek().kind == TokenKind::Mut {
                            self.advance();
                            true
                        } else {
                            false
                        };
                        let is_linear = if self.peek().kind == TokenKind::Linear {
                            self.advance();
                            true
                        } else {
                            false
                        };
                        let (p_name, p_start) = self.expect_ident()?;
                        self.expect(TokenKind::Colon)?;
                        let ty = self.parse_type()?;
                        let is_linear = is_linear || matches!(ty, Type::Linear(_));
                        let p_span = Span::new(p_start.start, self.tokens[self.pos - 1].span.end, p_start.line, p_start.col);
                        params.push(Param {
                            name: p_name,
                            is_mut,
                            is_linear,
                            ty,
                            span: p_span,
                        });
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        }
                    }
                    self.expect(TokenKind::RParen)?;
                    let ret_type = if matches!(self.peek().kind, TokenKind::Arrow | TokenKind::FatArrow) {
                        self.advance();
                        Some(self.parse_type()?)
                    } else {
                        None
                    };
                    let body = self.parse_block()?;
                    let span = Span::new(start_span.start, body.span.end, start_span.line, start_span.col);
                    items.push(Item::Function(Function {
                        name,
                        params,
                        ret_type,
                        body,
                        span,
                    }));
                }
                TokenKind::Actor => {
                    let start_span = tok.span;
                    self.advance(); // consume 'actor'
                    let (name, _) = self.expect_ident()?;
                    self.expect(TokenKind::LBrace)?;
                    let mut state = Vec::new();
                    let mut handlers = Vec::new();
                    while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                        if self.peek().kind == TokenKind::Msg {
                            let msg_start = self.advance().span; // consume 'msg'
                            let (h_name, _) = self.expect_ident()?;
                            self.expect(TokenKind::LParen)?;
                            let mut h_params = Vec::new();
                            while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                                let is_mut = if self.peek().kind == TokenKind::Mut {
                                    self.advance();
                                    true
                                } else {
                                    false
                                };
                                let is_linear = if self.peek().kind == TokenKind::Linear {
                                    self.advance();
                                    true
                                } else {
                                    false
                                };
                                let (p_name, p_start) = self.expect_ident()?;
                                self.expect(TokenKind::Colon)?;
                                let ty = self.parse_type()?;
                                let is_linear = is_linear || matches!(ty, Type::Linear(_));
                                let p_span = Span::new(p_start.start, self.tokens[self.pos - 1].span.end, p_start.line, p_start.col);
                                h_params.push(Param {
                                    name: p_name,
                                    is_mut,
                                    is_linear,
                                    ty,
                                    span: p_span,
                                });
                                if self.peek().kind == TokenKind::Comma {
                                    self.advance();
                                }
                            }
                            self.expect(TokenKind::RParen)?;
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

        Ok(Program { items })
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
