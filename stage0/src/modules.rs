use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{Item, Program, UseDecl, UseTarget};
use crate::diagnostics::{Diagnostic, Severity};
use crate::lexer::tokenize_all;
use crate::parser::parse_recovering;
use crate::semantic::{check_module_recovering, ModuleInterface};
use crate::slop_filter::analyze_slop;
use crate::token::{Span, TokenKind};
use crate::types::TypedProgram;

pub type ModuleId = usize;

#[derive(Debug, Clone)]
pub struct ResolvedImport {
    pub alias: String,
    pub target_id: ModuleId,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct LoadedModule {
    pub id: ModuleId,
    pub canonical_path: Option<PathBuf>,
    pub display_path: String,
    pub source: String,
    pub program: Program,
    pub imports: Vec<ResolvedImport>,
    pub is_root: bool,
    pub has_frontend_errors: bool,
}

#[derive(Debug, Clone)]
pub struct ModuleGraph {
    pub modules: Vec<LoadedModule>,
    pub root_id: ModuleId,
}

impl ModuleGraph {
    pub fn source_for_file(&self, file: &str) -> Option<&str> {
        self.modules
            .iter()
            .find(|m| m.display_path == file)
            .map(|m| m.source.as_str())
    }
}

#[derive(Debug, Clone)]
pub struct CheckedProgram {
    pub graph: ModuleGraph,
    pub typed: TypedProgram,
    pub diagnostics: Vec<Diagnostic>,
}

fn normalize_display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s.into_owned()
    }
}

fn find_vault_module_file(
    mod_name: &str,
    importing_dir: Option<&Path>,
    current_display: &str,
    current_source: &str,
    use_span: Span,
) -> Result<PathBuf, Box<Diagnostic>> {
    if mod_name.is_empty()
        || mod_name.contains('/')
        || mod_name.contains('\\')
        || mod_name.contains("..")
    {
        return Err(Box::new(Diagnostic::new(
            "OBS-E0402",
            Severity::Error,
            format!("invalid vault module name '{}'", mod_name),
            current_display,
            Some(current_source),
            use_span,
            Some("use a simple identifier after 'vault::', e.g. 'use vault::math;'".into()),
        )));
    }

    let file_name = format!("{}.obs", mod_name);

    if let Some(env_dir) = std::env::var_os("OBSELETE_VAULT")
        && !env_dir.is_empty()
    {
        let candidate = PathBuf::from(&env_dir).join(&file_name);
        return fs::canonicalize(&candidate).map_err(|e| {
            Box::new(Diagnostic::new(
                "OBS-E0401",
                Severity::Error,
                format!(
                    "cannot find vault module 'vault::{}' in OBSELETE_VAULT ('{}'): {}",
                    mod_name,
                    PathBuf::from(&env_dir).display(),
                    e
                ),
                current_display,
                Some(current_source),
                use_span,
                Some(format!("ensure '{}/{}' exists", PathBuf::from(&env_dir).display(), file_name)),
            ))
        });
    }

    let mut search_roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = importing_dir {
        search_roots.push(dir.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir() {
        search_roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        search_roots.push(exe_dir.to_path_buf());
    }

    for root in search_roots {
        for ancestor in root.ancestors() {
            let candidate = ancestor.join("vault").join(&file_name);
            if candidate.is_file()
                && let Ok(canon) = fs::canonicalize(&candidate)
            {
                return Ok(canon);
            }
        }
    }

    Err(Box::new(Diagnostic::new(
        "OBS-E0401",
        Severity::Error,
        format!("cannot find vault module 'vault::{}'", mod_name),
        current_display,
        Some(current_source),
        use_span,
        Some(format!(
            "ensure 'vault/{}' exists or set OBSELETE_VAULT",
            file_name
        )),
    )))
}

fn default_alias(
    u: &UseDecl,
    current_display: &str,
    current_source: &str,
) -> Result<String, Box<Diagnostic>> {
    if let Some(a) = &u.alias {
        return Ok(a.clone());
    }
    match &u.target {
        UseTarget::ModulePath(segs) => {
            if segs.len() == 2 && segs[0] == "vault" {
                Ok(segs[1].clone())
            } else {
                Ok(segs.last().cloned().unwrap_or_default())
            }
        }
        UseTarget::FilePath(rel) => Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .ok_or_else(|| {
                Box::new(Diagnostic::new(
                    "OBS-E0402",
                    Severity::Error,
                    format!(
                        "cannot derive module name from path '{}'; add 'as <alias>'",
                        rel
                    ),
                    current_display,
                    Some(current_source),
                    u.span,
                    Some("specify an explicit alias: use \"...\" as my_mod;".into()),
                ))
            }),
    }
}

struct LoaderState<'a> {
    allow_legacy: bool,
    overlay: Option<&'a HashMap<PathBuf, String>>,
    visiting: Vec<(PathBuf, String)>,
    loaded_map: HashMap<PathBuf, ModuleId>,
    modules: Vec<LoadedModule>,
    diagnostics: Vec<Diagnostic>,
}

fn normalize_overlay_key(path: &Path) -> PathBuf {
    let mut s = path.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = s.strip_prefix("//?/") {
        s = stripped.to_string();
    }
    #[cfg(windows)]
    {
        s = s.to_lowercase();
    }
    let mut parts: Vec<String> = Vec::new();
    let is_abs = s.starts_with('/');
    for seg in s.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if let Some(last) = parts.last()
                && last != ".."
                && !last.ends_with(':')
            {
                parts.pop();
                continue;
            }
            if is_abs {
                continue;
            }
        }
        parts.push(seg.to_string());
    }
    let joined = if is_abs {
        format!("/{}", parts.join("/"))
    } else {
        parts.join("/")
    };
    PathBuf::from(joined)
}

