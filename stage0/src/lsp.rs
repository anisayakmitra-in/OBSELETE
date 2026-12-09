use crate::ast::{
    Block, Expr, ExprKind, Function, Item, Program, Stmt, TypeDecl, UseTarget,
};
use crate::diagnostics::{span_positions, Diagnostic, Severity};
use crate::fmt::format_source;
use crate::json::{parse_json, JsonValue};
use crate::modules::check_source_with_overlay;
use crate::parser::parse_recovering;
use crate::primordial::{lookup_builtin_op, lookup_host_op, lookup_primordial};
use crate::slop_filter::collect_lint_warnings;
use crate::token::{Span, Token, TokenKind};
use crate::lexer::tokenize_all;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct OpenDoc {
    uri: String,
    path: Option<PathBuf>,
    version: i64,
    text: String,
}

#[derive(Debug, Clone)]
struct DeclEntry {
    name: String,
    detail: String,
    doc: Option<String>,
    name_span: Span,
}

pub struct LspServer {
    docs: HashMap<String, OpenDoc>,
    root_uri: Option<String>,
    shutdown_requested: bool,
}

impl Default for LspServer {
    fn default() -> Self {
        Self::new()
    }
}

impl LspServer {
    pub fn new() -> Self {
        Self {
            docs: HashMap::new(),
            root_uri: None,
            shutdown_requested: false,
        }
    }

