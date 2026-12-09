use obselete::{tokenize, TokenKind};

#[test]
fn test_tokenize_obselete_keywords() {
    let source = "fn let mut if else match return while for in type struct enum const true false @mode actor spawn send msg region comptime linear asm";
    let tokens = tokenize(source).expect("tokenization should succeed");
    
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Fn,
            TokenKind::Let,
            TokenKind::Mut,
            TokenKind::If,
            TokenKind::Else,
            TokenKind::Match,
            TokenKind::Return,
            TokenKind::While,
            TokenKind::For,
            TokenKind::In,
            TokenKind::Type,
            TokenKind::Struct,
            TokenKind::Enum,
            TokenKind::Const,
            TokenKind::True,
            TokenKind::False,
            TokenKind::AtMode,
            TokenKind::Actor,
            TokenKind::Spawn,
            TokenKind::Send,
            TokenKind::Msg,
            TokenKind::Region,
            TokenKind::Comptime,
            TokenKind::Linear,
            TokenKind::Asm,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn test_tokenize_operators_and_delimiters() {
    let source = "+ - * / % == != < <= > >= && || ! = -> => | :: ? . , : ; ( ) { } [ ]";
    let tokens = tokenize(source).expect("operators should tokenize cleanly");
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::Star,
            TokenKind::Slash,
            TokenKind::Percent,
            TokenKind::EqEq,
            TokenKind::BangEq,
            TokenKind::Lt,
            TokenKind::LtEq,
            TokenKind::Gt,
            TokenKind::GtEq,
            TokenKind::AmpAmp,
            TokenKind::PipePipe,
            TokenKind::Bang,
            TokenKind::Eq,
            TokenKind::Arrow,
            TokenKind::FatArrow,
            TokenKind::Pipe,
            TokenKind::ColonColon,
            TokenKind::Question,
            TokenKind::Dot,
            TokenKind::Comma,
            TokenKind::Colon,
            TokenKind::Semicolon,
            TokenKind::LParen,
            TokenKind::RParen,
            TokenKind::LBrace,
            TokenKind::RBrace,
            TokenKind::LBracket,
            TokenKind::RBracket,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn test_tokenize_comments_with_nesting() {
    let source = r#"
        let x = val; // This is a single line comment
        /* This is a multi-line
           /* nested block comment */
           still inside
        */
        actor MyActor;
    "#;
    let tokens = tokenize(source).expect("comments should be skipped cleanly");
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Let,
            TokenKind::Ident("x".into()),
            TokenKind::Eq,
            TokenKind::Ident("val".into()),
            TokenKind::Semicolon,
            TokenKind::Actor,
            TokenKind::Ident("MyActor".into()),
            TokenKind::Semicolon,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn test_unterminated_block_comment() {
    let source = "let x = /* unclosed comment";
    let err = tokenize(source).expect_err("should return error for unclosed block comment");
    assert_eq!(err.kind, obselete::LexErrorKind::UnterminatedBlockComment);
}

#[test]
fn test_tokenize_numbers_integers_and_floats() {
    let source = "42 0xFF 0b1010 1_000_000 42u64 3.14 1e-4 3.14f32";
    let tokens = tokenize(source).expect("numbers should tokenize cleanly");
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Int { raw: "42".into(), suffix: None },
            TokenKind::Int { raw: "0xFF".into(), suffix: None },
            TokenKind::Int { raw: "0b1010".into(), suffix: None },
            TokenKind::Int { raw: "1_000_000".into(), suffix: None },
            TokenKind::Int { raw: "42".into(), suffix: Some("u64".into()) },
            TokenKind::Float { raw: "3.14".into(), suffix: None },
            TokenKind::Float { raw: "1e-4".into(), suffix: None },
            TokenKind::Float { raw: "3.14".into(), suffix: Some("f32".into()) },
            TokenKind::Eof,
        ]
    );
}

#[test]
fn test_tokenize_strings_regular_and_raw() {
    let source = r#"
        "hello world"
        "escaped: \n\t\"\\"
        """multiline
raw string
with "quotes" inside"""
    "#;
    let tokens = tokenize(source).expect("strings should tokenize cleanly");
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Str("hello world".into()),
            TokenKind::Str("escaped: \n\t\"\\".into()),
            TokenKind::RawStr("multiline\nraw string\nwith \"quotes\" inside".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn test_unterminated_string_error() {
    let source = r#"let s = "unclosed string without newline"#;
    let err = tokenize(source).expect_err("should return error for unclosed string");
    assert_eq!(err.kind, obselete::LexErrorKind::UnterminatedString);
}

#[test]
fn test_tokenize_realistic_obselete_program() {
    let source = r#"
        // OBSELETE language stage 0 test
        @mode concurrent

        actor Worker {
            msg Work(data: linear Buffer)

            fn process(mut count: u64) -> bool {
                region arena {
                    let desc = "worker running";
                    if count > 0 {
                        count = count - 1;
                    }
                    asm {
                        "nop"
                    }
                }
                return true;
            }
        }
    "#;

    let tokens = tokenize(source).expect("realistic program should tokenize");
    assert!(tokens.len() > 20);
    assert_eq!(tokens[0].kind, TokenKind::AtMode);
    assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);

    // Verify spans are monotonically increasing
    for window in tokens.windows(2) {
        assert!(window[0].span.end <= window[1].span.start || window[1].kind == TokenKind::Eof);
    }
}

#[test]
fn test_lex_m2_keywords_operators_and_doc_comments() {
    let source = r#"
        /// Doc line 1
        //// Banner comment (ignored)
        // Regular comment (ignored)
        use import break continue impl
        .. += -= *= /= %= & | ^ <<
        spin scan over canon axiom form prism dhar
        0x7fff_ffff 0b1010 0o77
    "#;
    let tokens = tokenize(source).expect("M2 tokens should lex cleanly");
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::DocComment("Doc line 1".into()),
            TokenKind::Use,
            TokenKind::Use,
            TokenKind::Break,
            TokenKind::Continue,
            TokenKind::Impl,
            TokenKind::DotDot,
            TokenKind::PlusEq,
            TokenKind::MinusEq,
            TokenKind::StarEq,
            TokenKind::SlashEq,
            TokenKind::PercentEq,
            TokenKind::Amp,
            TokenKind::Pipe,
            TokenKind::Caret,
            TokenKind::Shl,
            TokenKind::While,
            TokenKind::For,
            TokenKind::In,
            TokenKind::Const,
            TokenKind::Type,
            TokenKind::Struct,
            TokenKind::Enum,
            TokenKind::Ident("dhar".into()),
            TokenKind::Int { raw: "0x7fff_ffff".into(), suffix: None },
            TokenKind::Int { raw: "0b1010".into(), suffix: None },
            TokenKind::Int { raw: "0o77".into(), suffix: None },
            TokenKind::Eof,
        ]
    );
}