impl<'a> LoaderState<'a> {
    fn new(allow_legacy: bool) -> Self {
        Self::with_overlay(allow_legacy, None)
    }

    fn with_overlay(allow_legacy: bool, overlay: Option<&'a HashMap<PathBuf, String>>) -> Self {
        Self {
            allow_legacy,
            overlay,
            visiting: Vec::new(),
            loaded_map: HashMap::new(),
            modules: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    fn lookup_overlay(&self, path: &Path) -> Option<String> {
        let map = self.overlay?;
        if let Some(v) = map.get(path) {
            return Some(v.clone());
        }
        let target_norm = normalize_overlay_key(path);
        for (k, v) in map {
            if normalize_overlay_key(k) == target_norm {
                return Some(v.clone());
            }
        }
        None
    }

    fn parse_frontend(&mut self, display_path: &str, source: &str) -> (Program, bool) {
        let mut has_err = false;
        let (tokens, lex_errs) = tokenize_all(source);
        for err in &lex_errs {
            has_err = true;
            self.diagnostics
                .push(Diagnostic::from_lex_error(display_path, source, err));
        }

        if !self.allow_legacy {
            for (idx, tok) in tokens.iter().enumerate() {
                let legacy_kw = match tok.kind {
                    TokenKind::Fn
                        if !matches!(tokens.get(idx + 1).map(|t| &t.kind), Some(TokenKind::LParen)) =>
                    {
                        Some("fn (use '::')")
                    }
                    TokenKind::Ani => Some("ani (use '::')"),
                    TokenKind::Let => Some("let (use ':=' or ':~')"),
                    TokenKind::Arrow => Some("-> (use '=>')"),
                    TokenKind::Linear => Some("linear (use '@Type')"),
                    _ => None,
                };
                if let Some(msg) = legacy_kw {
                    has_err = true;
                    self.diagnostics
                        .push(Diagnostic::legacy_syntax(display_path, source, tok.span, msg));
                }
            }
        }

        let (program, parse_errs) = parse_recovering(&tokens);
        for err in &parse_errs {
            has_err = true;
            self.diagnostics
                .push(Diagnostic::from_parse_error(display_path, source, err));
        }

        (program, has_err)
    }

    fn resolve_target_path(
        &self,
        u: &UseDecl,
        importing_dir: Option<&Path>,
        current_display: &str,
        current_source: &str,
    ) -> Result<PathBuf, Box<Diagnostic>> {
        match &u.target {
            UseTarget::FilePath(rel) => {
                let base = match importing_dir {
                    Some(d) if !d.as_os_str().is_empty() => d,
                    _ => Path::new("."),
                };
                let candidate = base.join(rel);
                if let Ok(canon) = fs::canonicalize(&candidate) {
                    return Ok(canon);
                }
                if let Some(map) = self.overlay {
                    let cand_norm = normalize_overlay_key(&candidate);
                    for k in map.keys() {
                        if normalize_overlay_key(k) == cand_norm {
                            return Ok(k.clone());
                        }
                    }
                }
                fs::canonicalize(&candidate).map_err(|e| {
                    Box::new(Diagnostic::new(
                        "OBS-E0401",
                        Severity::Error,
                        format!("failed to load imported module '{}': {}", rel, e),
                        current_display,
                        Some(current_source),
                        u.span,
                        Some("check the file path relative to the importing module".into()),
                    ))
                })
            }
            UseTarget::ModulePath(segs) => {
                if segs.len() == 2 && segs[0] == "vault" {
                    find_vault_module_file(
                        &segs[1],
                        importing_dir,
                        current_display,
                        current_source,
                        u.span,
                    )
                } else if segs.first().map(String::as_str) == Some("vault") {
                    Err(Box::new(Diagnostic::new(
                        "OBS-E0401",
                        Severity::Error,
                        format!(
                            "invalid vault import path '{}' (expected exactly two segments 'vault::<mod>')",
                            segs.join("::")
                        ),
                        current_display,
                        Some(current_source),
                        u.span,
                        Some("use 'use vault::<mod>;' with a single module name after 'vault::'".into()),
                    )))
                } else {
                    let root = segs.first().map(String::as_str).unwrap_or("");
                    Err(Box::new(Diagnostic::new(
                        "OBS-E0401",
                        Severity::Error,
                        format!(
                            "unknown package root '{}' (only 'vault::' or relative string paths are supported)",
                            root
                        ),
                        current_display,
                        Some(current_source),
                        u.span,
                        Some("use 'use vault::<mod>;' or 'use \"./path.obs\";'".into()),
                    )))
                }
            }
        }
    }

    fn load_imports_for_program(
        &mut self,
        program: &Program,
        importing_dir: Option<&Path>,
        current_display: &str,
        current_source: &str,
    ) -> Vec<ResolvedImport> {
        let mut resolved = Vec::new();
        let mut seen_aliases = HashSet::new();

        for item in &program.items {
            let Item::Use(u) = item else { continue };
            let alias = match default_alias(u, current_display, current_source) {
                Ok(a) => a,
                Err(d) => {
                    self.diagnostics.push(*d);
                    continue;
                }
            };

            if !seen_aliases.insert(alias.clone()) {
                self.diagnostics.push(Diagnostic::new(
                    "OBS-E0402",
                    Severity::Error,
                    format!("duplicate module alias '{}' in the same file", alias),
                    current_display,
                    Some(current_source),
                    u.span,
                    Some("rename one import using 'as <alias>'".into()),
                ));
                continue;
            }

            let target_canon =
                match self.resolve_target_path(u, importing_dir, current_display, current_source) {
                    Ok(p) => p,
                    Err(d) => {
                        self.diagnostics.push(*d);
                        continue;
                    }
                };

            if let Some(pos) = self.visiting.iter().position(|(p, _)| p == &target_canon) {
                let target_disp = normalize_display_path(&target_canon);
                let mut chain: Vec<String> =
                    self.visiting[pos..].iter().map(|(_, d)| d.clone()).collect();
                chain.push(target_disp);
                self.diagnostics.push(Diagnostic::new(
                    "OBS-E0402",
                    Severity::Error,
                    format!("circular module dependency detected: {}", chain.join(" -> ")),
                    current_display,
                    Some(current_source),
                    u.span,
                    Some("break the circular 'use' dependency".into()),
                ));
                continue;
            }

            if let Some(&existing_id) = self.loaded_map.get(&target_canon) {
                resolved.push(ResolvedImport {
                    alias,
                    target_id: existing_id,
                    span: u.span,
                });
                continue;
            }

            let target_disp = normalize_display_path(&target_canon);
            let target_src = if let Some(ov) = self.lookup_overlay(&target_canon) {
                ov
            } else {
                match fs::read_to_string(&target_canon) {
                    Ok(s) => s,
                    Err(e) => {
                        self.diagnostics.push(Diagnostic::new(
                            "OBS-E0401",
                            Severity::Error,
                            format!("failed to load imported module '{}': {}", target_disp, e),
                            current_display,
                            Some(current_source),
                            u.span,
                            None,
                        ));
                        continue;
                    }
                }
            };

            let target_id = self.load_file_module(
                target_canon,
                target_disp,
                target_src,
                false,
            );
            resolved.push(ResolvedImport {
                alias,
                target_id,
                span: u.span,
            });
        }

        resolved
    }

    fn load_file_module(
        &mut self,
        canonical_path: PathBuf,
        display_path: String,
        source: String,
        is_root: bool,
    ) -> ModuleId {
        self.visiting.push((canonical_path.clone(), display_path.clone()));
        let (program, has_frontend_errors) = self.parse_frontend(&display_path, &source);
        let parent_dir = canonical_path.parent().map(Path::to_path_buf);
        let imports = self.load_imports_for_program(
            &program,
            parent_dir.as_deref(),
            &display_path,
            &source,
        );
        self.visiting.pop();

        let id = self.modules.len();
        self.loaded_map.insert(canonical_path.clone(), id);
        self.modules.push(LoadedModule {
            id,
            canonical_path: Some(canonical_path),
            display_path,
            source,
            program,
            imports,
            is_root,
            has_frontend_errors,
        });
        id
    }

    fn load_inline_root(
        &mut self,
        display_name: &str,
        base_dir: Option<&Path>,
        source: &str,
    ) -> ModuleId {
        let (program, has_frontend_errors) = self.parse_frontend(display_name, source);
        let imports = self.load_imports_for_program(&program, base_dir, display_name, source);
        let id = self.modules.len();
        self.modules.push(LoadedModule {
            id,
            canonical_path: None,
            display_path: display_name.to_string(),
            source: source.to_string(),
            program,
            imports,
            is_root: true,
            has_frontend_errors,
        });
        id
    }
}

pub fn load_program_with_imports(
    entry_path: &Path,
    allow_legacy: bool,
) -> Result<ModuleGraph, Vec<Diagnostic>> {
    let display_input = entry_path.to_string_lossy().into_owned();
    let canon = fs::canonicalize(entry_path).map_err(|e| {
        vec![Diagnostic::io_error(
            &display_input,
            format!("Error reading file '{}': {}", display_input, e),
        )]
    })?;
    let display = normalize_display_path(&canon);
    let source = fs::read_to_string(&canon).map_err(|e| {
        vec![Diagnostic::io_error(
            &display,
            format!("Error reading file '{}': {}", display, e),
        )]
    })?;

    let mut state = LoaderState::new(allow_legacy);
    let root_id = state.load_file_module(canon, display, source, true);
    if state.diagnostics.iter().any(|d| d.severity == Severity::Error) {
        Err(state.diagnostics)
    } else {
        Ok(ModuleGraph {
            modules: state.modules,
            root_id,
        })
    }
}

pub fn load_source_with_imports(
    display_name: &str,
    base_dir: Option<&Path>,
    source: &str,
    allow_legacy: bool,
) -> Result<ModuleGraph, Vec<Diagnostic>> {
    let mut state = LoaderState::new(allow_legacy);
    let root_id = state.load_inline_root(display_name, base_dir, source);
    if state.diagnostics.iter().any(|d| d.severity == Severity::Error) {
        Err(state.diagnostics)
    } else {
        Ok(ModuleGraph {
            modules: state.modules,
            root_id,
        })
    }
}

fn check_graph(graph: ModuleGraph, mut diagnostics: Vec<Diagnostic>, deny_density: bool) -> CheckedProgram {
    let mut interfaces: HashMap<ModuleId, ModuleInterface> = HashMap::new();
    let mut all_functions = Vec::new();
    let mut all_actors = Vec::new();
    let mut all_tests = Vec::new();
    let mut all_structs = Vec::new();
    let mut all_enums = Vec::new();

    for module in &graph.modules {
        if module.has_frontend_errors {
            continue;
        }
        if let Err(slop_err) = analyze_slop(&module.program, 0.20) {
            diagnostics.push(Diagnostic::from_slop_error(
                &module.display_path,
                &module.source,
                &slop_err,
                deny_density,
            ));
        }

        let mut mod_imports = HashMap::new();
        for imp in &module.imports {
            if let Some(iface) = interfaces.get(&imp.target_id) {
                mod_imports.insert(imp.alias.clone(), iface.clone());
            }
        }

        let (typed, iface, type_errs) = check_module_recovering(
            &module.program,
            module.id,
            module.is_root,
            mod_imports,
        );
        for err in &type_errs {
            diagnostics.push(Diagnostic::from_type_error(
                &module.display_path,
                &module.source,
                err,
            ));
        }
        interfaces.insert(module.id, iface);
        all_functions.extend(typed.functions);
        all_actors.extend(typed.actors);
        all_structs.extend(typed.structs);
        all_enums.extend(typed.enums);
        if module.is_root {
            all_tests.extend(typed.tests);
        }
    }

    CheckedProgram {
        graph,
        typed: TypedProgram {
            functions: all_functions,
            actors: all_actors,
            tests: all_tests,
            structs: all_structs,
            enums: all_enums,
        },
        diagnostics,
    }
}

pub fn check_project_with_imports(
    entry_path: &Path,
    allow_legacy: bool,
    deny_density: bool,
) -> CheckedProgram {
    let display_input = entry_path.to_string_lossy().into_owned();
    let canon = match fs::canonicalize(entry_path) {
        Ok(c) => c,
        Err(e) => {
            return CheckedProgram {
                graph: ModuleGraph {
                    modules: Vec::new(),
                    root_id: 0,
                },
                typed: TypedProgram::default(),
                diagnostics: vec![Diagnostic::io_error(
                    &display_input,
                    format!("Error reading file '{}': {}", display_input, e),
                )],
            };
        }
    };
    let display = normalize_display_path(&canon);
    let source = match fs::read_to_string(&canon) {
        Ok(s) => s,
        Err(e) => {
            return CheckedProgram {
                graph: ModuleGraph {
                    modules: Vec::new(),
                    root_id: 0,
                },
                typed: TypedProgram::default(),
                diagnostics: vec![Diagnostic::io_error(
                    &display,
                    format!("Error reading file '{}': {}", display, e),
                )],
            };
        }
    };

    let mut state = LoaderState::new(allow_legacy);
    let root_id = state.load_file_module(canon, display, source, true);
    let graph = ModuleGraph {
        modules: state.modules,
        root_id,
    };
    check_graph(graph, state.diagnostics, deny_density)
}

pub fn check_source_with_imports(
    display_name: &str,
    base_dir: Option<&Path>,
    source: &str,
    allow_legacy: bool,
    deny_density: bool,
) -> CheckedProgram {
    let mut state = LoaderState::new(allow_legacy);
    let root_id = state.load_inline_root(display_name, base_dir, source);
    let graph = ModuleGraph {
        modules: state.modules,
        root_id,
    };
    check_graph(graph, state.diagnostics, deny_density)
}

pub fn check_source_with_overlay(
    display_name: &str,
    base_dir: Option<&Path>,
    source: &str,
    overlay: &HashMap<PathBuf, String>,
    allow_legacy: bool,
    deny_density: bool,
) -> CheckedProgram {
    let mut state = LoaderState::with_overlay(allow_legacy, Some(overlay));
    let root_id = state.load_inline_root(display_name, base_dir, source);
    let graph = ModuleGraph {
        modules: state.modules,
        root_id,
    };
    check_graph(graph, state.diagnostics, deny_density)
}
