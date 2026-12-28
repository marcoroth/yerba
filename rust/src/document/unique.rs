use rowan::ast::AstNode;
use yaml_parser::{SyntaxKind, SyntaxNode};

use crate::document::{extract_scalar_text, navigate_from_node, node_to_yaml_value, Document};
use crate::error::YerbaError;
use crate::syntax::{find_block_sequence, line_at};

#[derive(Debug, Clone)]
pub struct DuplicateInfo {
  pub value: String,
  pub line: usize,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Label {
  Scalar(String),
  Collection(String),
}

impl Label {
  fn of(node: &SyntaxNode) -> Option<Self> {
    let is_collection = node.descendants().any(|descendant| {
      matches!(
        descendant.kind(),
        SyntaxKind::BLOCK_MAP | SyntaxKind::BLOCK_SEQ | SyntaxKind::FLOW_MAP | SyntaxKind::FLOW_SEQ
      )
    });

    if is_collection {
      return Some(Label::Collection(crate::json::yaml_to_json_string_allowing_nan(&node_to_yaml_value(node))));
    }

    extract_scalar_text(node).map(Label::Scalar)
  }

  fn text(&self) -> &str {
    match self {
      Label::Scalar(text) | Label::Collection(text) => text,
    }
  }
}

impl Document {
  pub fn unique(&mut self, selector: &str, by: &str, remove: bool) -> Result<Vec<DuplicateInfo>, YerbaError> {
    self.unique_with_options(selector, by, remove, false)
  }

  pub fn unique_with_options(&mut self, selector: &str, by: &str, remove: bool, allow_blank_duplicates: bool) -> Result<Vec<DuplicateInfo>, YerbaError> {
    let current_node = self.navigate(selector)?;
    let source = self.source_text();

    let sequence = match find_block_sequence(&current_node) {
      Some(sequence) => sequence,
      None => return Ok(Vec::new()),
    };

    let entries: Vec<_> = sequence.entries().collect();

    if entries.len() <= 1 {
      return Ok(Vec::new());
    }

    let by_is_scalar = by == ".";

    let labels: Vec<(Option<Label>, usize)> = entries
      .iter()
      .map(|entry| {
        let offset: usize = entry.syntax().text_range().start().into();
        let line = line_at(&source, offset);

        let value = if by_is_scalar {
          Some(Label::of(entry.syntax()).unwrap_or(Label::Scalar(String::new())))
        } else {
          let field = by.strip_prefix('.').unwrap_or(by);
          let nodes = navigate_from_node(entry.syntax(), field);

          nodes.first().and_then(Label::of)
        };

        (value, line)
      })
      .collect();

    let mut seen = std::collections::HashSet::new();
    let mut duplicate_indices: Vec<usize> = Vec::new();
    let mut duplicates: Vec<DuplicateInfo> = Vec::new();

    for (index, (label, line)) in labels.iter().enumerate() {
      let label = match label {
        None => continue,
        Some(value) => value,
      };

      if allow_blank_duplicates && label.text().is_empty() {
        continue;
      }

      if !seen.insert(label.clone()) {
        duplicate_indices.push(index);
        duplicates.push(DuplicateInfo {
          value: label.text().to_string(),
          line: *line,
        });
      }
    }

    if remove && !duplicate_indices.is_empty() {
      for &index in duplicate_indices.iter().rev() {
        self.remove_at(selector, index)?;
      }
    }

    Ok(duplicates)
  }
}