    pub fn handle_raw_message(&mut self, body: &str) -> (Vec<JsonValue>, Option<i32>) {
        let val = match parse_json(body) {
            Ok(v) => v,
            Err(e) => {
                return (
                    vec![jsonrpc_error(
                        JsonValue::Null,
                        -32700,
                        format!("Parse error: {}", e),
                    )],
                    None,
                );
            }
        };

        let Some(obj) = val.as_object() else {
            return (
                vec![jsonrpc_error(
                    JsonValue::Null,
                    -32600,
                    "Invalid Request: expected JSON object".to_string(),
                )],
                None,
            );
        };

        let id = obj.get("id").cloned().filter(|v| !matches!(v, JsonValue::Null));
        let Some(method) = obj.get("method").and_then(|v| v.as_str()) else {
            if let Some(req_id) = id {
                return (
                    vec![jsonrpc_error(
                        req_id,
                        -32600,
                        "Invalid Request: missing method".to_string(),
                    )],
                    None,
                );
            }
            return (Vec::new(), None);
        };

        let params = obj.get("params");

        match method {
            "initialize" => {
                if let Some(p) = params
                    && let Some(ru) = p.get("rootUri").and_then(|v| v.as_str())
                {
                    self.root_uri = Some(ru.to_string());
                }
                let mut sync_caps = BTreeMap::new();
                sync_caps.insert("textDocumentSync".into(), JsonValue::Int(1));
                sync_caps.insert("hoverProvider".into(), JsonValue::Bool(true));
                sync_caps.insert("definitionProvider".into(), JsonValue::Bool(true));
                sync_caps.insert("documentSymbolProvider".into(), JsonValue::Bool(true));
                let mut comp_opts = BTreeMap::new();
                comp_opts.insert(
                    "triggerCharacters".into(),
                    JsonValue::Array(vec![
                        JsonValue::Str(".".into()),
                        JsonValue::Str(":".into()),
                        JsonValue::Str("@".into()),
                    ]),
                );
                sync_caps.insert("completionProvider".into(), JsonValue::Object(comp_opts));
                sync_caps.insert("documentFormattingProvider".into(), JsonValue::Bool(true));

                let mut server_info = BTreeMap::new();
                server_info.insert("name".into(), JsonValue::Str("obselete-lsp".into()));
                server_info.insert(
                    "version".into(),
                    JsonValue::Str(env!("CARGO_PKG_VERSION").into()),
                );

                let mut res = BTreeMap::new();
                res.insert("capabilities".into(), JsonValue::Object(sync_caps));
                res.insert("serverInfo".into(), JsonValue::Object(server_info));

                let resp = jsonrpc_result(id.unwrap_or(JsonValue::Null), JsonValue::Object(res));
                (vec![resp], None)
            }
            "initialized" => (Vec::new(), None),
            "shutdown" => {
                self.shutdown_requested = true;
                let resp = jsonrpc_result(id.unwrap_or(JsonValue::Null), JsonValue::Null);
                (vec![resp], None)
            }
            "exit" => (Vec::new(), Some(0)),
            "textDocument/didOpen" => {
                if let Some(td) = params.and_then(|p| p.get("textDocument"))
                    && let (Some(uri), Some(text)) = (
                        td.get("uri").and_then(|v| v.as_str()),
                        td.get("text").and_then(|v| v.as_str()),
                    )
                {
                    let version = td.get("version").and_then(|v| v.as_i64()).unwrap_or(1);
                    let path = uri_to_path_buf(uri);
                    self.docs.insert(
                        uri.to_string(),
                        OpenDoc {
                            uri: uri.to_string(),
                            path,
                            version,
                            text: text.to_string(),
                        },
                    );
                    let notif = self.publish_diagnostics_for(uri);
                    return (vec![notif], None);
                }
                (Vec::new(), None)
            }
            "textDocument/didChange" => {
                if let Some(p) = params
                    && let Some(uri) = p
                        .get("textDocument")
                        .and_then(|td| td.get("uri"))
                        .and_then(|v| v.as_str())
                {
                    let version = p
                        .get("textDocument")
                        .and_then(|td| td.get("version"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(1);
                    if let Some(changes) = p.get("contentChanges").and_then(|v| v.as_array())
                        && let Some(last) = changes.last()
                        && let Some(new_text) = last.get("text").and_then(|v| v.as_str())
                    {
                        if let Some(doc) = self.docs.get_mut(uri) {
                            doc.version = version;
                            doc.text = new_text.to_string();
                        } else {
                            self.docs.insert(
                                uri.to_string(),
                                OpenDoc {
                                    uri: uri.to_string(),
                                    path: uri_to_path_buf(uri),
                                    version,
                                    text: new_text.to_string(),
                                },
                            );
                        }
                        let notif = self.publish_diagnostics_for(uri);
                        return (vec![notif], None);
                    }
                }
                (Vec::new(), None)
            }
            "textDocument/didSave" => {
                if let Some(p) = params
                    && let Some(uri) = p
                        .get("textDocument")
                        .and_then(|td| td.get("uri"))
                        .and_then(|v| v.as_str())
                {
                    if let Some(new_text) = p.get("text").and_then(|v| v.as_str())
                        && let Some(doc) = self.docs.get_mut(uri)
                    {
                        doc.text = new_text.to_string();
                    }
                    let notif = self.publish_diagnostics_for(uri);
                    return (vec![notif], None);
                }
                (Vec::new(), None)
            }
            "textDocument/didClose" => {
                if let Some(uri) = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(|v| v.as_str())
                {
                    self.docs.remove(uri);
                    let mut p = BTreeMap::new();
                    p.insert("uri".into(), JsonValue::Str(uri.to_string()));
                    p.insert("diagnostics".into(), JsonValue::Array(Vec::new()));
                    return (
                        vec![jsonrpc_notification(
                            "textDocument/publishDiagnostics",
                            JsonValue::Object(p),
                        )],
                        None,
                    );
                }
                (Vec::new(), None)
            }
            "textDocument/hover" => {
                let res = self.handle_hover(params);
                (
                    vec![jsonrpc_result(id.unwrap_or(JsonValue::Null), res)],
                    None,
                )
            }
            "textDocument/definition" => {
                let res = self.handle_definition(params);
                (
                    vec![jsonrpc_result(id.unwrap_or(JsonValue::Null), res)],
                    None,
                )
            }
            "textDocument/documentSymbol" => {
                let res = self.handle_document_symbol(params);
                (
                    vec![jsonrpc_result(id.unwrap_or(JsonValue::Null), res)],
                    None,
                )
            }
            "textDocument/completion" => {
                let res = self.handle_completion(params);
                (
                    vec![jsonrpc_result(id.unwrap_or(JsonValue::Null), res)],
                    None,
                )
            }
            "textDocument/formatting" => {
                let res = self.handle_formatting(params);
                (
                    vec![jsonrpc_result(id.unwrap_or(JsonValue::Null), res)],
                    None,
                )
            }
            _ => {
                if let Some(req_id) = id {
                    (
                        vec![jsonrpc_error(
                            req_id,
                            -32601,
                            format!("Method not found: {}", method),
                        )],
                        None,
                    )
                } else {
                    (Vec::new(), None)
                }
            }
        }
    }

    fn build_overlay(&self) -> HashMap<PathBuf, String> {
        let mut map = HashMap::new();
        for doc in self.docs.values() {
            if let Some(p) = &doc.path {
                map.insert(p.clone(), doc.text.clone());
                if let Ok(canon) = fs::canonicalize(p) {
                    map.insert(canon, doc.text.clone());
                }
            }
        }
        map
    }

    fn publish_diagnostics_for(&self, uri: &str) -> JsonValue {
        let Some(doc) = self.docs.get(uri) else {
            let mut p = BTreeMap::new();
            p.insert("uri".into(), JsonValue::Str(uri.to_string()));
            p.insert("diagnostics".into(), JsonValue::Array(Vec::new()));
            return jsonrpc_notification("textDocument/publishDiagnostics", JsonValue::Object(p));
        };

        let display_path = doc
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| uri.to_string());
        let base_dir = doc.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let overlay = self.build_overlay();

        let checked = check_source_with_overlay(
            &display_path,
            base_dir.as_deref(),
            &doc.text,
            &overlay,
            false,
            false,
        );

        let mut lsp_diags = Vec::new();
        for d in &checked.diagnostics {
            if paths_match(&d.file, &display_path) {
                lsp_diags.push(diag_to_lsp(d, Some(&doc.text)));
            }
        }

        if let Some(root_mod) = checked.graph.modules.iter().find(|m| m.is_root)
            && !root_mod.has_frontend_errors
        {
            let warns = collect_lint_warnings(
                &root_mod.program,
                &root_mod.display_path,
                &root_mod.source,
            );
            for w in &warns {
                lsp_diags.push(diag_to_lsp(w, Some(&root_mod.source)));
            }
        }

        let mut p = BTreeMap::new();
        p.insert("uri".into(), JsonValue::Str(uri.to_string()));
        p.insert("diagnostics".into(), JsonValue::Array(lsp_diags));
        jsonrpc_notification("textDocument/publishDiagnostics", JsonValue::Object(p))
    }

    fn handle_hover(&self, params: Option<&JsonValue>) -> JsonValue {
        let Some((doc, line0, char0)) = self.extract_doc_and_pos(params) else {
            return JsonValue::Null;
        };
        let Some(offset) = pos_to_byte_offset(&doc.text, line0, char0) else {
            return JsonValue::Null;
        };

        let (tokens, _) = tokenize_all(&doc.text);
        let Some(tok_idx) = find_token_at_offset(&tokens, offset) else {
            return JsonValue::Null;
        };

        let (program, _) = parse_recovering(&tokens);
        let tok = &tokens[tok_idx];

        let md = match &tok.kind {
            TokenKind::Ident(ident) => {
                // 1. Check qualified `alias::sym`
                if let Some((alias, sym)) = qualified_pair_at(&tokens, tok_idx) {
                    self.hover_qualified(doc, &program, &alias, &sym)
                } else {
                    None
                }
                .or_else(|| self.hover_local_in_program(&program, &tokens, ident, offset))
                .or_else(|| hover_top_level_item(&program, ident))
                .or_else(|| hover_builtin_or_type(ident))
            }
            TokenKind::At => {
                if let Some(TokenKind::Ident(cap_name)) = tokens.get(tok_idx + 1).map(|t| &t.kind) {
                    hover_builtin_or_type(cap_name)
                } else {
                    None
                }
            }
            _ => None,
        };

        match md {
            Some(markdown) => {
                let mut contents = BTreeMap::new();
                contents.insert("kind".into(), JsonValue::Str("markdown".into()));
                contents.insert("value".into(), JsonValue::Str(markdown));
                let mut obj = BTreeMap::new();
                obj.insert("contents".into(), JsonValue::Object(contents));
                JsonValue::Object(obj)
            }
            None => JsonValue::Null,
        }
    }

    fn hover_qualified(
        &self,
        doc: &OpenDoc,
        program: &Program,
        alias: &str,
        sym: &str,
    ) -> Option<String> {
        let target_path = resolve_import_path_for_doc(doc, program, alias)?;
        let target_src = self.read_doc_or_disk(&target_path)?;
        let (target_tokens, _) = tokenize_all(&target_src);
        let (target_prog, _) = parse_recovering(&target_tokens);
        hover_top_level_item(&target_prog, sym)
    }

    fn hover_local_in_program(
        &self,
        program: &Program,
        _tokens: &[Token],
        ident: &str,
        offset: usize,
    ) -> Option<String> {
        let enum_variants = collect_enum_variant_names(program);
        for item in &program.items {
            match item {
                Item::Function(f) if offset >= f.span.start && offset <= f.span.end => {
                    if let Some(s) = hover_in_fn(f, ident, offset, &enum_variants) {
                        return Some(s);
                    }
                }
                Item::Impl(imp) if offset >= imp.span.start && offset <= imp.span.end => {
                    for m in &imp.methods {
                        if offset >= m.span.start
                            && offset <= m.span.end
                            && let Some(s) = hover_in_fn(m, ident, offset, &enum_variants)
                        {
                            return Some(s);
                        }
                    }
                }
                Item::Test(t) if offset >= t.span.start && offset <= t.span.end => {
                    if let Some(s) = hover_in_block(&t.body, ident, offset, &enum_variants) {
                        return Some(s);
                    }
                }
                Item::Actor(a) if offset >= a.span.start && offset <= a.span.end => {
                    for h in &a.handlers {
                        if offset >= h.span.start && offset <= h.span.end {
                            if let Some(b) = &h.body
                                && let Some(s) = hover_in_block(b, ident, offset, &enum_variants)
                            {
                                return Some(s);
                            }
                            for p in &h.params {
                                if p.name == ident {
                                    return Some(format_param_hover(p));
                                }
                            }
                        }
                    }
                    for f in &a.state {
                        if f.name == ident {
                            return Some(format!(
                                "```obselete\n(state) {}.{}: {}\n```",
                                a.name,
                                f.name,
                                format_ast_type(&f.ty)
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn handle_definition(&self, params: Option<&JsonValue>) -> JsonValue {
        let Some((doc, line0, char0)) = self.extract_doc_and_pos(params) else {
            return JsonValue::Null;
        };
        let Some(offset) = pos_to_byte_offset(&doc.text, line0, char0) else {
            return JsonValue::Null;
        };

        let (tokens, _) = tokenize_all(&doc.text);
        let Some(tok_idx) = find_token_at_offset(&tokens, offset) else {
            return JsonValue::Null;
        };
        let (program, _) = parse_recovering(&tokens);

        // CRITICAL (`T2-F15-02`): if cursor is on a declaration's own name span, return null!
        let decl_spans = collect_all_decl_name_spans(&program, &tokens);
        if decl_spans
            .iter()
            .any(|sp| offset >= sp.start && offset <= sp.end)
        {
            return JsonValue::Null;
        }

        let tok = &tokens[tok_idx];
        match &tok.kind {
            TokenKind::Str(_) => {
                // `use "./path.obs";`
                for item in &program.items {
                    if let Item::Use(u) = item
                        && offset >= u.span.start
                        && offset <= u.span.end
                        && let Some(target_path) = resolve_use_decl_path(doc, u)
                    {
                        let uri = self.uri_for_path(&target_path);
                        return make_location(&uri, 0, 0, 0, 0);
                    }
                }
                JsonValue::Null
            }
            TokenKind::Ident(ident) => {
                // 1. Qualified `alias::sym`
                if let Some((alias, sym)) = qualified_pair_at(&tokens, tok_idx) {
                    if let Some(target_path) = resolve_import_path_for_doc(doc, &program, &alias)
                        && let Some(target_src) = self.read_doc_or_disk(&target_path)
                    {
                        let (t_tokens, _) = tokenize_all(&target_src);
                        let (t_prog, _) = parse_recovering(&t_tokens);
                        let t_decls = collect_top_level_decls(&t_prog, &t_tokens);
                        if let Some(d) = t_decls.into_iter().find(|d| d.name == sym) {
                            let target_uri = self.uri_for_path(&target_path);
                            return span_to_location(&target_uri, &target_src, d.name_span);
                        }
                    }
                    // Could also be `use vault::math;`
                    for item in &program.items {
                        if let Item::Use(u) = item
                            && offset >= u.span.start
                            && offset <= u.span.end
                            && let Some(target_path) = resolve_use_decl_path(doc, u)
                        {
                            let target_uri = self.uri_for_path(&target_path);
                            return make_location(&target_uri, 0, 0, 0, 0);
                        }
                    }
                }

                // 2. Local binding in enclosing function/test/actor
                if let Some(sp) = find_local_decl_span(&program, &tokens, ident, offset) {
                    return span_to_location(&doc.uri, &doc.text, sp);
                }

                // 3. Same-file top-level declaration
                let decls = collect_top_level_decls(&program, &tokens);
                if let Some(d) = decls.into_iter().find(|d| d.name == *ident) {
                    return span_to_location(&doc.uri, &doc.text, d.name_span);
                }

                JsonValue::Null
            }
            _ => JsonValue::Null,
        }
    }

    fn handle_document_symbol(&self, params: Option<&JsonValue>) -> JsonValue {
        let Some(uri) = params
            .and_then(|p| p.get("textDocument"))
            .and_then(|td| td.get("uri"))
            .and_then(|v| v.as_str())
        else {
            return JsonValue::Array(Vec::new());
        };
        let Some(doc) = self.docs.get(uri) else {
            return JsonValue::Array(Vec::new());
        };

        let (tokens, _) = tokenize_all(&doc.text);
        let (program, _) = parse_recovering(&tokens);
        let mut syms = Vec::new();

        for item in &program.items {
            match item {
                Item::Function(f) => {
                    let nsp = find_ident_span_near(&tokens, &f.name, f.span.start).unwrap_or(f.span);
                    syms.push(make_doc_symbol(
                        &f.name,
                        &format_fn_sig(f),
                        12, // Function
                        &doc.text,
                        f.span,
                        nsp,
                        Vec::new(),
                    ));
                }
                Item::Test(t) => {
                    let nsp = find_ident_span_near(&tokens, "test", t.span.start).unwrap_or(t.span);
                    syms.push(make_doc_symbol(
                        &format!("test :: \"{}\"", t.name),
                        "test",
                        12,
                        &doc.text,
                        t.span,
                        nsp,
                        Vec::new(),
                    ));
                }
                Item::Const(c) => {
                    let nsp = find_ident_span_near(&tokens, &c.name, c.span.start).unwrap_or(c.span);
                    syms.push(make_doc_symbol(
                        &c.name,
                        "canon",
                        14, // Constant
                        &doc.text,
                        c.span,
                        nsp,
                        Vec::new(),
                    ));
                }
                Item::TypeDecl(TypeDecl::Struct {
                    name, fields, span, ..
                }) => {
                    let nsp = find_ident_span_near(&tokens, name, span.start).unwrap_or(*span);
                    let children = fields
                        .iter()
                        .map(|f| {
                            let fnsp = find_ident_span_near(&tokens, &f.name, f.span.start)
                                .unwrap_or(f.span);
                            make_doc_symbol(
                                &f.name,
                                &format_ast_type(&f.ty),
                                8, // Field
                                &doc.text,
                                f.span,
                                fnsp,
                                Vec::new(),
                            )
                        })
                        .collect();
                    syms.push(make_doc_symbol(
                        name,
                        "form",
                        23, // Struct
                        &doc.text,
                        *span,
                        nsp,
                        children,
                    ));
                }
                Item::TypeDecl(TypeDecl::Enum {
                    name,
                    variants,
                    span,
                    ..
                }) => {
                    let nsp = find_ident_span_near(&tokens, name, span.start).unwrap_or(*span);
                    let children = variants
                        .iter()
                        .map(|v| {
                            let vnsp = find_ident_span_near(&tokens, &v.name, v.span.start)
                                .unwrap_or(v.span);
                            make_doc_symbol(
                                &v.name,
                                name,
                                22, // EnumMember
                                &doc.text,
                                v.span,
                                vnsp,
                                Vec::new(),
                            )
                        })
                        .collect();
                    syms.push(make_doc_symbol(
                        name,
                        "prism",
                        10, // Enum
                        &doc.text,
                        *span,
                        nsp,
                        children,
                    ));
                }
                Item::TypeDecl(TypeDecl::Alias { name, ty, span, .. }) => {
                    let nsp = find_ident_span_near(&tokens, name, span.start).unwrap_or(*span);
                    syms.push(make_doc_symbol(
                        name,
                        &format!("axiom = {}", format_ast_type(ty)),
                        5, // Class/Type
                        &doc.text,
                        *span,
                        nsp,
                        Vec::new(),
                    ));
                }
                Item::Impl(imp) => {
                    let nsp =
                        find_ident_span_near(&tokens, &imp.target, imp.span.start).unwrap_or(imp.span);
                    let children = imp
                        .methods
                        .iter()
                        .map(|m| {
                            let mnsp = find_ident_span_near(&tokens, &m.name, m.span.start)
                                .unwrap_or(m.span);
                            make_doc_symbol(
                                &m.name,
                                &format_fn_sig(m),
                                6, // Method
                                &doc.text,
                                m.span,
                                mnsp,
                                Vec::new(),
                            )
                        })
                        .collect();
                    syms.push(make_doc_symbol(
                        &format!("impl {}", imp.target),
                        "impl",
                        5,
                        &doc.text,
                        imp.span,
                        nsp,
                        children,
                    ));
                }
                Item::Actor(a) => {
                    let nsp = find_ident_span_near(&tokens, &a.name, a.span.start).unwrap_or(a.span);
                    syms.push(make_doc_symbol(
                        &a.name,
                        "actor",
                        5,
                        &doc.text,
                        a.span,
                        nsp,
                        Vec::new(),
                    ));
                }
                Item::Use(_) | Item::ModePragma { .. } => {}
            }
        }

        JsonValue::Array(syms)
    }

    fn handle_completion(&self, params: Option<&JsonValue>) -> JsonValue {
        let mut items = Vec::new();
        let mut seen = HashSet::new();

        let mut push_item = |label: &str, kind: i64, detail: &str| {
            if seen.insert(label.to_string()) {
                let mut obj = BTreeMap::new();
                obj.insert("label".into(), JsonValue::Str(label.to_string()));
                obj.insert("kind".into(), JsonValue::Int(kind));
                obj.insert("detail".into(), JsonValue::Str(detail.to_string()));
                items.push(JsonValue::Object(obj));
            }
        };

        if let Some((doc, line0, char0)) = self.extract_doc_and_pos(params) {
            let (tokens, _) = tokenize_all(&doc.text);
            let (program, _) = parse_recovering(&tokens);

            // Check if triggered right after `alias::`
            if let Some(offset) = pos_to_byte_offset(&doc.text, line0, char0) {
                let prefix = &doc.text[..offset];
                if let Some(stripped) = prefix.strip_suffix("::") {
                    let alias: String = stripped
                        .chars()
                        .rev()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    if !alias.is_empty()
                        && let Some(target_path) = resolve_import_path_for_doc(doc, &program, &alias)
                        && let Some(target_src) = self.read_doc_or_disk(&target_path)
                    {
                        let (t_toks, _) = tokenize_all(&target_src);
                        let (t_prog, _) = parse_recovering(&t_toks);
                        for d in collect_top_level_decls(&t_prog, &t_toks) {
                            if !matches!(d.name.as_str(), "apex" | "nexus" | "main") {
                                push_item(&d.name, 3, &d.detail);
                            }
                        }
                        return JsonValue::Array(items);
                    }
                }
            }

            for d in collect_top_level_decls(&program, &tokens) {
                push_item(&d.name, 3, &d.detail);
            }
        }

        for kw in [
            "apex", "out", "if", "else", "spin", "scan", "over", "break", "continue", "form",
            "prism", "impl", "match", "actor", "spawn", "send", "msg", "canon", "axiom", "use",
            "as", "with", "test", "true", "false",
        ] {
            push_item(kw, 14, "keyword");
        }

        for ty in [
            "quant", "i64", "u64", "strand", "tik", "bool", "single", "sink", "dhar", "qubit",
            "unit", "Vec", "Map", "Option", "Result", "@FsCap", "@NetworkCap", "@ProcessCap",
        ] {
            push_item(ty, 7, "type");
        }

        for builtin in [
            "guard", "scrub", "tears", "leaks", "cycles", "reclaim", "nyx", "achlys",
            "q_alloc", "q_measure", "io_println", "io_print", "vec_new", "vec_push", "vec_len",
            "vec_get", "map_new", "map_insert", "map_get", "map_contains", "str_len",
            "str_contains", "str_trim", "str_split", "json_parse", "json_stringify",
            "crypto_sha256", "time_now_ms", "fs_read", "fs_write", "fs_exists", "http_get",
            "os_args", "os_cwd", "process_run",
        ] {
            push_item(builtin, 3, "builtin");
        }

        JsonValue::Array(items)
    }

    fn handle_formatting(&self, params: Option<&JsonValue>) -> JsonValue {
        let Some(uri) = params
            .and_then(|p| p.get("textDocument"))
            .and_then(|td| td.get("uri"))
            .and_then(|v| v.as_str())
        else {
            return JsonValue::Array(Vec::new());
        };
        let Some(doc) = self.docs.get(uri) else {
            return JsonValue::Array(Vec::new());
        };
        let Ok(formatted) = format_source(&doc.text) else {
            return JsonValue::Array(Vec::new());
        };

        let (end_line, end_char) = end_position_utf16(&doc.text);
        let mut start_obj = BTreeMap::new();
        start_obj.insert("line".into(), JsonValue::Int(0));
        start_obj.insert("character".into(), JsonValue::Int(0));
        let mut end_obj = BTreeMap::new();
        end_obj.insert("line".into(), JsonValue::Int(end_line as i64));
        end_obj.insert("character".into(), JsonValue::Int(end_char as i64));
        let mut range_obj = BTreeMap::new();
        range_obj.insert("start".into(), JsonValue::Object(start_obj));
        range_obj.insert("end".into(), JsonValue::Object(end_obj));
        let mut edit_obj = BTreeMap::new();
        edit_obj.insert("range".into(), JsonValue::Object(range_obj));
        edit_obj.insert("newText".into(), JsonValue::Str(formatted));

        JsonValue::Array(vec![JsonValue::Object(edit_obj)])
    }

    fn extract_doc_and_pos(&self, params: Option<&JsonValue>) -> Option<(&OpenDoc, usize, usize)> {
        let p = params?;
        let uri = p
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(|v| v.as_str())?;
        let pos = p.get("position")?;
        let line0 = pos.get("line").and_then(|v| v.as_i64())?;
        let char0 = pos.get("character").and_then(|v| v.as_i64())?;
        if line0 < 0 || char0 < 0 {
            return None;
        }
        let doc = self.docs.get(uri)?;
        Some((doc, line0 as usize, char0 as usize))
    }

    fn read_doc_or_disk(&self, path: &Path) -> Option<String> {
        for doc in self.docs.values() {
            if let Some(dp) = &doc.path
                && paths_match(&dp.to_string_lossy(), &path.to_string_lossy())
            {
                return Some(doc.text.clone());
            }
        }
        fs::read_to_string(path).ok()
    }

    fn uri_for_path(&self, path: &Path) -> String {
        for doc in self.docs.values() {
            if let Some(dp) = &doc.path
                && paths_match(&dp.to_string_lossy(), &path.to_string_lossy())
            {
                return doc.uri.clone();
            }
        }
        path_to_uri(path)
    }
}

fn jsonrpc_result(id: JsonValue, result: JsonValue) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), JsonValue::Str("2.0".into()));
    obj.insert("id".into(), id);
    obj.insert("result".into(), result);
    JsonValue::Object(obj)
}

fn jsonrpc_error(id: JsonValue, code: i64, message: String) -> JsonValue {
    let mut err = BTreeMap::new();
    err.insert("code".into(), JsonValue::Int(code));
    err.insert("message".into(), JsonValue::Str(message));
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), JsonValue::Str("2.0".into()));
    obj.insert("id".into(), id);
    obj.insert("error".into(), JsonValue::Object(err));
    JsonValue::Object(obj)
}

fn jsonrpc_notification(method: &str, params: JsonValue) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), JsonValue::Str("2.0".into()));
    obj.insert("method".into(), JsonValue::Str(method.into()));
    obj.insert("params".into(), params);
    JsonValue::Object(obj)
}

fn line_char_col_to_utf16(source: &str, line1: usize, col1: usize) -> (usize, usize) {
    let line0 = line1.saturating_sub(1);
    let char_col0 = col1.saturating_sub(1);
    let mut cur_line = 0usize;
    let mut line_start = 0usize;
    if line0 > 0 {
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                cur_line += 1;
                if cur_line == line0 {
                    line_start = i + 1;
                    break;
                }
            }
        }
        if cur_line < line0 {
            return (line0, char_col0);
        }
    }
    let rest = &source[line_start..];
    let line_end = rest.find('\n').unwrap_or(rest.len());
    let line_str = rest[..line_end].strip_suffix('\r').unwrap_or(&rest[..line_end]);
    let utf16_col: usize = line_str.chars().take(char_col0).map(char::len_utf16).sum();
    (line0, utf16_col)
}

