use crate::ast::*;
use crate::diagnostics::{envelope_to_json, Diagnostic, Severity};
use crate::fmt::collect_obs_files;
use crate::json::JsonValue;
use crate::modules::check_project_with_imports;
use crate::token::Span;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct SlopError {
    pub message: String,
    pub score: f64,
    pub threshold: f64,
    pub span: Span,
}

#[derive(Debug, Clone, Default)]
pub struct SlopMetrics {
    pub total_nodes: usize,
    pub unique_transitions: usize,
    pub density: f64,
}

pub struct AstDensityVisitor {
    total_nodes: usize,
    unique_operations: HashSet<String>,
    substantive_transitions: usize,
}

impl Default for AstDensityVisitor {
    fn default() -> Self {
        Self::new()
    }
}

impl AstDensityVisitor {
    pub fn new() -> Self {
        Self {
            total_nodes: 0,
            unique_operations: HashSet::new(),
            substantive_transitions: 0,
        }
    }

    pub fn visit_program(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Function(func) => {
                    self.total_nodes += 1;
                    self.visit_block(&func.body);
                }
                Item::Impl(imp) => {
                    self.total_nodes += 1;
                    for m in &imp.methods {
                        self.total_nodes += 1;
                        self.visit_block(&m.body);
                    }
                }
                Item::Test(t) => {
                    self.total_nodes += 1;
                    self.visit_block(&t.body);
                }
                Item::Const(c) => {
                    self.total_nodes += 1;
                    self.visit_expression(&c.value);
                }
                Item::Actor(actor) => {
                    self.total_nodes += 1;
                    for handler in &actor.handlers {
                        if let Some(body) = &handler.body {
                            self.visit_block(body);
                        }
                    }
                }
                Item::Use(_) => {
                    // Imports are header declarations, not executable bloat
                }
                Item::TypeDecl(td) => {
                    self.total_nodes += 1;
                    match td {
                        TypeDecl::Struct { name, .. } => {
                            self.unique_operations.insert(format!("struct_decl:{}", name));
                        }
                        TypeDecl::Enum { name, .. } => {
                            self.unique_operations.insert(format!("enum_decl:{}", name));
                        }
                        TypeDecl::Alias { name, .. } => {
                            self.unique_operations.insert(format!("alias_decl:{}", name));
                        }
                    }
                }
                Item::ModePragma { .. } => {
                    self.total_nodes += 1;
                }
            }
        }
    }

    fn visit_block(&mut self, block: &Block) {
        self.total_nodes += 1;
        for stmt in &block.stmts {
            self.visit_statement(stmt);
        }
    }

    fn visit_statement(&mut self, stmt: &Stmt) {
        self.total_nodes += 1;
        match stmt {
            Stmt::Let { value, .. } => {
                if let Some(expr) = value {
                    self.visit_expression(expr);
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(expr) = value {
                    self.visit_expression(expr);
                }
            }
            Stmt::WithCap { body, .. } => {
                self.unique_operations.insert("with_cap".to_string());
                self.visit_block(body);
            }
            Stmt::Region { body, .. } => {
                self.visit_block(body);
            }
            Stmt::While { cond, body, .. } => {
                self.unique_operations.insert("loop_while".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(cond);
                self.visit_block(body);
            }
            Stmt::For { iter, body, .. } => {
                self.unique_operations.insert("loop_for".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(iter);
                self.visit_block(body);
            }
            Stmt::Break { .. } => {
                self.unique_operations.insert("ctrl_break".to_string());
                self.substantive_transitions += 1;
            }
            Stmt::Continue { .. } => {
                self.unique_operations.insert("ctrl_continue".to_string());
                self.substantive_transitions += 1;
            }
            Stmt::Expr { expr, .. } => {
                self.visit_expression(expr);
            }
        }
    }

    fn visit_expression(&mut self, expr: &Expr) {
        self.total_nodes += 1;
        match &expr.kind {
            ExprKind::Int { raw, .. } => {
                self.unique_operations.insert(format!("const_int_{}", raw));
                self.substantive_transitions += 1;
            }
            ExprKind::Float { raw, .. } => {
                self.unique_operations.insert(format!("const_float_{}", raw));
                self.substantive_transitions += 1;
            }
            ExprKind::Bool(b) => {
                self.unique_operations.insert(format!("const_bool_{}", b));
                self.substantive_transitions += 1;
            }
            ExprKind::Str(s) | ExprKind::RawStr(s) => {
                self.unique_operations.insert(format!("const_str_{}", s));
                self.substantive_transitions += 1;
            }
            ExprKind::Ident(_) | ExprKind::Path(_) => {
                // variable/path reads alone without operation are not substantive transitions
            }
            ExprKind::Unary { op, expr: inner } => {
                self.unique_operations.insert(format!("unary_{:?}", op));
                self.substantive_transitions += 1;
                self.visit_expression(inner);
            }
            ExprKind::Binary { op, left, right } => {
                self.unique_operations.insert(format!("binary_{:?}", op));
                self.substantive_transitions += 1;
                self.visit_expression(left);
                self.visit_expression(right);
            }
            ExprKind::Call { callee, args } => {
                let label = match &callee.kind {
                    ExprKind::Ident(s) => s.clone(),
                    ExprKind::Path(segs) => segs.join("::"),
                    ExprKind::MemberAccess { field, .. } => format!(".{}", field),
                    _ => "expr".to_string(),
                };
                self.unique_operations.insert(format!("call:{}", label));
                self.substantive_transitions += 1;
                if !matches!(callee.kind, ExprKind::Ident(_) | ExprKind::Path(_)) {
                    self.visit_expression(callee);
                }
                for arg in args {
                    self.visit_expression(arg);
                }
            }
            ExprKind::MemberAccess { target, field } => {
                self.unique_operations.insert(format!("access_{}", field));
                self.substantive_transitions += 1;
                self.visit_expression(target);
            }
            ExprKind::StructLit { name, fields } => {
                self.unique_operations.insert(format!("struct_{}", name));
                self.substantive_transitions += 1;
                for (_, val) in fields {
                    self.visit_expression(val);
                }
            }
            ExprKind::ArrayLit(elems) => {
                self.unique_operations.insert("array_lit".to_string());
                self.substantive_transitions += 1;
                for e in elems {
                    self.visit_expression(e);
                }
            }
            ExprKind::Index { target, index } => {
                self.unique_operations.insert("index".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(target);
                self.visit_expression(index);
            }
            ExprKind::Range { start, end } => {
                self.unique_operations.insert("range".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(start);
                self.visit_expression(end);
            }
            ExprKind::Closure { body, .. } => {
                self.unique_operations.insert("closure".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(body);
            }
            ExprKind::Try(inner) => {
                self.unique_operations.insert("try_op".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(inner);
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.unique_operations.insert("branch_if".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(cond);
                self.visit_block(then_branch);
                if let Some(eb) = else_branch {
                    self.visit_block(eb);
                }
            }
            ExprKind::Match { target, arms } => {
                self.unique_operations.insert("branch_match".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(target);
                for arm in arms {
                    self.visit_expression(&arm.pattern);
                    self.visit_expression(&arm.body);
                }
            }
            ExprKind::Spawn(target) => {
                self.unique_operations.insert("concurrency_spawn".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(target);
            }
            ExprKind::Send { target, msg, .. } => {
                self.unique_operations.insert("concurrency_send".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(target);
                self.visit_expression(msg);
            }
            ExprKind::Block(b) => {
                self.visit_block(b);
            }
        }
    }
}

pub fn analyze_slop(program: &Program, min_density: f64) -> Result<SlopMetrics, SlopError> {
    let mut visitor = AstDensityVisitor::new();
    visitor.visit_program(program);

    let total_nodes = visitor.total_nodes;
    let unique_transitions = visitor.unique_operations.len();
    let density = if total_nodes == 0 {
        1.0
    } else {
        (unique_transitions as f64) / (total_nodes as f64)
    };

    if total_nodes >= 6 && density < min_density {
        let span = program
            .items
            .first()
            .map(Item::span)
            .unwrap_or_else(|| Span::new(0, 0, 1, 1));

        return Err(SlopError {
            message: format!(
                "Low information density ({:.2} < {:.2}): bloated forwarding/slop detected",
                density, min_density
            ),
            score: density,
            threshold: min_density,
            span,
        });
    }

    Ok(SlopMetrics {
        total_nodes,
        unique_transitions,
        density,
    })
}

struct LocalBindingTracker {
    scopes: Vec<Vec<(String, Span, bool)>>,
    unused: Vec<(String, Span)>,
}

impl LocalBindingTracker {
    fn new() -> Self {
        Self {
            scopes: vec![Vec::new()],
            unused: Vec::new(),
        }
    }

    fn enter(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn exit(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            for (name, span, used) in scope {
                if !used && !name.starts_with('_') {
                    self.unused.push((name, span));
                }
            }
        }
    }

    fn declare(&mut self, name: &str, span: Span) {
        if let Some(top) = self.scopes.last_mut() {
            top.push((name.to_string(), span, false));
        }
    }

    fn mark_used(&mut self, name: &str) {
        for scope in self.scopes.iter_mut().rev() {
            for (bname, _, used) in scope.iter_mut().rev() {
                if bname == name {
                    *used = true;
                    return;
                }
            }
        }
    }

    fn visit_block(&mut self, block: &Block) {
        self.enter();
        for stmt in &block.stmts {
            self.visit_stmt(stmt);
        }
        self.exit();
    }

    fn visit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                name, value, span, ..
            } => {
                if let Some(v) = value {
                    self.visit_expr(v);
                }
                self.declare(name, *span);
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    self.visit_expr(v);
                }
            }
            Stmt::WithCap {
                binding,
                body,
                span,
                ..
            } => {
                self.enter();
                self.declare(binding, *span);
                for s in &body.stmts {
                    self.visit_stmt(s);
                }
                self.exit();
            }
            Stmt::Region { body, .. } => self.visit_block(body),
            Stmt::While { cond, body, .. } => {
                self.visit_expr(cond);
                self.visit_block(body);
            }
            Stmt::For {
                var,
                iter,
                body,
                span,
            } => {
                self.visit_expr(iter);
                self.enter();
                self.declare(var, *span);
                for s in &body.stmts {
                    self.visit_stmt(s);
                }
                self.exit();
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
            Stmt::Expr { expr, .. } => self.visit_expr(expr),
        }
    }

    fn collect_pattern_vars(pat: &Expr, out: &mut Vec<(String, Span)>) {
        match &pat.kind {
            ExprKind::Ident(n) if n != "_" => out.push((n.clone(), pat.span)),
            ExprKind::Call { args, .. } => {
                for a in args {
                    Self::collect_pattern_vars(a, out);
                }
            }
            _ => {}
        }
    }

    fn visit_expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Ident(name) => self.mark_used(name),
            ExprKind::Path(segs) => {
                if segs.len() == 1 {
                    self.mark_used(&segs[0]);
                }
            }
            ExprKind::Unary { expr: inner, .. } | ExprKind::Try(inner) | ExprKind::Spawn(inner) => {
                self.visit_expr(inner);
            }
            ExprKind::Binary { op, left, right } => {
                if *op == BinaryOp::Assign {
                    match &left.kind {
                        ExprKind::Ident(_) => {}
                        ExprKind::MemberAccess { target, .. } => self.visit_expr(target),
                        ExprKind::Index { target, index } => {
                            self.visit_expr(target);
                            self.visit_expr(index);
                        }
                        _ => self.visit_expr(left),
                    }
                    self.visit_expr(right);
                } else {
                    self.visit_expr(left);
                    self.visit_expr(right);
                }
            }
            ExprKind::Call { callee, args } => {
                self.visit_expr(callee);
                for a in args {
                    self.visit_expr(a);
                }
            }
            ExprKind::MemberAccess { target, .. } => {
                self.visit_expr(target);
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, val) in fields {
                    self.visit_expr(val);
                }
            }
            ExprKind::ArrayLit(elems) => {
                for e in elems {
                    self.visit_expr(e);
                }
            }
            ExprKind::Index { target, index }
            | ExprKind::Range {
                start: target,
                end: index,
            } => {
                self.visit_expr(target);
                self.visit_expr(index);
            }
            ExprKind::Closure { params, body, .. } => {
                self.enter();
                for p in params {
                    self.declare(&p.name, p.span);
                    // Parameters of closures don't trigger unused local warning; mark used
                    self.mark_used(&p.name);
                }
                self.visit_expr(body);
                self.exit();
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.visit_expr(cond);
                self.visit_block(then_branch);
                if let Some(eb) = else_branch {
                    self.visit_block(eb);
                }
            }
            ExprKind::Match { target, arms } => {
                self.visit_expr(target);
                for arm in arms {
                    self.enter();
                    let mut pvars = Vec::new();
                    Self::collect_pattern_vars(&arm.pattern, &mut pvars);
                    for (vn, vsp) in pvars {
                        self.declare(&vn, vsp);
                        self.mark_used(&vn);
                    }
                    self.visit_expr(&arm.body);
                    self.exit();
                }
            }
            ExprKind::Send { target, msg, .. } => {
                self.visit_expr(target);
                self.visit_expr(msg);
            }
            ExprKind::Block(b) => self.visit_block(b),
            _ => {}
        }
    }
}

pub fn collect_lint_warnings(program: &Program, file: &str, source: &str) -> Vec<Diagnostic> {
    let mut warnings = Vec::new();
    let mut check_body = |body: &Block| {
        let mut tracker = LocalBindingTracker::new();
        tracker.visit_block(body);
        tracker.exit();
        for (name, span) in tracker.unused {
            warnings.push(Diagnostic::new(
                "OBS-W0002",
                Severity::Warning,
                format!("unused local binding '{}'", name),
                file,
                Some(source),
                span,
                Some(format!(
                    "prefix with '_{}' or remove the unused binding",
                    name
                )),
            ));
        }
    };

    for item in &program.items {
        match item {
            Item::Function(f) => check_body(&f.body),
            Item::Impl(imp) => {
                for m in &imp.methods {
                    check_body(&m.body);
                }
            }
            Item::Test(t) => check_body(&t.body),
            Item::Actor(a) => {
                for h in &a.handlers {
                    if let Some(body) = &h.body {
                        check_body(body);
                    }
                }
            }
            _ => {}
        }
    }
    warnings
}

pub fn run_lint_cli(args: &[String], allow_legacy: bool, deny_density: bool, json: bool) -> i32 {
    if args.is_empty() {
        let diag = Diagnostic::io_error("<cli>", "'lint' requires one or more .obs files or directories.");
        if json {
            println!(
                "{}",
                envelope_to_json("lint", false, &[diag], None).to_pretty_string()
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
                    envelope_to_json("lint", false, &[diag], None).to_pretty_string()
                );
            } else {
                eprintln!("{}", diag.render_human(None));
            }
            return 1;
        }
    };

    let mut all_diags = Vec::new();
    for file in &files {
        let checked = check_project_with_imports(file, allow_legacy, deny_density);
        for d in &checked.diagnostics {
            if !json {
                let src = checked.graph.source_for_file(&d.file);
                eprintln!("{}", d.render_human(src));
            }
        }
        all_diags.extend(checked.diagnostics);
        if let Some(root_mod) = checked.graph.modules.iter().find(|m| m.is_root)
            && !root_mod.has_frontend_errors
        {
            let warns = collect_lint_warnings(
                &root_mod.program,
                &root_mod.display_path,
                &root_mod.source,
            );
            for w in &warns {
                if !json {
                    eprintln!("{}", w.render_human(Some(&root_mod.source)));
                }
            }
            all_diags.extend(warns);
        }
    }

    let error_count = all_diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warning_count = all_diags
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .count();
    let ok = error_count == 0;

    if json {
        let mut res = BTreeMap::new();
        res.insert("files".into(), JsonValue::Int(files.len() as i64));
        res.insert("errors".into(), JsonValue::Int(error_count as i64));
        res.insert("warnings".into(), JsonValue::Int(warning_count as i64));
        println!(
            "{}",
            envelope_to_json("lint", ok, &all_diags, Some(JsonValue::Object(res)))
                .to_pretty_string()
        );
    } else if ok {
        println!(
            "[OK] Linted {} file(s): {} error(s), {} warning(s).",
            files.len(),
            error_count,
            warning_count
        );
    }

    if ok { 0 } else { 1 }
}
