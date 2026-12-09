# OBSELETE Language Support for VS Code & Cursor

Language highlighting, snippets, formatting, and built-in Language Server Protocol (LSP) integration for:

- **OBSELETE (`.obs`)**: Canonical systems programming with affine linear capabilities, modules, pattern matching, actors, and direct `.non`/`.nox` binary emission.
- **Waveform Orchestration (`.flow`)**: Declarative sequential pipelines without YAML or TOML.

## Features

- **Built-in LSP (`cork lsp`)**: Real-time diagnostics (`OBS-Exxxx` / `OBS-Wxxxx`), hover types and linear capability status, go-to-definition (same-file and cross-module), document symbols, completions, and document formatting.
- **Canonical Syntax Highlighting**: Supports `::`, `=>`, `:=`, `:~`, `out`, `use`, `form`, `impl`, `prism`, `match`, `spin`, `scan .. over`, `break`, `continue`, `canon`, `axiom`, `actor`, `test ::`, `///` doc comments, `"""..."""` raw strings, `@FsCap`/`@NetworkCap`/`@ProcessCap`, and all primordials and host/stdlib builtins.
- **Snippets & Commands**: Snippets for `apex`, `fn`, `test`, `form`, `prism`, `impl`, `withfs`, `spin`, `scan`, and `actor`, plus `OBSELETE: Restart Language Server` (`obselete.lsp.restart`) and `OBSELETE: Format Current File` (`obselete.fmt.file`).

## Configuration

- `obselete.lsp.enabled` (`true` by default): Enable or disable the `cork lsp` client.
- `obselete.lsp.path` (`"cork"` by default): Path to the `cork` executable (`cork fmt`, `cork lint`, `cork test`, `cork lsp`).

## Installation

Copy `editors/vscode` into your extensions directory:
- **Windows (VS Code):** `%USERPROFILE%\.vscode\extensions\obselete-syntax`
- **Windows (Cursor):** `%USERPROFILE%\.cursor\extensions\obselete-syntax`

Or install the packaged `.vsix`:

```powershell
code --install-extension obselete-syntax-0.0.1.vsix
```
