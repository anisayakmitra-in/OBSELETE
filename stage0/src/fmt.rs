use crate::diagnostics::{envelope_to_json, Diagnostic, Severity};
use crate::json::JsonValue;
use crate::lexer::tokenize_all;
use crate::parser::parse_recovering;
use crate::token::TokenKind;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
enum FmtItem {
    LineComment {
        text: String,
        inline: bool,
        blank_before: usize,
    },
    DocComment {
        text: String,
        blank_before: usize,
    },
    BlockComment {
        text: String,
        inline: bool,
        blank_before: usize,
        newline_after: bool,
    },
    Tok {
        kind: TokenKind,
        text: String,
        blank_before: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BraceKind {
    Block,
    InlineStruct,
}

fn scan_trivia_gap(gap: &str, items: &mut Vec<FmtItem>, mut blank_lines: usize) -> usize {
    let bytes = gap.as_bytes();
    let mut i = 0;
    let mut saw_newline = false;
    let mut newlines_in_run = 0usize;
    let mut just_pushed_block_comment = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b' ' || b == b'\t' {
            i += 1;
            continue;
        }
        if b == b'\n' {
            if just_pushed_block_comment
                && let Some(FmtItem::BlockComment { newline_after, .. }) = items.last_mut()
            {
                *newline_after = true;
            }
            saw_newline = true;
            newlines_in_run += 1;
            if newlines_in_run >= 2 {
                blank_lines = blank_lines.saturating_add(1);
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            let text = gap[start..i].trim_end().to_string();
            let inline = !saw_newline && !items.is_empty();
            items.push(FmtItem::LineComment {
                text,
                inline,
                blank_before: blank_lines,
            });
            blank_lines = 0;
            newlines_in_run = 0;
            saw_newline = false;
            just_pushed_block_comment = false;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start = i;
            let mut depth = 1usize;
            i += 2;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let text = gap[start..i].to_string();
            let inline = !saw_newline && !items.is_empty();
            items.push(FmtItem::BlockComment {
                text,
                inline,
                blank_before: blank_lines,
                newline_after: false,
            });
            blank_lines = 0;
            newlines_in_run = 0;
            saw_newline = false;
            just_pushed_block_comment = true;
            continue;
        }
        i += 1;
    }

    if saw_newline {
        blank_lines
    } else {
        0
    }
}

fn count_newlines_only(gap: &str) -> usize {
    let mut nl = 0usize;
    for &b in gap.as_bytes() {
        if b == b'\n' {
            nl += 1;
        }
    }
    nl.saturating_sub(1)
}

fn build_fmt_items(norm_src: &str, tokens: &[crate::token::Token]) -> Vec<FmtItem> {
    let mut items = Vec::new();
    let mut prev_end = 0usize;

    for tok in tokens {
        if tok.kind == TokenKind::Eof {
            break;
        }
        let start = tok.span.start.min(norm_src.len());
        let end = tok.span.end.min(norm_src.len());
        let gap = &norm_src[prev_end..start];
        let initial_blank = if prev_end == 0 {
            count_newlines_only(gap)
        } else {
            0
        };
        let trailing_blank = scan_trivia_gap(gap, &mut items, initial_blank);
        let blank_before = if gap.contains("//") || gap.contains("/*") {
            trailing_blank
        } else {
            count_newlines_only(gap)
        };

        let raw = norm_src[start..end].to_string();
        match tok.kind {
            TokenKind::DocComment(_) => {
                items.push(FmtItem::DocComment {
                    text: raw.trim_end().to_string(),
                    blank_before,
                });
            }
            _ => {
                items.push(FmtItem::Tok {
                    kind: tok.kind.clone(),
                    text: raw,
                    blank_before,
                });
            }
        }
        prev_end = end;
    }

    if prev_end < norm_src.len() {
        scan_trivia_gap(&norm_src[prev_end..], &mut items, 0);
    }

    items
}

fn next_tok_kind(items: &[FmtItem], from: usize) -> Option<&TokenKind> {
    for item in &items[from..] {
        if let FmtItem::Tok { kind, .. } = item {
            return Some(kind);
        }
    }
    None
}

fn is_inline_struct_open(items: &[FmtItem], open_idx: usize, prev_tok: Option<&TokenKind>, in_ctrl_header: bool, indent: usize) -> bool {
    if in_ctrl_header {
        return false;
    }
    if !matches!(prev_tok, Some(TokenKind::Ident(_))) {
        return false;
    }
    // At indent == 0, `form Foo {` or `impl Foo {` or `actor Foo {` are type bodies, not struct literals.
    if indent == 0 {
        return false;
    }
    let mut depth = 0usize;
    for item in &items[open_idx..] {
        match item {
            FmtItem::LineComment { .. } | FmtItem::DocComment { .. } | FmtItem::BlockComment { .. } => {
                return false;
            }
            FmtItem::Tok {
                kind, blank_before, ..
            } => {
                if *blank_before > 0 {
                    return false;
                }
                match kind {
                    TokenKind::LBrace => {
                        depth += 1;
                        if depth > 1 {
                            return false;
                        }
                    }
                    TokenKind::RBrace => {
                        return true;
                    }
                    TokenKind::Semicolon => return false,
                    _ => {}
                }
            }
        }
    }
    false
}

fn is_generic_open(items: &[FmtItem], lt_idx: usize, prev_tok: Option<&TokenKind>, after_type_sigil: bool, generic_depth: usize) -> bool {
    if !matches!(prev_tok, Some(TokenKind::Ident(_) | TokenKind::Impl)) {
        return false;
    }
    if matches!(prev_tok, Some(TokenKind::Impl)) || after_type_sigil || generic_depth > 0 {
        // Check that balanced <...> contains only type tokens
        let mut depth = 0usize;
        for item in &items[lt_idx..] {
            let FmtItem::Tok { kind, .. } = item else {
                continue;
            };
            match kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return true;
                    }
                }
                TokenKind::Ident(_)
                | TokenKind::ColonColon
                | TokenKind::Comma
                | TokenKind::At
                | TokenKind::LParen
                | TokenKind::RParen
                | TokenKind::Fn
                | TokenKind::FatArrow => {}
                _ => return false,
            }
        }
        return false;
    }
    // Check `fn_name<T> :: (...)`
    if matches!(prev_tok, Some(TokenKind::Ident(_))) {
        let mut depth = 0usize;
        for (offset, item) in items[lt_idx..].iter().enumerate() {
            let FmtItem::Tok { kind, .. } = item else {
                continue;
            };
            match kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return matches!(
                            next_tok_kind(items, lt_idx + offset + 1),
                            Some(TokenKind::ColonColon)
                        );
                    }
                }
                TokenKind::Ident(_) | TokenKind::Comma => {}
                _ => return false,
            }
        }
    }
    false
}