#[test]
fn test_lex_range_dotdot_after_int() {
    let tokens = tokenize("1..6 0..10 3.14..6.28").expect("range expressions should lex cleanly");
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Int { raw: "1".into(), suffix: None },
            TokenKind::DotDot,
            TokenKind::Int { raw: "6".into(), suffix: None },
            TokenKind::Int { raw: "0".into(), suffix: None },
            TokenKind::DotDot,
            TokenKind::Int { raw: "10".into(), suffix: None },
            TokenKind::Float { raw: "3.14".into(), suffix: None },
            TokenKind::DotDot,
            TokenKind::Float { raw: "6.28".into(), suffix: None },
            TokenKind::Eof,
        ]
    );
}

#[test]
fn test_lex_leading_utf8_bom_and_mid_file_bom() {
    let src = "\u{FEFF}apex :: () => quant { out 0; }";
    let tokens_strict = tokenize(src).expect("leading BOM should be stripped cleanly");
    let (tokens_all, lex_errs) = obselete::lexer::tokenize_all(src);
    assert!(lex_errs.is_empty(), "expected 0 lex errors, got {:?}", lex_errs);
    assert_eq!(tokens_strict, tokens_all);
    assert_eq!(tokens_strict[0].kind, TokenKind::Ident("apex".into()));
    assert_eq!(tokens_strict[0].span.line, 1);
    assert_eq!(tokens_strict[0].span.col, 1);
    assert_eq!(&src[tokens_strict[0].span.start..tokens_strict[0].span.end], "apex");
    assert_eq!(
        obselete::diagnostics::span_positions(Some(src), tokens_strict[0].span),
        (1, 1, 1, 5)
    );

    let bom_only = tokenize("\u{FEFF}").expect("BOM-only file should lex as Eof");
    assert_eq!(bom_only.len(), 1);
    assert_eq!(bom_only[0].kind, TokenKind::Eof);

    let err = tokenize("x := 1;\u{FEFF}y := 2;").expect_err("mid-file BOM should still error");
    assert_eq!(
        err.kind,
        obselete::lexer::LexErrorKind::UnexpectedChar('\u{FEFF}')
    );
}

#[test]
fn t5_lex_01_suffixed_hex_binary_octal_literals() {
    let src = "0x10u64 0b101i64 0o17u64 0xffi32";
    let toks = tokenize(src).expect("suffixed radix literals must lex");
    assert_eq!(
        toks[0].kind,
        TokenKind::Int {
            raw: "0x10".into(),
            suffix: Some("u64".into())
        }
    );
    assert_eq!(
        toks[1].kind,
        TokenKind::Int {
            raw: "0b101".into(),
            suffix: Some("i64".into())
        }
    );
    assert_eq!(
        toks[2].kind,
        TokenKind::Int {
            raw: "0o17".into(),
            suffix: Some("u64".into())
        }
    );
    assert_eq!(
        toks[3].kind,
        TokenKind::Int {
            raw: "0xff".into(),
            suffix: Some("i32".into())
        }
    );
}

#[test]
fn t5_lex_02_utf8_bom_multibyte_emoji_span_columns() {
    let src = "\u{FEFF}// 🚀\ns := \"🦀\"; x := 42;";
    let toks = tokenize(src).expect("lexing BOM + emoji source failed");
    let x_tok = toks
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Ident(n) if n == "x"))
        .expect("find ident x");
    let (sl, sc, el, ec) = obselete::diagnostics::span_positions(Some(src), x_tok.span);
    assert_eq!((sl, el), (2, 2));
    assert_eq!(ec, sc + 1);
    assert_eq!(&src[x_tok.span.start..x_tok.span.end], "x");
}