fn diag_to_lsp(d: &Diagnostic, source: Option<&str>) -> JsonValue {
    let (start_line, start_char, end_line, mut end_char) = if let Some(src) = source {
        let (sl, sc) = line_char_col_to_utf16(src, d.line, d.col);
        let (el, ec) = line_char_col_to_utf16(src, d.end_line, d.end_col);
        (sl, sc, el, ec)
    } else {
        (
            d.line.saturating_sub(1),
            d.col.saturating_sub(1),
            d.end_line.saturating_sub(1),
            d.end_col.saturating_sub(1),
        )
    };
    if end_line == start_line && end_char <= start_char {
        end_char = start_char + 1;
    }

    let mut start_obj = BTreeMap::new();
    start_obj.insert("line".into(), JsonValue::Int(start_line as i64));
    start_obj.insert("character".into(), JsonValue::Int(start_char as i64));
    let mut end_obj = BTreeMap::new();
    end_obj.insert("line".into(), JsonValue::Int(end_line as i64));
    end_obj.insert("character".into(), JsonValue::Int(end_char as i64));
    let mut range_obj = BTreeMap::new();
    range_obj.insert("start".into(), JsonValue::Object(start_obj));
    range_obj.insert("end".into(), JsonValue::Object(end_obj));

    let sev = match d.severity {
        Severity::Error => 1,
        Severity::Warning => 2,
    };

    let mut msg = d.message.clone();
    if let Some(h) = &d.hint {
        msg.push_str(&format!(" (hint: {})", h));
    }

    let mut obj = BTreeMap::new();
    obj.insert("range".into(), JsonValue::Object(range_obj));
    obj.insert("severity".into(), JsonValue::Int(sev));
    obj.insert("code".into(), JsonValue::Str(d.code.clone()));
    obj.insert("source".into(), JsonValue::Str("obselete".into()));
    obj.insert("message".into(), JsonValue::Str(msg));
    JsonValue::Object(obj)
}