fn is_unary_minus_prev(prev: Option<&TokenKind>) -> bool {
    matches!(
        prev,
        None
            | Some(
                TokenKind::LParen
                    | TokenKind::LBracket
                    | TokenKind::LBrace
                    | TokenKind::Comma
                    | TokenKind::Semicolon
                    | TokenKind::Colon
                    | TokenKind::BindImm
                    | TokenKind::BindMut
                    | TokenKind::Eq
                    | TokenKind::FatArrow
                    | TokenKind::Arrow
                    | TokenKind::PlusEq
                    | TokenKind::MinusEq
                    | TokenKind::StarEq
                    | TokenKind::SlashEq
                    | TokenKind::PercentEq
                    | TokenKind::EqEq
                    | TokenKind::BangEq
                    | TokenKind::Lt
                    | TokenKind::LtEq
                    | TokenKind::Gt
                    | TokenKind::GtEq
                    | TokenKind::AmpAmp
                    | TokenKind::PipePipe
                    | TokenKind::Plus
                    | TokenKind::Minus
                    | TokenKind::Star
                    | TokenKind::Slash
                    | TokenKind::Percent
                    | TokenKind::Amp
                    | TokenKind::Pipe
                    | TokenKind::Caret
                    | TokenKind::Shl
                    | TokenKind::PipeConsume
                    | TokenKind::DotDot
                    | TokenKind::Return
                    | TokenKind::If
                    | TokenKind::While
                    | TokenKind::Match
                    | TokenKind::In
            )
    )
}

