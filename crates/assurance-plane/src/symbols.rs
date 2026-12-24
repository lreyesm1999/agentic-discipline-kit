//! `discovery.python_symbols`: what a Python file declares and imports.
//!
//! v2 parses with the `ast` module of the Python it runs on; here the parser is Ruff's.
//! They can disagree on whether a broken file is valid, never on what a valid one declares.

use adk_assurance::json::object;
use ruff_python_ast::token::TokenKind;
use ruff_python_ast::visitor::source_order::{SourceOrderVisitor, walk_stmt};
use ruff_python_ast::{Decorator, Expr, ModModule, Stmt};
use ruff_python_parser::{Parsed, parse_module};
use ruff_text_size::{Ranged, TextRange, TextSize};
use serde_json::Value;

struct Collector<'a> {
    parsed: &'a Parsed<ModModule>,
    lines: Vec<usize>,
    prefix: String,
    found: Vec<Value>,
}

impl Collector<'_> {
    fn line(&self, offset: TextSize) -> Value {
        let line = self
            .lines
            .partition_point(|start| *start <= offset.to_usize());
        line.into()
    }

    /// Python counts a declaration from `def`, `async` or `class`; Ruff from its decorators.
    fn keyword(&self, whole: TextRange, decorators: &[Decorator]) -> TextSize {
        let Some(last) = decorators.last() else {
            return whole.start();
        };
        let rest = self.parsed.tokens().after(last.end());
        rest.iter()
            .find(|token| {
                matches!(
                    token.kind(),
                    TokenKind::Def | TokenKind::Async | TokenKind::Class
                )
            })
            .map_or(whole.start(), Ranged::start)
    }

    fn declare(&mut self, name: &str, kind: &str, at: TextSize, stmt: &Stmt) {
        let name = format!("{}{name}", self.prefix);
        self.found.push(object([
            ("name", name.clone().into()),
            ("line", self.line(at)),
            ("type", kind.into()),
        ]));
        let outer = std::mem::replace(&mut self.prefix, name + ".");
        walk_stmt(self, stmt);
        self.prefix = outer;
    }

    fn import(&mut self, name: &str, level: u32, stmt: &Stmt) {
        self.found.push(object([
            ("name", name.into()),
            ("line", self.line(stmt.start())),
            ("type", "Import".into()),
            ("level", level.into()),
        ]));
    }
}

impl<'a> SourceOrderVisitor<'a> for Collector<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::FunctionDef(node) => {
                let kind = if node.is_async {
                    "AsyncFunctionDef"
                } else {
                    "FunctionDef"
                };
                let at = self.keyword(node.range, &node.decorator_list);
                self.declare(node.name.as_str(), kind, at, stmt);
            }
            Stmt::ClassDef(node) => {
                let at = self.keyword(node.range, &node.decorator_list);
                self.declare(node.name.as_str(), "ClassDef", at, stmt);
            }
            Stmt::Import(node) => {
                for alias in &node.names {
                    self.import(alias.name.as_str(), 0, stmt);
                }
            }
            Stmt::ImportFrom(node) => {
                let module = node.module.as_ref().map_or("", |name| name.as_str());
                self.import(module, node.level, stmt);
            }
            _ => walk_stmt(self, stmt),
        }
    }

    /// No expression declares anything, and a long one nests deeply.
    fn visit_expr(&mut self, _: &'a Expr) {}
}

/// Python refuses more brackets than these inside one another.
const MAX_BRACKETS: usize = 200;

fn bracket_depth(parsed: &Parsed<ModModule>) -> usize {
    let (mut depth, mut deepest) = (0usize, 0);
    for token in parsed.tokens().iter() {
        match token.kind() {
            TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace => depth += 1,
            TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        deepest = deepest.max(depth);
    }
    deepest
}

/// The declarations and imports in source order, or nothing when this is not valid Python.
pub fn python_symbols(source: &str) -> Option<Vec<Value>> {
    // `ast.parse` refuses the byte order mark in text that is already decoded.
    if source.starts_with('\u{feff}') {
        return None;
    }
    let parsed = parse_module(source).ok()?;
    if bracket_depth(&parsed) > MAX_BRACKETS {
        return None;
    }
    let breaks = source
        .bytes()
        .enumerate()
        .filter(|(_, byte)| *byte == b'\n');
    let mut collector = Collector {
        parsed: &parsed,
        lines: std::iter::once(0)
            .chain(breaks.map(|(at, _)| at + 1))
            .collect(),
        prefix: String::new(),
        found: Vec::new(),
    };
    for stmt in parsed.suite() {
        collector.visit_stmt(stmt);
    }
    Some(collector.found)
}