fn make_location(uri: &str, sl: usize, sc: usize, el: usize, ec: usize) -> JsonValue {
    let mut s = BTreeMap::new();
    s.insert("line".into(), JsonValue::Int(sl as i64));
    s.insert("character".into(), JsonValue::Int(sc as i64));
    let mut e = BTreeMap::new();
    e.insert("line".into(), JsonValue::Int(el as i64));
    e.insert("character".into(), JsonValue::Int(ec as i64));
    let mut r = BTreeMap::new();
    r.insert("start".into(), JsonValue::Object(s));
    r.insert("end".into(), JsonValue::Object(e));
    let mut loc = BTreeMap::new();
    loc.insert("uri".into(), JsonValue::Str(uri.to_string()));
    loc.insert("range".into(), JsonValue::Object(r));
    JsonValue::Object(loc)
}

fn span_to_lsp_range(source: &str, span: Span) -> JsonValue {
    let (sl, sc, el, ec) = span_positions(Some(source), span);
    let (sl0, sc0) = line_char_col_to_utf16(source, sl, sc);
    let (el0, mut ec0) = line_char_col_to_utf16(source, el, ec);
    if el0 == sl0 && ec0 <= sc0 {
        ec0 = sc0 + 1;
    }
    let mut s = BTreeMap::new();
    s.insert("line".into(), JsonValue::Int(sl0 as i64));
    s.insert("character".into(), JsonValue::Int(sc0 as i64));
    let mut e = BTreeMap::new();
    e.insert("line".into(), JsonValue::Int(el0 as i64));
    e.insert("character".into(), JsonValue::Int(ec0 as i64));
    let mut r = BTreeMap::new();
    r.insert("start".into(), JsonValue::Object(s));
    r.insert("end".into(), JsonValue::Object(e));
    JsonValue::Object(r)
}

fn span_to_location(uri: &str, source: &str, span: Span) -> JsonValue {
    let (sl, sc, el, ec) = span_positions(Some(source), span);
    let (sl0, sc0) = line_char_col_to_utf16(source, sl, sc);
    let (el0, mut ec0) = line_char_col_to_utf16(source, el, ec);
    if el0 == sl0 && ec0 <= sc0 {
        ec0 = sc0 + 1;
    }
    make_location(uri, sl0, sc0, el0, ec0)
}

fn make_doc_symbol(
    name: &str,
    detail: &str,
    kind: i64,
    source: &str,
    range_span: Span,
    sel_span: Span,
    children: Vec<JsonValue>,
) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("name".into(), JsonValue::Str(name.to_string()));
    obj.insert("detail".into(), JsonValue::Str(detail.to_string()));
    obj.insert("kind".into(), JsonValue::Int(kind));
    obj.insert("range".into(), span_to_lsp_range(source, range_span));
    obj.insert("selectionRange".into(), span_to_lsp_range(source, sel_span));
    if !children.is_empty() {
        obj.insert("children".into(), JsonValue::Array(children));
    }
    JsonValue::Object(obj)
}

pub fn uri_to_path_buf(uri: &str) -> Option<PathBuf> {
    let raw = uri
        .strip_prefix("file://localhost")
        .or_else(|| uri.strip_prefix("file://"))?;
    let decoded = percent_decode(raw);
    let trimmed = if decoded.starts_with('/')
        && decoded.as_bytes().get(2) == Some(&b':')
        && decoded.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic)
    {
        &decoded[1..]
    } else {
        &decoded
    };
    let normalized = if cfg!(windows) {
        trimmed.replace('/', "\\")
    } else {
        trimmed.to_string()
    };
    Some(PathBuf::from(normalized))
}

pub fn path_to_uri(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut s = resolved.to_string_lossy().into_owned();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        s = stripped.to_string();
    }
    let mut forward = s.replace('\\', "/");
    if !forward.starts_with('/') {
        forward.insert(0, '/');
    }
    let encoded: String = forward
        .split('/')
        .enumerate()
        .map(|(idx, seg)| {
            if idx == 1 && seg.len() == 2 && seg.ends_with(':') {
                seg.to_string()
            } else {
                percent_encode_segment(seg)
            }
        })
        .collect::<Vec<_>>()
        .join("/");
    format!("file://{}", encoded)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for &b in seg.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{:02X}", b);
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn paths_match(a: &str, b: &str) -> bool {
    let norm = |s: &str| -> String {
        let mut out = s.replace('\\', "/");
        if let Some(stripped) = out.strip_prefix("//?/") {
            out = stripped.to_string();
        }
        #[cfg(windows)]
        {
            out = out.to_lowercase();
        }
        out
    };
    norm(a) == norm(b)
}

