//! Reading a program that is split over several files.
//!
//! `#include "list.h"` also adds `list.c` from the same folder, so that one
//! file name is enough to run the whole program.

use crate::parser::ast::{AstNode, Program, SourceFile, SourceLocation};
use crate::parser::lexer::{Lexer, Token};
use crate::parser::parse::{ParseError, Parser};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// A program and the text of its files.
pub struct Project {
    /// All files, one after the other. Line numbers count through all of it.
    pub source: String,
    /// Where each file is in `source`
    pub files: Vec<SourceFile>,
    pub program: Result<Program, ParseError>,
}

/// Files read so far. Each one is read once and keeps its line numbers.
#[derive(Default)]
pub(crate) struct FileSet {
    text: String,
    files: Vec<SourceFile>,
    paths: Vec<PathBuf>,
    texts: Vec<String>,
}

impl FileSet {
    /// Read a file, or find it if it was read before. Returns its index.
    pub fn load(&mut self, path: &Path) -> io::Result<usize> {
        let path = path.canonicalize()?;
        if let Some(index) = self.paths.iter().position(|p| *p == path) {
            return Ok(index);
        }
        let text = std::fs::read_to_string(&path)?;
        let name = path.file_name().unwrap_or(path.as_os_str());
        self.files.push(SourceFile {
            name: name.to_string_lossy().into_owned(),
            lines_before: self.text.lines().count(),
            lines: text.lines().count().max(1),
        });
        self.text.push_str(&text);
        if !text.ends_with('\n') {
            self.text.push('\n');
        }
        self.paths.push(path);
        self.texts.push(text);
        Ok(self.paths.len() - 1)
    }

    /// The text, first line number, and path of a file.
    pub fn file(&self, index: usize) -> (String, usize, PathBuf) {
        (
            self.texts[index].clone(),
            self.files[index].lines_before + 1,
            self.paths[index].clone(),
        )
    }

    /// The `.c` file next to each header that is not read yet.
    fn missing_sources(&self) -> Vec<PathBuf> {
        self.paths
            .iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "h"))
            .map(|path| path.with_extension("c"))
            .filter(|path| path.is_file() && !self.paths.contains(path))
            .collect()
    }
}

/// Read and parse the program in the `.c` files `paths`. Fails only if one of
/// them cannot be read. Errors in the C code are in the result.
pub fn load_project(paths: &[&Path]) -> io::Result<Project> {
    let files = Rc::new(RefCell::new(FileSet::default()));
    for path in paths {
        files.borrow_mut().load(path)?;
    }
    let program = parse_units(&files);

    let files = files.borrow();
    Ok(Project {
        source: files.text.clone(),
        files: files.files.clone(),
        program: program.map(|nodes| Program {
            nodes,
            files: files.files.clone(),
        }),
    })
}

/// Parse each `.c` file by itself, as a C compiler does.
fn parse_units(
    files: &Rc<RefCell<FileSet>>,
) -> Result<Vec<AstNode>, ParseError> {
    let mut units: Vec<(String, Vec<Token>)> = Vec::new();
    // At first these are only the files that were asked for
    let mut waiting: VecDeque<_> = (0..files.borrow().files.len()).collect();
    while let Some(index) = waiting.pop_front() {
        let tokens = Lexer::for_file(Rc::clone(files), index).tokenize()?;
        units.push((files.borrow().files[index].name.clone(), tokens));

        let missing = files.borrow().missing_sources();
        for path in missing {
            let index = files.borrow_mut().load(&path);
            waiting.push_back(index.map_err(|e| ParseError {
                message: format!("Cannot read '{}': {}", path.display(), e),
                location: SourceLocation::new(1, 1),
            })?);
        }
    }

    let has_several = units.len() > 1;
    let mut nodes = Vec::new();
    for (name, tokens) in units {
        let mut parser = Parser::from_tokens(tokens);
        if has_several {
            parser.set_unit(name, &nodes);
        }
        parser.parse_unit(&mut nodes)?;
    }
    link(nodes)
}

/// Remove repeated declarations, and report names defined twice.
pub(crate) fn link(nodes: Vec<AstNode>) -> Result<Vec<AstNode>, ParseError> {
    let mut linked: Vec<AstNode> = Vec::new();
    let mut seen = rustc_hash::FxHashMap::default();
    for node in nodes {
        let (name, has_value) = match &node {
            AstNode::FunctionDef { name, .. } => (name.clone(), true),
            AstNode::VarDecl { name, init, .. } => {
                (name.clone(), init.is_some())
            }
            _ => {
                linked.push(node);
                continue;
            }
        };
        let Some(&index) = seen.get(&name) else {
            seen.insert(name, linked.len());
            linked.push(node);
            continue;
        };
        let old = &linked[index];
        // The same line of a header, or `int x;` without a value
        if old.location() == node.location() || !has_value {
            continue;
        }
        if matches!(old, AstNode::VarDecl { init: None, .. })
            && matches!(node, AstNode::VarDecl { .. })
        {
            linked[index] = node;
            continue;
        }
        return Err(ParseError {
            message: format!("'{}' is already defined", name),
            location: *node.location(),
        });
    }
    Ok(linked)
}