fn needs_space_before_paren(prev: Option<&TokenKind>) -> bool {
    matches!(
        prev,
        Some(
            TokenKind::If
                | TokenKind::While
                | TokenKind::For
                | TokenKind::In
                | TokenKind::Match
                | TokenKind::Return
                | TokenKind::With
                | TokenKind::As
                | TokenKind::Else
                | TokenKind::Eq
                | TokenKind::BindImm
                | TokenKind::BindMut
                | TokenKind::FatArrow
                | TokenKind::Arrow
                | TokenKind::PlusEq
                | TokenKind::MinusEq
                | TokenKind::StarEq
                | TokenKind::SlashEq
                | TokenKind::PercentEq
                | TokenKind::EqEq
                | TokenKind::BangEq
                | TokenKind::Lt
                | TokenKind::LtEq
                | TokenKind::Gt
                | TokenKind::GtEq
                | TokenKind::AmpAmp
                | TokenKind::PipePipe
                | TokenKind::Plus
                | TokenKind::Minus
                | TokenKind::Star
                | TokenKind::Slash
                | TokenKind::Percent
                | TokenKind::Amp
                | TokenKind::Pipe
                | TokenKind::Caret
                | TokenKind::Shl
                | TokenKind::PipeConsume
                | TokenKind::Comma
                | TokenKind::Colon
                | TokenKind::ColonColon
        )
    )
}

pub fn format_source(source: &str) -> Result<String, Vec<Diagnostic>> {
    format_source_with_path("<input>", source)
}