fn pos_to_byte_offset(text: &str, line0: usize, char0: usize) -> Option<usize> {
    let mut cur_line = 0usize;
    let mut line_start = 0usize;
    let bytes = text.as_bytes();

    if line0 > 0 {
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                cur_line += 1;
                if cur_line == line0 {
                    line_start = i + 1;
                    break;
                }
            }
        }
        if cur_line < line0 {
            return None;
        }
    }

    let rest = &text[line_start..];
    let line_end = rest.find('\n').unwrap_or(rest.len());
    let line_str = rest[..line_end].strip_suffix('\r').unwrap_or(&rest[..line_end]);

    let mut utf16_pos = 0usize;
    for (byte_idx, ch) in line_str.char_indices() {
        if utf16_pos == char0 {
            return Some(line_start + byte_idx);
        }
        utf16_pos += ch.len_utf16();
        if utf16_pos > char0 {
            return Some(line_start + byte_idx);
        }
    }
    if utf16_pos == char0 {
        Some(line_start + line_str.len())
    } else {
        None
    }
}

fn end_position_utf16(text: &str) -> (usize, usize) {
    let mut line = 0usize;
    let mut col16 = 0usize;
    for ch in text.chars() {
        if ch == '\n' {
            line += 1;
            col16 = 0;
        } else {
            col16 += ch.len_utf16();
        }
    }
    (line, col16)
}

fn find_token_at_offset(tokens: &[Token], offset: usize) -> Option<usize> {
    for (i, tok) in tokens.iter().enumerate() {
        if tok.kind == TokenKind::Eof {
            break;
        }
        if offset >= tok.span.start && offset < tok.span.end {
            return Some(i);
        }
    }
    for (i, tok) in tokens.iter().enumerate() {
        if tok.kind == TokenKind::Eof {
            break;
        }
        if matches!(tok.kind, TokenKind::Ident(_)) && offset == tok.span.end {
            return Some(i);
        }
    }
    None
}

fn qualified_pair_at(tokens: &[Token], idx: usize) -> Option<(String, String)> {
    if idx >= 2
        && matches!(tokens.get(idx - 1).map(|t| &t.kind), Some(TokenKind::ColonColon))
        && let (Some(TokenKind::Ident(a)), Some(TokenKind::Ident(b))) = (
            tokens.get(idx - 2).map(|t| &t.kind),
            tokens.get(idx).map(|t| &t.kind),
        )
    {
        return Some((a.clone(), b.clone()));
    }
    if matches!(tokens.get(idx + 1).map(|t| &t.kind), Some(TokenKind::ColonColon))
        && let (Some(TokenKind::Ident(a)), Some(TokenKind::Ident(b))) = (
            tokens.get(idx).map(|t| &t.kind),
            tokens.get(idx + 2).map(|t| &t.kind),
        )
    {
        return Some((a.clone(), b.clone()));
    }
    None
}

