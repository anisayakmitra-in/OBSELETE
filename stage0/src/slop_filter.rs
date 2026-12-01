use crate::ast::*;
use crate::token::Span;
use std::collections::HashSet;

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
                Item::Actor(actor) => {
                    self.total_nodes += 1;
                    for handler in &actor.handlers {
                        if let Some(body) = &handler.body {
                            self.visit_block(body);
                        }
                    }
                }
                _ => {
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
            Stmt::WithCap { body, .. } | Stmt::Region { body, .. } => {
                self.visit_block(body);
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
            ExprKind::Ident(_) => {
                // variable reads alone without operation are not substantive transitions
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
                self.unique_operations.insert("call".to_string());
                self.substantive_transitions += 1;
                self.visit_expression(callee);
                for arg in args {
                    self.visit_expression(arg);
                }
            }
            ExprKind::MemberAccess { target, field } => {
                self.unique_operations.insert(format!("access_{}", field));
                self.substantive_transitions += 1;
                self.visit_expression(target);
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
            ExprKind::Send { target, msg } => {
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
            .map(|i| match i {
                Item::Function(f) => f.span,
                Item::Actor(a) => a.span,
                Item::TypeDecl(TypeDecl::Struct { span, .. }) => *span,
                Item::TypeDecl(TypeDecl::Enum { span, .. }) => *span,
                Item::ModePragma { span, .. } => *span,
            })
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