pub fn format_source_with_path(file: &str, source: &str) -> Result<String, Vec<Diagnostic>> {
    let norm = source.replace("\r\n", "\n");
    let (tokens, lex_errs) = tokenize_all(&norm);
    if !lex_errs.is_empty() {
        return Err(lex_errs
            .iter()
            .map(|e| Diagnostic::from_lex_error(file, &norm, e))
            .collect());
    }
    let (_prog, parse_errs) = parse_recovering(&tokens);
    if !parse_errs.is_empty() {
        return Err(parse_errs
            .iter()
            .map(|e| Diagnostic::from_parse_error(file, &norm, e))
            .collect());
    }

    let items = build_fmt_items(&norm, &tokens);
    let mut out = String::with_capacity(norm.len() + 64);
    let mut indent = 0usize;
    let mut at_line_start = true;
    let mut prev_tok: Option<TokenKind> = None;
    let mut prev_was_unary_sign = false;
    let mut prev_was_generic_open = false;
    let mut prev_was_decl_colon_colon = false;
    let mut prev_was_use = false;
    let mut in_use_stmt = false;
    let mut in_ctrl_header = false;
    let mut after_type_sigil = false;
    let mut generic_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut in_closure_params = false;
    let mut brace_stack: Vec<BraceKind> = Vec::new();
    let mut pending_top_blank = false;

    let push_indent = |out: &mut String, indent: usize, at_line_start: &mut bool| {
        if *at_line_start {
            for _ in 0..indent {
                out.push_str("    ");
            }
            *at_line_start = false;
        }
    };

    let push_newline = |out: &mut String, at_line_start: &mut bool| {
        while out.ends_with(' ') {
            out.pop();
        }
        if !out.ends_with('\n') {
            out.push('\n');
        }
        *at_line_start = true;
    };

    for idx in 0..items.len() {
        match &items[idx] {
            FmtItem::LineComment {
                text,
                inline,
                blank_before,
            } => {
                if *inline && !at_line_start {
                    out.push(' ');
                    out.push_str(text);
                    push_newline(&mut out, &mut at_line_start);
                } else {
                    if indent == 0 && pending_top_blank && *blank_before > 0 {
                        out.push('\n');
                        pending_top_blank = false;
                    } else if !out.is_empty() && *blank_before > 0 && at_line_start && !out.ends_with("\n\n") {
                        out.push('\n');
                    }
                    push_indent(&mut out, indent, &mut at_line_start);
                    out.push_str(text);
                    push_newline(&mut out, &mut at_line_start);
                }
            }
            FmtItem::DocComment { text, blank_before } => {
                if indent == 0 && pending_top_blank {
                    out.push('\n');
                    pending_top_blank = false;
                } else if !out.is_empty() && *blank_before > 0 && at_line_start && !out.ends_with("\n\n") {
                    out.push('\n');
                }
                push_indent(&mut out, indent, &mut at_line_start);
                out.push_str(text);
                push_newline(&mut out, &mut at_line_start);
            }
            FmtItem::BlockComment {
                text,
                inline,
                blank_before,
                newline_after,
            } => {
                if *inline && !at_line_start {
                    out.push(' ');
                    out.push_str(text);
                    if *newline_after {
                        push_newline(&mut out, &mut at_line_start);
                    }
                } else {
                    if indent == 0 && pending_top_blank && *blank_before > 0 {
                        out.push('\n');
                        pending_top_blank = false;
                    } else if !out.is_empty() && *blank_before > 0 && at_line_start && !out.ends_with("\n\n") {
                        out.push('\n');
                    }
                    push_indent(&mut out, indent, &mut at_line_start);
                    out.push_str(text);
                    if *newline_after
                        || !matches!(
                            items.get(idx + 1),
                            Some(FmtItem::Tok { blank_before: 0, .. })
                        )
                    {
                        push_newline(&mut out, &mut at_line_start);
                    } else if matches!(items.get(idx + 1), Some(FmtItem::Tok { .. })) {
                        out.push(' ');
                    }
                }
            }
            FmtItem::Tok {
                kind,
                text,
                blank_before,
            } => {
                if indent == 0 && at_line_start && pending_top_blank {
                    let is_use = matches!(kind, TokenKind::Use);
                    if !(prev_was_use && is_use) {
                        out.push('\n');
                    }
                    pending_top_blank = false;
                } else if !out.is_empty()
                    && *blank_before > 0
                    && at_line_start
                    && !out.ends_with("\n\n")
                    && indent > 0
                {
                    out.push('\n');
                }

                if matches!(kind, TokenKind::RBrace) {
                    let bkind = brace_stack.pop().unwrap_or(BraceKind::Block);
                    if bkind == BraceKind::InlineStruct {
                        out.push_str(" }");
                    } else {
                        if !at_line_start {
                            push_newline(&mut out, &mut at_line_start);
                        }
                        indent = indent.saturating_sub(1);
                        push_indent(&mut out, indent, &mut at_line_start);
                        out.push('}');
                        let nxt = next_tok_kind(&items, idx + 1);
                        if matches!(nxt, Some(TokenKind::Else)) {
                            out.push(' ');
                        } else if !matches!(
                            nxt,
                            Some(
                                TokenKind::Semicolon
                                    | TokenKind::Comma
                                    | TokenKind::RParen
                                    | TokenKind::RBracket
                                    | TokenKind::Dot
                                    | TokenKind::Question
                            )
                        ) {
                            push_newline(&mut out, &mut at_line_start);
                            if indent == 0 {
                                pending_top_blank = true;
                            }
                        }
                    }
                    prev_tok = Some(kind.clone());
                    prev_was_unary_sign = false;
                    prev_was_generic_open = false;
                    prev_was_decl_colon_colon = false;
                    after_type_sigil = false;
                    continue;
                }

                if matches!(kind, TokenKind::LBrace) {
                    let is_inline = is_inline_struct_open(
                        &items,
                        idx,
                        prev_tok.as_ref(),
                        in_ctrl_header,
                        indent,
                    );
                    in_ctrl_header = false;
                    after_type_sigil = false;
                    if !at_line_start
                        && !out.ends_with(' ')
                        && !out.ends_with('(')
                        && !out.ends_with('[')
                    {
                        out.push(' ');
                    }
                    push_indent(&mut out, indent, &mut at_line_start);
                    out.push('{');
                    if is_inline {
                        brace_stack.push(BraceKind::InlineStruct);
                        if !matches!(next_tok_kind(&items, idx + 1), Some(TokenKind::RBrace)) {
                            out.push(' ');
                        }
                    } else {
                        brace_stack.push(BraceKind::Block);
                        indent += 1;
                        if matches!(next_tok_kind(&items, idx + 1), Some(TokenKind::RBrace)) {
                            // Empty block `{}`
                        } else {
                            push_newline(&mut out, &mut at_line_start);
                        }
                    }
                    prev_tok = Some(kind.clone());
                    prev_was_unary_sign = false;
                    prev_was_generic_open = false;
                    prev_was_decl_colon_colon = false;
                    continue;
                }

                if matches!(kind, TokenKind::Use) {
                    in_use_stmt = true;
                }
                if matches!(
                    kind,
                    TokenKind::If
                        | TokenKind::While
                        | TokenKind::For
                        | TokenKind::Match
                        | TokenKind::With
                        | TokenKind::Region
                ) {
                    in_ctrl_header = true;
                }

                let mut is_unary = false;
                let mut is_gen_open = false;
                let mut is_gen_close = false;
                let mut is_decl_cc = false;
                let mut is_closure_pipe = false;

                match kind {
                    TokenKind::Minus | TokenKind::Bang => {
                        if matches!(kind, TokenKind::Bang) || is_unary_minus_prev(prev_tok.as_ref()) {
                            is_unary = true;
                        }
                    }
                    TokenKind::Lt => {
                        if is_generic_open(
                            &items,
                            idx,
                            prev_tok.as_ref(),
                            after_type_sigil,
                            generic_depth,
                        ) {
                            is_gen_open = true;
                            generic_depth += 1;
                        }
                    }
                    TokenKind::Gt if generic_depth > 0 => {
                        is_gen_close = true;
                        generic_depth -= 1;
                    }
                    TokenKind::ColonColon => {
                        let nxt = next_tok_kind(&items, idx + 1);
                        let is_decl = !in_use_stmt
                            && (indent == 0
                                || matches!(
                                    nxt,
                                    Some(TokenKind::LParen | TokenKind::Lt | TokenKind::Str(_))
                                ))
                            && matches!(prev_tok, Some(TokenKind::Ident(_) | TokenKind::Gt));
                        if (is_decl && !matches!(nxt, Some(TokenKind::Ident(_))))
                            || (indent == 0
                                && matches!(prev_tok, Some(TokenKind::Ident(_)))
                                && matches!(
                                    nxt,
                                    Some(TokenKind::LParen | TokenKind::Lt | TokenKind::Str(_))
                                ))
                        {
                            is_decl_cc = true;
                        }
                    }
                    TokenKind::Pipe => {
                        if in_closure_params {
                            is_closure_pipe = true;
                            in_closure_params = false;
                        } else if matches!(
                            prev_tok,
                            None
                                | Some(
                                    TokenKind::Eq
                                        | TokenKind::BindImm
                                        | TokenKind::BindMut
                                        | TokenKind::LParen
                                        | TokenKind::LBracket
                                        | TokenKind::Comma
                                        | TokenKind::Return
                                        | TokenKind::FatArrow
                                        | TokenKind::Colon
                                )
                        ) {
                            is_closure_pipe = true;
                            in_closure_params = true;
                        }
                    }
                    _ => {}
                }

                // Decide space BEFORE current token
                let space_before = if at_line_start
                    || matches!(
                        kind,
                        TokenKind::Semicolon
                            | TokenKind::Comma
                            | TokenKind::Dot
                            | TokenKind::DotDot
                            | TokenKind::Question
                            | TokenKind::RParen
                            | TokenKind::RBracket
                            | TokenKind::Colon
                    )
                {
                    false
                } else if matches!(kind, TokenKind::ColonColon) {
                    is_decl_cc
                } else if is_gen_open || is_gen_close {
                    false
                } else if matches!(kind, TokenKind::LParen) {
                    if matches!(prev_tok, Some(TokenKind::ColonColon)) {
                        prev_was_decl_colon_colon
                    } else {
                        needs_space_before_paren(prev_tok.as_ref())
                    }
                } else if matches!(kind, TokenKind::LBracket) {
                    matches!(
                        prev_tok,
                        Some(
                            TokenKind::Eq
                                | TokenKind::BindImm
                                | TokenKind::BindMut
                                | TokenKind::Return
                                | TokenKind::Comma
                                | TokenKind::Colon
                                | TokenKind::FatArrow
                                | TokenKind::If
                                | TokenKind::While
                                | TokenKind::In
                                | TokenKind::Match
                                | TokenKind::EqEq
                                | TokenKind::BangEq
                                | TokenKind::Lt
                                | TokenKind::LtEq
                                | TokenKind::Gt
                                | TokenKind::GtEq
                                | TokenKind::Plus
                                | TokenKind::Minus
                                | TokenKind::Star
                                | TokenKind::Slash
                                | TokenKind::Percent
                                | TokenKind::AmpAmp
                                | TokenKind::PipePipe
                                | TokenKind::PlusEq
                                | TokenKind::MinusEq
                                | TokenKind::PipeConsume
                                | TokenKind::DotDot
                        )
                    )
                } else if (is_closure_pipe && !in_closure_params)
                    || prev_was_unary_sign
                    || prev_was_generic_open
                    || matches!(
                        prev_tok,
                        Some(
                            TokenKind::LParen
                                | TokenKind::LBracket
                                | TokenKind::At
                                | TokenKind::Dot
                                | TokenKind::DotDot
                        )
                    )
                {
                    false
                } else if matches!(prev_tok, Some(TokenKind::ColonColon)) {
                    prev_was_decl_colon_colon
                } else {
                    !(matches!(prev_tok, Some(TokenKind::Pipe)) && in_closure_params)
                };

                push_indent(&mut out, indent, &mut at_line_start);
                if space_before && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(text);

                if matches!(kind, TokenKind::LParen) {
                    paren_depth += 1;
                } else if matches!(kind, TokenKind::RParen) {
                    paren_depth = paren_depth.saturating_sub(1);
                } else if matches!(kind, TokenKind::LBracket) {
                    bracket_depth += 1;
                } else if matches!(kind, TokenKind::RBracket) {
                    bracket_depth = bracket_depth.saturating_sub(1);
                }

                if matches!(
                    kind,
                    TokenKind::Colon
                        | TokenKind::FatArrow
                        | TokenKind::Arrow
                        | TokenKind::Impl
                        | TokenKind::Struct
                        | TokenKind::Enum
                        | TokenKind::Type
                ) {
                    after_type_sigil = true;
                } else if matches!(
                    kind,
                    TokenKind::Semicolon | TokenKind::Eq | TokenKind::BindImm | TokenKind::BindMut
                ) {
                    after_type_sigil = false;
                }

                let inline_comment_next = matches!(
                    items.get(idx + 1),
                    Some(
                        FmtItem::LineComment { inline: true, .. }
                            | FmtItem::BlockComment { inline: true, .. }
                    )
                );

                if matches!(kind, TokenKind::Semicolon) && paren_depth == 0 {
                    if !inline_comment_next {
                        push_newline(&mut out, &mut at_line_start);
                    }
                    if indent == 0 {
                        prev_was_use = in_use_stmt;
                        pending_top_blank = true;
                        in_use_stmt = false;
                    }
                } else if matches!(kind, TokenKind::Comma)
                    && matches!(brace_stack.last(), Some(BraceKind::Block))
                    && paren_depth == 0
                    && bracket_depth == 0
                    && !in_closure_params
                    && generic_depth == 0
                    && !inline_comment_next
                {
                    push_newline(&mut out, &mut at_line_start);
                }

                prev_tok = Some(kind.clone());
                prev_was_unary_sign = is_unary;
                prev_was_generic_open = is_gen_open;
                prev_was_decl_colon_colon = is_decl_cc;
            }
        }
    }

    while out.ends_with('\n') {
        out.pop();
    }
    out.push('\n');
    Ok(out)
}