fn resolve_use_decl_path(doc: &OpenDoc, u: &crate::ast::UseDecl) -> Option<PathBuf> {
    let base_dir = doc.path.as_ref().and_then(|p| p.parent());
    match &u.target {
        UseTarget::FilePath(rel) => {
            let cand = base_dir.unwrap_or_else(|| Path::new(".")).join(rel);
            Some(fs::canonicalize(&cand).unwrap_or(cand))
        }
        UseTarget::ModulePath(segs) if segs.len() == 2 && segs[0] == "vault" => {
            let fname = format!("{}.obs", segs[1]);
            if let Some(env_dir) = std::env::var_os("OBSELETE_VAULT")
                && !env_dir.is_empty()
            {
                let c = PathBuf::from(env_dir).join(&fname);
                if c.is_file() {
                    return Some(fs::canonicalize(&c).unwrap_or(c));
                }
            }
            if let Some(dir) = base_dir {
                for anc in dir.ancestors() {
                    let c = anc.join("vault").join(&fname);
                    if c.is_file() {
                        return Some(fs::canonicalize(&c).unwrap_or(c));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn resolve_import_path_for_doc(doc: &OpenDoc, program: &Program, alias: &str) -> Option<PathBuf> {
    for item in &program.items {
        let Item::Use(u) = item else { continue };
        let derived = match &u.alias {
            Some(a) => a.as_str(),
            None => match &u.target {
                UseTarget::ModulePath(segs) => segs.last().map(String::as_str).unwrap_or(""),
                UseTarget::FilePath(rel) => Path::new(rel)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(""),
            },
        };
        if derived == alias {
            return resolve_use_decl_path(doc, u);
        }
    }
    None
}

fn find_ident_span_near(tokens: &[Token], name: &str, min_start: usize) -> Option<Span> {
    for tok in tokens {
        if tok.span.start >= min_start
            && let TokenKind::Ident(n) = &tok.kind
            && n == name
        {
            return Some(tok.span);
        }
    }
    None
}

fn collect_top_level_decls(program: &Program, tokens: &[Token]) -> Vec<DeclEntry> {
    let mut out = Vec::new();
    for item in &program.items {
        match item {
            Item::Function(f) => {
                let nsp = find_ident_span_near(tokens, &f.name, f.span.start).unwrap_or(f.span);
                out.push(DeclEntry {
                    name: f.name.clone(),
                    detail: format_fn_sig(f),
                    doc: f.doc.clone(),
                    name_span: nsp,
                });
            }
            Item::Const(c) => {
                let nsp = find_ident_span_near(tokens, &c.name, c.span.start).unwrap_or(c.span);
                let ty_s = c
                    .ty
                    .as_ref()
                    .map(format_ast_type)
                    .unwrap_or_else(|| "inferred".into());
                out.push(DeclEntry {
                    name: c.name.clone(),
                    detail: format!("canon {}: {}", c.name, ty_s),
                    doc: c.doc.clone(),
                    name_span: nsp,
                });
            }
            Item::TypeDecl(TypeDecl::Struct {
                name,
                fields,
                doc,
                span,
                ..
            }) => {
                let nsp = find_ident_span_near(tokens, name, span.start).unwrap_or(*span);
                let flds: Vec<String> = fields
                    .iter()
                    .map(|f| format!("{}: {}", f.name, format_ast_type(&f.ty)))
                    .collect();
                out.push(DeclEntry {
                    name: name.clone(),
                    detail: format!("form {} {{ {} }}", name, flds.join(", ")),
                    doc: doc.clone(),
                    name_span: nsp,
                });
            }
            Item::TypeDecl(TypeDecl::Enum {
                name,
                variants,
                doc,
                span,
                ..
            }) => {
                let nsp = find_ident_span_near(tokens, name, span.start).unwrap_or(*span);
                let vs: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
                out.push(DeclEntry {
                    name: name.clone(),
                    detail: format!("prism {} {{ {} }}", name, vs.join(", ")),
                    doc: doc.clone(),
                    name_span: nsp,
                });
            }
            Item::TypeDecl(TypeDecl::Alias {
                name,
                ty,
                doc,
                span,
                ..
            }) => {
                let nsp = find_ident_span_near(tokens, name, span.start).unwrap_or(*span);
                out.push(DeclEntry {
                    name: name.clone(),
                    detail: format!("axiom {} = {}", name, format_ast_type(ty)),
                    doc: doc.clone(),
                    name_span: nsp,
                });
            }
            Item::Actor(a) => {
                let nsp = find_ident_span_near(tokens, &a.name, a.span.start).unwrap_or(a.span);
                out.push(DeclEntry {
                    name: a.name.clone(),
                    detail: format!("actor {}", a.name),
                    doc: None,
                    name_span: nsp,
                });
            }
            _ => {}
        }
    }
    out
}

fn collect_enum_variant_names(program: &Program) -> HashSet<String> {
    let mut set = HashSet::new();
    for name in ["Some", "None", "Ok", "Err"] {
        set.insert(name.to_string());
    }
    for item in &program.items {
        if let Item::TypeDecl(TypeDecl::Enum { variants, .. }) = item {
            for v in variants {
                set.insert(v.name.clone());
            }
        }
    }
    set
}

fn collect_all_decl_name_spans(program: &Program, tokens: &[Token]) -> Vec<Span> {
    let mut spans = Vec::new();
    let enum_variants = collect_enum_variant_names(program);
    for d in collect_top_level_decls(program, tokens) {
        spans.push(d.name_span);
    }
    for item in &program.items {
        match item {
            Item::Function(f) => collect_fn_decl_spans(f, tokens, &enum_variants, &mut spans),
            Item::Impl(imp) => {
                if let Some(sp) = find_ident_span_near(tokens, &imp.target, imp.span.start) {
                    spans.push(sp);
                }
                for m in &imp.methods {
                    if let Some(sp) = find_ident_span_near(tokens, &m.name, m.span.start) {
                        spans.push(sp);
                    }
                    collect_fn_decl_spans(m, tokens, &enum_variants, &mut spans);
                }
            }
            Item::Test(t) => collect_block_decl_spans(&t.body, tokens, &enum_variants, &mut spans),
            Item::Actor(a) => {
                for f in &a.state {
                    if let Some(sp) = find_ident_span_near(tokens, &f.name, f.span.start) {
                        spans.push(sp);
                    }
                }
                for h in &a.handlers {
                    if let Some(sp) = find_ident_span_near(tokens, &h.name, h.span.start) {
                        spans.push(sp);
                    }
                    for p in &h.params {
                        if let Some(sp) = find_ident_span_near(tokens, &p.name, p.span.start) {
                            spans.push(sp);
                        }
                    }
                    if let Some(b) = &h.body {
                        collect_block_decl_spans(b, tokens, &enum_variants, &mut spans);
                    }
                }
            }
            Item::TypeDecl(TypeDecl::Struct { fields, .. }) => {
                for f in fields {
                    if let Some(sp) = find_ident_span_near(tokens, &f.name, f.span.start) {
                        spans.push(sp);
                    }
                }
            }
            Item::TypeDecl(TypeDecl::Enum { variants, .. }) => {
                for v in variants {
                    if let Some(sp) = find_ident_span_near(tokens, &v.name, v.span.start) {
                        spans.push(sp);
                    }
                }
            }
            _ => {}
        }
    }
    spans
}

fn collect_fn_decl_spans(
    f: &Function,
    tokens: &[Token],
    enum_variants: &HashSet<String>,
    out: &mut Vec<Span>,
) {
    for p in &f.params {
        if let Some(sp) = find_ident_span_near(tokens, &p.name, p.span.start) {
            out.push(sp);
        }
    }
    collect_block_decl_spans(&f.body, tokens, enum_variants, out);
}

fn collect_block_decl_spans(
    block: &Block,
    tokens: &[Token],
    enum_variants: &HashSet<String>,
    out: &mut Vec<Span>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let {
                name, value, span, ..
            } => {
                if let Some(sp) = find_ident_span_near(tokens, name, span.start) {
                    out.push(sp);
                }
                if let Some(v) = value {
                    collect_expr_decl_spans(v, tokens, enum_variants, out);
                }
            }
            Stmt::WithCap {
                binding,
                body,
                span,
                ..
            } => {
                if let Some(sp) = find_ident_span_near(tokens, binding, span.start) {
                    out.push(sp);
                }
                collect_block_decl_spans(body, tokens, enum_variants, out);
            }
            Stmt::For {
                var,
                iter,
                body,
                span,
            } => {
                if let Some(sp) = find_ident_span_near(tokens, var, span.start) {
                    out.push(sp);
                }
                collect_expr_decl_spans(iter, tokens, enum_variants, out);
                collect_block_decl_spans(body, tokens, enum_variants, out);
            }
            Stmt::While { cond, body, .. } => {
                collect_expr_decl_spans(cond, tokens, enum_variants, out);
                collect_block_decl_spans(body, tokens, enum_variants, out);
            }
            Stmt::Region { body, .. } => collect_block_decl_spans(body, tokens, enum_variants, out),
            Stmt::Return { value: Some(v), .. } | Stmt::Expr { expr: v, .. } => {
                collect_expr_decl_spans(v, tokens, enum_variants, out);
            }
            _ => {}
        }
    }
}

fn collect_pattern_decl_spans(
    pat: &Expr,
    tokens: &[Token],
    enum_variants: &HashSet<String>,
    out: &mut Vec<Span>,
) {
    match &pat.kind {
        ExprKind::Ident(name) => {
            if name != "_" && !name.contains("::") && !enum_variants.contains(name.as_str()) {
                out.push(find_ident_span_near(tokens, name, pat.span.start).unwrap_or(pat.span));
            }
        }
        ExprKind::Call { args, .. } => {
            for a in args {
                collect_pattern_decl_spans(a, tokens, enum_variants, out);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, fpat) in fields {
                collect_pattern_decl_spans(fpat, tokens, enum_variants, out);
            }
        }
        _ => {}
    }
}

fn collect_expr_decl_spans(
    expr: &Expr,
    tokens: &[Token],
    enum_variants: &HashSet<String>,
    out: &mut Vec<Span>,
) {
    match &expr.kind {
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_expr_decl_spans(cond, tokens, enum_variants, out);
            collect_block_decl_spans(then_branch, tokens, enum_variants, out);
            if let Some(eb) = else_branch {
                collect_block_decl_spans(eb, tokens, enum_variants, out);
            }
        }
        ExprKind::Match { target, arms } => {
            collect_expr_decl_spans(target, tokens, enum_variants, out);
            for arm in arms {
                collect_pattern_decl_spans(&arm.pattern, tokens, enum_variants, out);
                collect_expr_decl_spans(&arm.body, tokens, enum_variants, out);
            }
        }
        ExprKind::Closure { params, body, .. } => {
            for p in params {
                if let Some(sp) = find_ident_span_near(tokens, &p.name, p.span.start) {
                    out.push(sp);
                }
            }
            collect_expr_decl_spans(body, tokens, enum_variants, out);
        }
        ExprKind::Block(b) => collect_block_decl_spans(b, tokens, enum_variants, out),
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner)
        | ExprKind::MemberAccess { target: inner, .. } => {
            collect_expr_decl_spans(inner, tokens, enum_variants, out);
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::Index {
            target: left,
            index: right,
        }
        | ExprKind::Range {
            start: left,
            end: right,
        }
        | ExprKind::Send {
            target: left,
            msg: right,
            ..
        } => {
            collect_expr_decl_spans(left, tokens, enum_variants, out);
            collect_expr_decl_spans(right, tokens, enum_variants, out);
        }
        ExprKind::Call { callee, args } => {
            collect_expr_decl_spans(callee, tokens, enum_variants, out);
            for a in args {
                collect_expr_decl_spans(a, tokens, enum_variants, out);
            }
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                collect_expr_decl_spans(e, tokens, enum_variants, out);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_expr_decl_spans(v, tokens, enum_variants, out);
            }
        }
        _ => {}
    }
}

fn stmt_start(stmt: &Stmt) -> usize {
    match stmt {
        Stmt::Let { span, .. }
        | Stmt::Return { span, .. }
        | Stmt::WithCap { span, .. }
        | Stmt::Region { span, .. }
        | Stmt::While { span, .. }
        | Stmt::For { span, .. }
        | Stmt::Break { span }
        | Stmt::Continue { span }
        | Stmt::Expr { span, .. } => span.start,
    }
}

fn find_local_decl_span(
    program: &Program,
    tokens: &[Token],
    ident: &str,
    offset: usize,
) -> Option<Span> {
    let enum_variants = collect_enum_variant_names(program);
    for item in &program.items {
        match item {
            Item::Function(f) if offset >= f.span.start && offset <= f.span.end => {
                if let Some(sp) = find_local_in_fn(f, tokens, ident, offset, &enum_variants) {
                    return Some(sp);
                }
            }
            Item::Impl(imp) if offset >= imp.span.start && offset <= imp.span.end => {
                for m in &imp.methods {
                    if offset >= m.span.start
                        && offset <= m.span.end
                        && let Some(sp) = find_local_in_fn(m, tokens, ident, offset, &enum_variants)
                    {
                        return Some(sp);
                    }
                }
            }
            Item::Test(t) if offset >= t.span.start && offset <= t.span.end => {
                if let Some(sp) = find_local_in_block(&t.body, tokens, ident, offset, &enum_variants) {
                    return Some(sp);
                }
            }
            Item::Actor(a) if offset >= a.span.start && offset <= a.span.end => {
                for h in &a.handlers {
                    if offset >= h.span.start && offset <= h.span.end {
                        if let Some(b) = &h.body
                            && let Some(sp) =
                                find_local_in_block(b, tokens, ident, offset, &enum_variants)
                        {
                            return Some(sp);
                        }
                        for p in &h.params {
                            if p.name == ident {
                                return find_ident_span_near(tokens, &p.name, p.span.start)
                                    .or(Some(p.span));
                            }
                        }
                    }
                }
                for f in &a.state {
                    if f.name == ident {
                        return find_ident_span_near(tokens, &f.name, f.span.start)
                            .or(Some(f.span));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn find_local_in_fn(
    f: &Function,
    tokens: &[Token],
    ident: &str,
    offset: usize,
    enum_variants: &HashSet<String>,
) -> Option<Span> {
    if let Some(sp) = find_local_in_block(&f.body, tokens, ident, offset, enum_variants) {
        return Some(sp);
    }
    for p in &f.params {
        if p.name == ident {
            return find_ident_span_near(tokens, &p.name, p.span.start).or(Some(p.span));
        }
    }
    None
}

fn find_pattern_binder_span(
    pat: &Expr,
    tokens: &[Token],
    ident: &str,
    enum_variants: &HashSet<String>,
) -> Option<Span> {
    match &pat.kind {
        ExprKind::Ident(name) => {
            if name == ident && name != "_" && !enum_variants.contains(name.as_str()) {
                return Some(find_ident_span_near(tokens, name, pat.span.start).unwrap_or(pat.span));
            }
            None
        }
        ExprKind::Call { args, .. } => {
            for a in args {
                if let Some(sp) = find_pattern_binder_span(a, tokens, ident, enum_variants) {
                    return Some(sp);
                }
            }
            None
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, fpat) in fields {
                if let Some(sp) = find_pattern_binder_span(fpat, tokens, ident, enum_variants) {
                    return Some(sp);
                }
            }
            None
        }
        _ => None,
    }
}

fn find_local_in_expr(
    expr: &Expr,
    tokens: &[Token],
    ident: &str,
    offset: usize,
    enum_variants: &HashSet<String>,
) -> Option<Span> {
    if offset < expr.span.start || offset > expr.span.end {
        return None;
    }
    match &expr.kind {
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            if offset >= cond.span.start && offset <= cond.span.end {
                return find_local_in_expr(cond, tokens, ident, offset, enum_variants);
            }
            if offset >= then_branch.span.start && offset <= then_branch.span.end {
                return find_local_in_block(then_branch, tokens, ident, offset, enum_variants);
            }
            if let Some(eb) = else_branch
                && offset >= eb.span.start
                && offset <= eb.span.end
            {
                return find_local_in_block(eb, tokens, ident, offset, enum_variants);
            }
            None
        }
        ExprKind::Match { target, arms } => {
            if offset >= target.span.start && offset <= target.span.end {
                return find_local_in_expr(target, tokens, ident, offset, enum_variants);
            }
            for arm in arms {
                if offset >= arm.span.start && offset <= arm.span.end {
                    if let Some(sp) = find_local_in_expr(&arm.body, tokens, ident, offset, enum_variants) {
                        return Some(sp);
                    }
                    if let Some(sp) =
                        find_pattern_binder_span(&arm.pattern, tokens, ident, enum_variants)
                    {
                        return Some(sp);
                    }
                }
            }
            None
        }
        ExprKind::Closure { params, body, .. } => {
            if let Some(sp) = find_local_in_expr(body, tokens, ident, offset, enum_variants) {
                return Some(sp);
            }
            for p in params {
                if p.name == ident {
                    return find_ident_span_near(tokens, &p.name, p.span.start).or(Some(p.span));
                }
            }
            None
        }
        ExprKind::Block(b) => find_local_in_block(b, tokens, ident, offset, enum_variants),
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner)
        | ExprKind::MemberAccess { target: inner, .. } => {
            find_local_in_expr(inner, tokens, ident, offset, enum_variants)
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::Index {
            target: left,
            index: right,
        }
        | ExprKind::Range {
            start: left,
            end: right,
        }
        | ExprKind::Send {
            target: left,
            msg: right,
            ..
        } => find_local_in_expr(left, tokens, ident, offset, enum_variants)
            .or_else(|| find_local_in_expr(right, tokens, ident, offset, enum_variants)),
        ExprKind::Call { callee, args } => {
            if let Some(sp) = find_local_in_expr(callee, tokens, ident, offset, enum_variants) {
                return Some(sp);
            }
            for a in args {
                if let Some(sp) = find_local_in_expr(a, tokens, ident, offset, enum_variants) {
                    return Some(sp);
                }
            }
            None
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                if let Some(sp) = find_local_in_expr(e, tokens, ident, offset, enum_variants) {
                    return Some(sp);
                }
            }
            None
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                if let Some(sp) = find_local_in_expr(v, tokens, ident, offset, enum_variants) {
                    return Some(sp);
                }
            }
            None
        }
        _ => None,
    }
}

fn find_local_in_block(
    block: &Block,
    tokens: &[Token],
    ident: &str,
    offset: usize,
    enum_variants: &HashSet<String>,
) -> Option<Span> {
    let mut bound: Option<Span> = None;
    for stmt in &block.stmts {
        if stmt_start(stmt) > offset {
            break;
        }
        match stmt {
            Stmt::Let {
                name, value, span, ..
            } => {
                if let Some(v) = value
                    && offset >= v.span.start
                    && offset <= v.span.end
                {
                    return find_local_in_expr(v, tokens, ident, offset, enum_variants).or(bound);
                }
                if name == ident {
                    bound = find_ident_span_near(tokens, name, span.start).or(Some(*span));
                }
            }
            Stmt::WithCap {
                binding,
                body,
                span,
                ..
            } if offset >= span.start && offset <= span.end => {
                if let Some(sp) = find_local_in_block(body, tokens, ident, offset, enum_variants) {
                    return Some(sp);
                }
                if binding == ident {
                    return find_ident_span_near(tokens, binding, span.start).or(Some(*span));
                }
                return bound;
            }
            Stmt::For {
                var,
                iter,
                body,
                span,
            } if offset >= span.start && offset <= span.end => {
                if offset >= iter.span.start && offset <= iter.span.end {
                    return find_local_in_expr(iter, tokens, ident, offset, enum_variants)
                        .or(bound);
                }
                if let Some(sp) = find_local_in_block(body, tokens, ident, offset, enum_variants) {
                    return Some(sp);
                }
                if var == ident {
                    return find_ident_span_near(tokens, var, span.start).or(Some(*span));
                }
                return bound;
            }
            Stmt::While { cond, body, span } if offset >= span.start && offset <= span.end => {
                if offset >= cond.span.start && offset <= cond.span.end {
                    return find_local_in_expr(cond, tokens, ident, offset, enum_variants)
                        .or(bound);
                }
                return find_local_in_block(body, tokens, ident, offset, enum_variants).or(bound);
            }
            Stmt::Region { body, span, .. } if offset >= span.start && offset <= span.end => {
                return find_local_in_block(body, tokens, ident, offset, enum_variants).or(bound);
            }
            Stmt::Expr { expr, .. } | Stmt::Return { value: Some(expr), .. }
                if offset >= expr.span.start && offset <= expr.span.end =>
            {
                return find_local_in_expr(expr, tokens, ident, offset, enum_variants).or(bound);
            }
            _ => {}
        }
    }
    bound
}

fn format_ast_type(ty: &crate::ast::Type) -> String {
    match ty {
        crate::ast::Type::Named(n) => n.clone(),
        crate::ast::Type::Linear(inner) => format!("@{}", format_ast_type(inner)),
        crate::ast::Type::Generic { name, args } => {
            let parts: Vec<String> = args.iter().map(format_ast_type).collect();
            format!("{}<{}>", name, parts.join(", "))
        }
        crate::ast::Type::Function { params, ret } => {
            let ps: Vec<String> = params.iter().map(format_ast_type).collect();
            format!("fn({}) => {}", ps.join(", "), format_ast_type(ret))
        }
    }
}

fn format_fn_sig(f: &Function) -> String {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            let mut s = String::new();
            if p.is_mut {
                s.push_str("mut ");
            }
            s.push_str(&p.name);
            s.push_str(": ");
            s.push_str(&format_ast_type(&p.ty));
            s
        })
        .collect();
    let ret = f
        .ret_type
        .as_ref()
        .map(format_ast_type)
        .unwrap_or_else(|| "unit".into());
    format!("{} :: ({}) => {}", f.name, params.join(", "), ret)
}

fn format_param_hover(p: &crate::ast::Param) -> String {
    let ty_str = format_ast_type(&p.ty);
    let is_lin = p.is_linear
        || matches!(&p.ty, crate::ast::Type::Linear(_))
        || matches!(&p.ty, crate::ast::Type::Named(n) if n == "qubit");
    let mut flags = Vec::new();
    if p.is_mut {
        flags.push("mutable");
    }
    if is_lin {
        flags.push("linear — must be consumed once");
    }
    let suffix = if flags.is_empty() {
        String::new()
    } else {
        format!(" [{}]", flags.join(", "))
    };
    format!("```obselete\n(param) {}: {}{}\n```", p.name, ty_str, suffix)
}

fn hover_in_fn(
    f: &Function,
    ident: &str,
    offset: usize,
    enum_variants: &HashSet<String>,
) -> Option<String> {
    if let Some(s) = hover_in_block(&f.body, ident, offset, enum_variants) {
        return Some(s);
    }
    for p in &f.params {
        if p.name == ident {
            return Some(format_param_hover(p));
        }
    }
    None
}

fn hover_pattern_binder(
    pat: &Expr,
    ident: &str,
    enum_variants: &HashSet<String>,
) -> Option<String> {
    match &pat.kind {
        ExprKind::Ident(name) => {
            if name == ident && name != "_" && !enum_variants.contains(name.as_str()) {
                return Some(format!("```obselete\n(pattern) {}: inferred\n```", name));
            }
            None
        }
        ExprKind::Call { args, .. } => {
            for a in args {
                if let Some(s) = hover_pattern_binder(a, ident, enum_variants) {
                    return Some(s);
                }
            }
            None
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, fpat) in fields {
                if let Some(s) = hover_pattern_binder(fpat, ident, enum_variants) {
                    return Some(s);
                }
            }
            None
        }
        _ => None,
    }
}

fn hover_in_expr(
    expr: &Expr,
    ident: &str,
    offset: usize,
    enum_variants: &HashSet<String>,
) -> Option<String> {
    if offset < expr.span.start || offset > expr.span.end {
        return None;
    }
    match &expr.kind {
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            if offset >= cond.span.start && offset <= cond.span.end {
                return hover_in_expr(cond, ident, offset, enum_variants);
            }
            if offset >= then_branch.span.start && offset <= then_branch.span.end {
                return hover_in_block(then_branch, ident, offset, enum_variants);
            }
            if let Some(eb) = else_branch
                && offset >= eb.span.start
                && offset <= eb.span.end
            {
                return hover_in_block(eb, ident, offset, enum_variants);
            }
            None
        }
        ExprKind::Match { target, arms } => {
            if offset >= target.span.start && offset <= target.span.end {
                return hover_in_expr(target, ident, offset, enum_variants);
            }
            for arm in arms {
                if offset >= arm.span.start && offset <= arm.span.end {
                    if let Some(s) = hover_in_expr(&arm.body, ident, offset, enum_variants) {
                        return Some(s);
                    }
                    if let Some(s) = hover_pattern_binder(&arm.pattern, ident, enum_variants) {
                        return Some(s);
                    }
                }
            }
            None
        }
        ExprKind::Closure { params, body, .. } => {
            if let Some(s) = hover_in_expr(body, ident, offset, enum_variants) {
                return Some(s);
            }
            for p in params {
                if p.name == ident {
                    let ty_s = p
                        .ty
                        .as_ref()
                        .map(format_ast_type)
                        .unwrap_or_else(|| "inferred".into());
                    return Some(format!("```obselete\n(param) {}: {}\n```", p.name, ty_s));
                }
            }
            None
        }
        ExprKind::Block(b) => hover_in_block(b, ident, offset, enum_variants),
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner)
        | ExprKind::MemberAccess { target: inner, .. } => {
            hover_in_expr(inner, ident, offset, enum_variants)
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::Index {
            target: left,
            index: right,
        }
        | ExprKind::Range {
            start: left,
            end: right,
        }
        | ExprKind::Send {
            target: left,
            msg: right,
            ..
        } => hover_in_expr(left, ident, offset, enum_variants)
            .or_else(|| hover_in_expr(right, ident, offset, enum_variants)),
        ExprKind::Call { callee, args } => {
            if let Some(s) = hover_in_expr(callee, ident, offset, enum_variants) {
                return Some(s);
            }
            for a in args {
                if let Some(s) = hover_in_expr(a, ident, offset, enum_variants) {
                    return Some(s);
                }
            }
            None
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                if let Some(s) = hover_in_expr(e, ident, offset, enum_variants) {
                    return Some(s);
                }
            }
            None
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                if let Some(s) = hover_in_expr(v, ident, offset, enum_variants) {
                    return Some(s);
                }
            }
            None
        }
        _ => None,
    }
}

fn hover_in_block(
    block: &Block,
    ident: &str,
    offset: usize,
    enum_variants: &HashSet<String>,
) -> Option<String> {
    let mut found: Option<String> = None;
    for stmt in &block.stmts {
        if stmt_start(stmt) > offset {
            break;
        }
        match stmt {
            Stmt::Let {
                name,
                is_mut,
                ty,
                value,
                span,
            } => {
                if let Some(v) = value
                    && offset >= v.span.start
                    && offset <= v.span.end
                {
                    return hover_in_expr(v, ident, offset, enum_variants).or(found);
                }
                if name == ident && span.start <= offset {
                    let ty_s = ty
                        .as_ref()
                        .map(format_ast_type)
                        .unwrap_or_else(|| "inferred".into());
                    let mut_tag = if *is_mut { " [mutable]" } else { "" };
                    found = Some(format!(
                        "```obselete\n(local) {}: {}{}\n```",
                        name, ty_s, mut_tag
                    ));
                }
            }
            Stmt::WithCap {
                cap_type,
                binding,
                body,
                span,
            } if offset >= span.start && offset <= span.end => {
                if let Some(s) = hover_in_block(body, ident, offset, enum_variants) {
                    return Some(s);
                }
                if binding == ident {
                    return Some(format!(
                        "```obselete\n(cap) {}: {} [linear — scoped capability]\n```",
                        binding,
                        format_ast_type(cap_type)
                    ));
                }
                return found;
            }
            Stmt::For {
                var,
                iter,
                body,
                span,
            } if offset >= span.start && offset <= span.end => {
                if offset >= iter.span.start && offset <= iter.span.end {
                    return hover_in_expr(iter, ident, offset, enum_variants).or(found);
                }
                if let Some(s) = hover_in_block(body, ident, offset, enum_variants) {
                    return Some(s);
                }
                if var == ident {
                    return Some(format!("```obselete\n(loop var) {}: quant\n```", var));
                }
                return found;
            }
            Stmt::While { cond, body, span } if offset >= span.start && offset <= span.end => {
                if offset >= cond.span.start && offset <= cond.span.end {
                    return hover_in_expr(cond, ident, offset, enum_variants).or(found);
                }
                return hover_in_block(body, ident, offset, enum_variants).or(found);
            }
            Stmt::Region { body, span, .. } if offset >= span.start && offset <= span.end => {
                return hover_in_block(body, ident, offset, enum_variants).or(found);
            }
            Stmt::Expr { expr, .. } | Stmt::Return { value: Some(expr), .. }
                if offset >= expr.span.start && offset <= expr.span.end =>
            {
                return hover_in_expr(expr, ident, offset, enum_variants).or(found);
            }
            _ => {}
        }
    }
    found
}