pub fn collect_obs_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let inputs: Vec<PathBuf> = if paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        paths.to_vec()
    };
    for p in inputs {
        if !p.exists() {
            return Err(format!("Path '{}' does not exist", p.display()));
        }
        if p.is_file() {
            files.push(p);
        } else if p.is_dir() {
            collect_obs_dir(&p, &mut files)?;
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn collect_obs_dir(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory '{}': {}", dir.display(), e))?;
    let mut sub = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("Directory entry error: {}", e))?;
        sub.push(entry.path());
    }
    sub.sort();
    for path in sub {
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !matches!(name, "target" | ".git" | ".agents" | "node_modules") {
                collect_obs_dir(&path, out)?;
            }
        } else if path.extension().and_then(|s| s.to_str()) == Some("obs") {
            out.push(path);
        }
    }
    Ok(())
}

pub fn run_fmt_cli(args: &[String], check_only: bool, _write_flag: bool, json: bool) -> i32 {
    if args.is_empty() {
        let diag = Diagnostic::io_error("<cli>", "'fmt' requires one or more .obs files or directories.");
        if json {
            println!(
                "{}",
                envelope_to_json("fmt", false, &[diag], None).to_pretty_string()
            );
        } else {
            eprintln!("{}", diag.render_human(None));
        }
        return 1;
    }

    let path_bufs: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
    let files = match collect_obs_files(&path_bufs) {
        Ok(f) => f,
        Err(msg) => {
            let diag = Diagnostic::io_error(&args[0], msg);
            if json {
                println!(
                    "{}",
                    envelope_to_json("fmt", false, &[diag], None).to_pretty_string()
                );
            } else {
                eprintln!("{}", diag.render_human(None));
            }
            return 1;
        }
    };

    let mut diags = Vec::new();
    let mut changed = Vec::new();
    let mut unformatted = Vec::new();

    for file in &files {
        let display = file.to_string_lossy().into_owned();
        let src = match fs::read_to_string(file) {
            Ok(s) => s,
            Err(e) => {
                diags.push(Diagnostic::io_error(
                    &display,
                    format!("Failed to read '{}': {}", display, e),
                ));
                continue;
            }
        };
        match format_source_with_path(&display, &src) {
            Ok(formatted) => {
                let norm_orig = src.replace("\r\n", "\n");
                if formatted != norm_orig {
                    if check_only {
                        unformatted.push(display.clone());
                        if !json {
                            eprintln!("[FMT] '{}' needs formatting", display);
                        }
                    } else if let Err(e) = fs::write(file, &formatted) {
                        diags.push(Diagnostic::io_error(
                            &display,
                            format!("Failed to write '{}': {}", display, e),
                        ));
                    } else {
                        changed.push(display.clone());
                        if !json {
                            println!("[FMT] Formatted '{}'", display);
                        }
                    }
                }
            }
            Err(mut parse_diags) => {
                if !json {
                    for d in &parse_diags {
                        eprintln!("{}", d.render_human(Some(&src)));
                    }
                }
                diags.append(&mut parse_diags);
            }
        }
    }

    let has_errors = diags.iter().any(|d| d.severity == Severity::Error);
    let ok = !has_errors && (!check_only || unformatted.is_empty());

    if json {
        let mut res = BTreeMap::new();
        res.insert("checked".into(), JsonValue::Int(files.len() as i64));
        res.insert(
            "changed".into(),
            JsonValue::Array(changed.into_iter().map(JsonValue::Str).collect()),
        );
        res.insert(
            "unformatted".into(),
            JsonValue::Array(unformatted.into_iter().map(JsonValue::Str).collect()),
        );
        println!(
            "{}",
            envelope_to_json("fmt", ok, &diags, Some(JsonValue::Object(res))).to_pretty_string()
        );
    } else if ok && !check_only && changed.is_empty() {
        println!("[OK] {} file(s) already formatted.", files.len());
    } else if ok && check_only {
        println!("[OK] {} file(s) formatted cleanly.", files.len());
    }

    if ok { 0 } else { 1 }
}