fn hover_top_level_item(program: &Program, ident: &str) -> Option<String> {
    let decls = collect_top_level_decls(program, &[]);
    for d in decls {
        if d.name == ident {
            let mut md = format!("```obselete\n{}\n```", d.detail);
            if let Some(doc) = d.doc {
                md.push_str("\n\n");
                md.push_str(&doc);
            }
            return Some(md);
        }
    }
    None
}

fn hover_builtin_or_type(ident: &str) -> Option<String> {
    match ident {
        "FsCap" => Some("`@FsCap` — Linear filesystem capability token (required by `fs_*`).".into()),
        "NetworkCap" => Some("`@NetworkCap` — Linear network capability token (required by `http_get`/`net_tcp_*`).".into()),
        "ProcessCap" => Some("`@ProcessCap` — Linear process/OS capability token (required by `os_*`/`process_run`).".into()),
        "qubit" => Some("`qubit` — Affine linear quantum bit (must be collapsed via `q_measure` or zeroized via `scrub`).".into()),
        "quant" | "i32" => Some("`quant` — 32-bit signed integer.".into()),
        "strand" => Some("`strand` — Immutable UTF-8 string.".into()),
        _ => {
            if let Some((_, ret)) = lookup_primordial(ident) {
                Some(format!("`{}` — OBSELETE primordial returning `{:?}`.", ident, ret))
            } else if let Some((_, cap)) = lookup_host_op(ident) {
                Some(format!(
                    "`{}` — Host operation requiring linear capability `@{}`.",
                    ident,
                    cap.required_type_name()
                ))
            } else if lookup_builtin_op(ident).is_some() {
                Some(format!("`{}` — OBSELETE standard library builtin.", ident))
            } else {
                None
            }
        }
    }
}

pub fn read_lsp_frame<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any = false;

    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return if !saw_any {
                Ok(None)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Unexpected EOF in LSP headers",
                ))
            };
        }
        saw_any = true;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
            && let Ok(len) = v.trim().parse::<usize>()
        {
            content_length = Some(len);
        }
    }

    let len = content_length.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "Missing Content-Length header")
    })?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

pub fn write_lsp_frame<W: Write>(writer: &mut W, msg: &JsonValue) -> io::Result<()> {
    let payload = msg.to_compact_string();
    write!(writer, "Content-Length: {}\r\n\r\n{}", payload.len(), payload)?;
    writer.flush()
}

pub fn run_lsp_stdio() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut server = LspServer::new();

    loop {
        match read_lsp_frame(&mut reader) {
            Ok(None) => return 0,
            Ok(Some(body)) => {
                let (responses, exit_code) = server.handle_raw_message(&body);
                for msg in &responses {
                    if write_lsp_frame(&mut writer, msg).is_err() {
                        return 1;
                    }
                }
                if let Some(code) = exit_code {
                    return code;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return 0,
            Err(_) => {
                let err_msg = jsonrpc_error(
                    JsonValue::Null,
                    -32700,
                    "Malformed LSP frame".to_string(),
                );
                let _ = write_lsp_frame(&mut writer, &err_msg);
            }
        }
    }
}
