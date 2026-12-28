mod condition;
mod delete;
mod get;
mod insert;
mod nodes;
mod set;
mod sort;
mod unique;

#[cfg(feature = "schema")]
mod schema;

pub mod style;

pub use condition::{validate_condition, validate_item_condition};
pub use unique::DuplicateInfo;

use crate::syntax::YerbaValueType;

#[derive(Debug, Clone)]
pub struct LocatedNode {
  pub node_type: String,
  pub text: Option<String>,
  pub value_type: Option<YerbaValueType>,
  pub file_path: Option<String>,
  pub selector: String,
  pub line: usize,
  pub location: Location,
  pub key_name: Option<String>,
  pub key_location: Location,
}

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use rowan::ast::AstNode;
use rowan::{TextRange, TextSize};

use yaml_parser::ast::{BlockMap, BlockMapEntry, BlockSeq, Root};
use yaml_parser::{SyntaxKind, SyntaxNode, SyntaxToken};

use crate::error::YerbaError;
use crate::QuoteStyle;

use crate::syntax::{
  block_scalar_base_indent, block_scalar_header_text, block_scalar_relative_indent, block_scalar_trailing_range_end, column_at,
  ensure_block_scalar_indent_indicator, extract_block_scalar, extract_scalar, extract_scalar_text, find_block_map, find_block_sequence, find_entry_by_key,
  find_flow_entry_by_key, find_flow_map, find_flow_sequence, find_scalar_token, first_collection, flow_map_entries, flow_sequence_entries, fold_block_lines,
  format_scalar_value, in_flow_collection, is_map_key, is_yaml_non_string, line_at, line_start_at, matches_text, needs_quoting, needs_quoting_in_flow,
  parse_block_scalar_header, parse_block_scalar_node_header, preceding_whitespace_indent, preceding_whitespace_token, raw_scalar_value, reindent_block_scalar,
  removal_range, rewrite_block_scalar_header, BlockScalarHeader, BlockScalarStyle, Chomping, FirstCollection, LineIndex, ScalarValue,
};

#[derive(Debug, Clone)]
pub struct SortField {
  pub selector: String,
  pub ascending: bool,
}

impl SortField {
  pub fn asc(selector: &str) -> Self {
    SortField {
      selector: selector.to_string(),
      ascending: true,
    }
  }

  pub fn desc(selector: &str) -> Self {
    SortField {
      selector: selector.to_string(),
      ascending: false,
    }
  }

  pub fn parse(input: &str) -> Self {
    if let Some((selector, direction)) = input.rsplit_once(':') {
      match direction {
        "desc" | "descending" => SortField::desc(selector),
        _ => SortField::asc(input),
      }
    } else {
      SortField::asc(input)
    }
  }

  pub fn parse_list(input: &str) -> Vec<Self> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;

    for character in input.chars() {
      match (quote, character) {
        (Some(open), _) if character == open => quote = None,
        (Some(_), _) => {}
        (None, '"' | '\'') => quote = Some(character),
        (None, '[') => depth += 1,
        (None, ']') => depth = depth.saturating_sub(1),
        (None, ',') if depth == 0 => {
          fields.push(std::mem::take(&mut current));
          continue;
        }
        (None, _) if character.is_whitespace() && depth == 0 => {
          fields.push(std::mem::take(&mut current));
          continue;
        }
        _ => {}
      }

      current.push(character);
    }

    fields.push(current);

    fields.iter().filter(|field| !field.is_empty()).map(|field| SortField::parse(field)).collect()
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortMissing {
  First,
  Last,
  Keep,
  Skip,
}

impl std::str::FromStr for SortMissing {
  type Err = String;

  fn from_str(input: &str) -> Result<Self, Self::Err> {
    match input {
      "first" => Ok(SortMissing::First),
      "last" => Ok(SortMissing::Last),
      "keep" => Ok(SortMissing::Keep),
      "skip" => Ok(SortMissing::Skip),
      _ => Err(format!("unknown missing: {} (expected first, last, keep or skip)", input)),
    }
  }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NodeType {
  Scalar = 0,
  Map = 1,
  Sequence = 2,
  NotFound = 3,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Location {
  pub start_line: usize,
  pub start_column: usize,
  pub end_line: usize,
  pub end_column: usize,
  pub start_offset: usize,
  pub end_offset: usize,
  pub start_character_column: usize,
  pub end_character_column: usize,
}

#[derive(Debug)]
pub struct NodeInfo {
  pub node_type: NodeType,
  pub is_list: bool,
  pub value: Option<ScalarValue>,
  pub list_values: Vec<ScalarValue>,
  pub location: Location,
  pub key_name: Option<String>,
  pub key_location: Location,
}

#[derive(Debug, Clone)]
pub enum InsertPosition {
  At(usize),
  Last,
  Before(String),
  After(String),
  BeforeCondition(String),
  AfterCondition(String),
  FromSortOrder(Vec<String>),
}

impl InsertPosition {
  pub fn before(target: impl Into<String>) -> Self {
    let target = target.into();

    if target.starts_with('.') {
      InsertPosition::BeforeCondition(target)
    } else {
      InsertPosition::Before(target)
    }
  }

  pub fn after(target: impl Into<String>) -> Self {
    let target = target.into();

    if target.starts_with('.') {
      InsertPosition::AfterCondition(target)
    } else {
      InsertPosition::After(target)
    }
  }
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub struct Document {
  root: SyntaxNode,
  path: Option<PathBuf>,
  generation: u64,
  line_index: OnceLock<LineIndex>,
}

impl Document {
  pub fn parse(source: &str) -> Result<Self, YerbaError> {
    let tree = yaml_parser::parse(source).map_err(|error| YerbaError::ParseError(format!("{}", error)))?;

    check_duplicate_keys(&tree)?;

    Ok(Document {
      root: tree,
      path: None,
      generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
      line_index: OnceLock::new(),
    })
  }

  pub fn generation(&self) -> u64 {
    self.generation
  }

  pub fn parse_file(path: impl AsRef<Path>) -> Result<Self, YerbaError> {
    let path = path.as_ref();
    let source = fs::read_to_string(path)?;

    let mut document = Self::parse(&source)?;

    document.path = Some(path.to_path_buf());

    Ok(document)
  }

  pub fn save(&self) -> Result<(), YerbaError> {
    let path = self
      .path
      .as_ref()
      .ok_or_else(|| YerbaError::IoError(std::io::Error::new(std::io::ErrorKind::NotFound, "no file path associated with this document")))?;

    fs::write(path, self.source_text())?;

    Ok(())
  }

  pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), YerbaError> {
    fs::write(path, self.source_text())?;

    Ok(())
  }

  pub fn source(&self, selector: &str) -> Result<String, YerbaError> {
    let node = self.navigate(selector)?;
    Ok(node.text().to_string())
  }

  pub fn navigate(&self, selector: &str) -> Result<SyntaxNode, YerbaError> {
    Self::validate_selector(selector)?;

    if selector.is_empty() {
      let root = Root::cast(self.root.clone()).ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;

      let document = root.documents().next().ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;

      return Ok(document.syntax().clone());
    }

    let nodes = self.navigate_all_compact(selector);

    match nodes.len() {
      0 => Err(YerbaError::SelectorNotFound(selector.to_string())),
      1 => Ok(nodes.into_iter().next().unwrap()),
      _ => Err(YerbaError::AmbiguousSelector(selector.to_string(), nodes.len())),
    }
  }

  pub fn navigate_all_compact(&self, selector: &str) -> Vec<SyntaxNode> {
    self.navigate_all(selector).into_iter().flatten().collect()
  }

  pub(crate) fn refuse_flow_target(&self, selector: &str) -> Result<(), YerbaError> {
    if self.navigate_all_compact(selector).iter().any(in_flow_collection) {
      return Err(YerbaError::FlowCollectionNotWritable(selector.to_string()));
    }

    Ok(())
  }

  pub fn navigate_all(&self, selector: &str) -> Vec<Option<SyntaxNode>> {
    if Document::validate_selector(selector).is_err() {
      return Vec::new();
    }

    let parsed = crate::selector::Selector::parse(selector);

    let root = match Root::cast(self.root.clone()) {
      Some(root) => root,
      None => return Vec::new(),
    };

    let document = match root.documents().next() {
      Some(document) => document,
      None => return Vec::new(),
    };

    let mut current_nodes: Vec<Option<SyntaxNode>> = vec![Some(document.syntax().clone())];

    if parsed.is_empty() {
      if let Some(sequence) = find_block_sequence(document.syntax()) {
        current_nodes = sequence.entries().map(|entry| Some(entry.syntax().clone())).collect();
      }

      return current_nodes;
    }

    let segments = parsed.segments();

    for (i, segment) in segments.iter().enumerate() {
      let is_wildcard = matches!(segment, crate::selector::SelectorSegment::AllItems | crate::selector::SelectorSegment::AllKeys);
      let has_remaining = i + 1 < segments.len();
      let mut next_nodes: Vec<Option<SyntaxNode>> = Vec::new();

      for maybe_node in &current_nodes {
        match maybe_node {
          None => next_nodes.push(None),
          Some(node) => {
            let resolved = resolve_segment(node, segment);

            if is_wildcard && has_remaining {
              let remaining = &segments[i + 1..];

              for item in &resolved {
                let results = navigate_remaining(item, remaining);

                if results.is_empty() {
                  next_nodes.push(None);
                } else {
                  for result in results {
                    next_nodes.push(Some(result));
                  }
                }
              }

              return next_nodes;
            } else if is_wildcard {
              for item in resolved {
                next_nodes.push(Some(item));
              }
            } else if resolved.is_empty() {
              return Vec::new();
            } else {
              for item in resolved {
                next_nodes.push(Some(item));
              }
            }
          }
        }
      }

      current_nodes = next_nodes;

      if current_nodes.iter().all(|n| n.is_none()) {
        break;
      }
    }

    current_nodes
  }

  pub fn validate_selector(selector: &str) -> Result<(), YerbaError> {
    if selector.ends_with('.') {
      return Err(YerbaError::ParseError(format!("invalid selector: trailing dot in '{}'", selector)));
    }

    if selector.contains("..") {
      return Err(YerbaError::ParseError(format!("invalid selector: double dot in '{}'", selector)));
    }

    if selector.starts_with('.') {
      return Err(YerbaError::ParseError(format!("invalid selector: leading dot in '{}'", selector)));
    }

    if selector.contains('[') && !selector.contains(']') {
      return Err(YerbaError::ParseError(format!("invalid selector: unclosed bracket in '{}'", selector)));
    }

    Ok(())
  }

  fn replace_token(&mut self, token: &SyntaxToken, new_text: &str) -> Result<(), YerbaError> {
    let range = token.text_range();

    self.apply_edit(range, new_text)
  }

  fn insert_after_node(&mut self, node: &SyntaxNode, text: &str) -> Result<(), YerbaError> {
    let end: usize = node.text_range().end().into();
    let source = self.source_text();

    let rest = &source[end..];
    let line_end = rest.find('\n').unwrap_or(rest.len());
    let trailing = &rest[..line_end];

    let position = if let Some(comment_start) = trailing.find('#') {
      let _ = comment_start;
      rowan::TextSize::from((end + line_end) as u32)
    } else {
      node.text_range().end()
    };

    let range = TextRange::new(position, position);

    self.apply_edit(range, text)
  }

  fn remove_map_entry(&mut self, entry: &BlockMapEntry) -> Result<(), YerbaError> {
    let entry_node = entry.syntax();
    let entry_range = entry_node.text_range();

    let has_block_value = entry
      .value()
      .map(|value| {
        value
          .syntax()
          .descendants()
          .any(|descendant| descendant.kind() == SyntaxKind::BLOCK_SEQ || descendant.kind() == SyntaxKind::BLOCK_MAP)
      })
      .unwrap_or(false);

    if !has_block_value {
      return self.remove_node(entry_node);
    }

    let source = self.source_text();

    let (start, end) = match preceding_whitespace_token(entry_node) {
      Some(whitespace_token) => {
        let whitespace_text = whitespace_token.text();
        let whitespace_start = whitespace_token.text_range().start();

        let start = whitespace_text
          .rfind('\n')
          .map(|offset| whitespace_start + TextSize::from(offset as u32))
          .unwrap_or(whitespace_start);

        (start, entry_range.end())
      }

      None => {
        let entry_end: usize = entry_range.end().into();
        let line_start = line_start_at(&source, entry_range.start().into());
        let after_entry = source[entry_end..].find('\n').map(|offset| entry_end + offset + 1).unwrap_or(entry_end);

        (TextSize::from(line_start as u32), TextSize::from(after_entry as u32))
      }
    };

    self.apply_edit(TextRange::new(start, end), "")
  }

  fn remove_node(&mut self, node: &SyntaxNode) -> Result<(), YerbaError> {
    let inline_comment = self.find_inline_comment(node);
    let range = removal_range(node);

    if let Some((comment_text, comment_end)) = inline_comment {
      let indent = preceding_whitespace_indent(node);
      let replacement = format!("\n{}{}", indent, comment_text);
      let expanded_range = TextRange::new(range.start(), comment_end);

      self.apply_edit(expanded_range, &replacement)
    } else {
      self.apply_edit(range, "")
    }
  }

  fn find_inline_comment(&self, node: &SyntaxNode) -> Option<(String, rowan::TextSize)> {
    let mut sibling = node.next_sibling_or_token();

    while let Some(ref element) = sibling {
      match element {
        rowan::NodeOrToken::Token(token) => {
          if token.kind() == SyntaxKind::COMMENT {
            return Some((token.text().to_string(), token.text_range().end()));
          } else if token.kind() == SyntaxKind::WHITESPACE {
            if token.text().contains('\n') {
              return None;
            }
          } else {
            return None;
          }
        }
        _ => return None,
      }

      sibling = match element {
        rowan::NodeOrToken::Token(token) => token.next_sibling_or_token(),
        rowan::NodeOrToken::Node(node) => node.next_sibling_or_token(),
      };
    }

    None
  }

  fn reorder_entries<T>(&mut self, parent: &SyntaxNode, entries: &[T], from: usize, to: usize) -> Result<(), YerbaError>
  where
    T: rowan::ast::AstNode<Language = yaml_parser::YamlLanguage>,
  {
    let length = entries.len();

    if from >= length {
      return Err(YerbaError::IndexOutOfBounds(from, length));
    }

    if to >= length {
      return Err(YerbaError::IndexOutOfBounds(to, length));
    }

    let (groups, range) = collect_groups_with_range(parent);

    let mut reordered = groups.clone();
    let item = reordered.remove(from);
    reordered.insert(to, item);

    let indent = entries.get(1).map(|entry| preceding_whitespace_indent(entry.syntax())).unwrap_or_default();

    let text = rebuild_from_groups(&reordered, &indent, true);

    self.apply_edit(range, &text)
  }

  fn apply_edit(&mut self, range: TextRange, replacement: &str) -> Result<(), YerbaError> {
    self.apply_edits(vec![(range, replacement.to_string())])
  }

  fn apply_edits(&mut self, mut edits: Vec<(TextRange, String)>) -> Result<(), YerbaError> {
    if edits.is_empty() {
      return Ok(());
    }

    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start()));

    if let Some(overlap) = edits.windows(2).find(|pair| pair[1].0.end() > pair[0].0.start()) {
      return Err(YerbaError::ParseError(format!(
        "conflicting edits at line {}",
        self.line_index().line_at(overlap[0].0.start().into())
      )));
    }

    let mut new_source = self.source_text();

    for (range, replacement) in edits {
      let start: usize = range.start().into();
      let end: usize = range.end().into();

      new_source.replace_range(start..end, &replacement);
    }

    self.reparse(&new_source)
  }

  fn source_text(&self) -> String {
    self.root.text().to_string()
  }

  fn line_index(&self) -> &LineIndex {
    self.line_index.get_or_init(|| LineIndex::new(&self.source_text()))
  }

  fn reparse(&mut self, new_source: &str) -> Result<(), YerbaError> {
    let document = Self::parse(new_source)?;
    let path = self.path.take();

    *self = document;
    self.path = path;

    Ok(())
  }
}

impl std::fmt::Display for Document {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}", self.root.text())
  }
}

fn check_duplicate_keys(root: &SyntaxNode) -> Result<(), YerbaError> {
  for node in root.descendants() {
    if let Some(map) = BlockMap::cast(node) {
      let mut seen: std::collections::HashMap<String, rowan::TextSize> = std::collections::HashMap::new();

      for entry in map.entries() {
        if let Some(key) = entry.key() {
          if let Some(key_text) = extract_scalar_text(key.syntax()) {
            let offset = key.syntax().text_range().start();

            if let Some(&first_offset) = seen.get(&key_text) {
              let source = root.text().to_string();
              let first_line = line_at(&source, first_offset.into());
              let duplicate_line = line_at(&source, offset.into());
              let line_content = source.lines().nth(duplicate_line - 1).unwrap_or("").to_string();

              return Err(YerbaError::DuplicateKey {
                key: key_text,
                first_line,
                duplicate_line,
                line_content,
              });
            }

            seen.insert(key_text, offset);
          }
        }
      }
    }
  }

  Ok(())
}

pub(crate) fn compute_location(index: &LineIndex, start_offset: usize, end_offset: usize) -> Location {
  let start = start_offset.min(index.source_length());
  let end = end_offset.min(index.source_length());

  Location {
    start_offset: start,
    end_offset: end,
    start_line: index.line_at(start),
    start_column: index.column_at(start),
    end_line: index.line_at(end),
    end_column: index.column_at(end),
    start_character_column: index.character_column_at(start),
    end_character_column: index.character_column_at(end),
  }
}

pub fn collect_selectors(value: &yaml_serde::Value, prefix: &str, selectors: &mut Vec<String>) {
  match value {
    yaml_serde::Value::Mapping(map) => {
      for (key, child) in map {
        if let yaml_serde::Value::String(key_string) = key {
          let selector = if prefix.is_empty() {
            key_string.clone()
          } else {
            format!("{}.{}", prefix, key_string)
          };

          selectors.push(selector.clone());
          collect_selectors(child, &selector, selectors);
        }
      }
    }

    yaml_serde::Value::Sequence(sequence) => {
      let bracket_prefix = format!("{}[]", prefix);
      selectors.push(bracket_prefix.clone());

      for item in sequence {
        collect_selectors(item, &bracket_prefix, selectors);
      }
    }

    _ => {}
  }
}

pub(crate) fn node_to_yaml_value(node: &SyntaxNode) -> yaml_serde::Value {
  match first_collection(node) {
    Some(FirstCollection::Sequence(sequence)) => {
      let values: Vec<yaml_serde::Value> = sequence.entries().map(|entry| node_to_yaml_value(entry.syntax())).collect();

      return yaml_serde::Value::Sequence(values);
    }

    Some(FirstCollection::Map(map)) => {
      let mut mapping = yaml_serde::Mapping::new();

      for entry in map.entries() {
        let key = entry.key().and_then(|key_node| extract_scalar_text(key_node.syntax())).unwrap_or_default();

        let value = entry
          .value()
          .map(|value_node| node_to_yaml_value(value_node.syntax()))
          .unwrap_or(yaml_serde::Value::Null);

        mapping.insert(yaml_serde::Value::String(key), value);
      }

      return yaml_serde::Value::Mapping(mapping);
    }

    None => {}
  }

  if let Some(block_scalar) = node.descendants().find(|child| child.kind() == SyntaxKind::BLOCK_SCALAR) {
    return yaml_serde::Value::String(extract_block_scalar(&block_scalar));
  }

  if node
    .descendants()
    .any(|descendant| descendant.kind() == SyntaxKind::FLOW_SEQ || descendant.kind() == SyntaxKind::FLOW_MAP)
  {
    let text = node.text().to_string().trim().to_string();

    if let Ok(value) = yaml_serde::from_str(&text) {
      return value;
    }
  }

  if let Some(scalar) = extract_scalar(node) {
    use crate::syntax::{resolve_scalar, PlainScalar};

    return match resolve_scalar(&scalar) {
      PlainScalar::Null => yaml_serde::Value::Null,
      PlainScalar::Boolean(boolean) => yaml_serde::Value::Bool(boolean),
      PlainScalar::Integer(integer) => yaml_serde::Value::Number(match i64::try_from(integer) {
        Ok(integer) => yaml_serde::Number::from(integer),
        Err(_) => yaml_serde::Number::from(integer as u64),
      }),
      PlainScalar::Float(float) => yaml_serde::Value::Number(yaml_serde::Number::from(float)),
      PlainScalar::String => yaml_serde::Value::String(scalar.text),
    };
  }

  let text = node.text().to_string();

  yaml_serde::from_str(&text).unwrap_or(yaml_serde::Value::String(text))
}

pub(crate) fn parse_condition(condition: &str) -> Option<(String, &str, String)> {
  const OPERATORS: [(&str, &str); 4] = [(" not_contains ", "not_contains"), (" contains ", "contains"), ("!=", "!="), ("==", "==")];

  let (left, operator, right) = OPERATORS.iter().find_map(|(pattern, operator)| {
    condition
      .find(pattern)
      .map(|index| (condition[..index].trim(), *operator, condition[index + pattern.len()..].trim()))
  })?;

  let right = right
    .trim_start_matches('"')
    .trim_end_matches('"')
    .trim_start_matches('\'')
    .trim_end_matches('\'');

  Some((left.to_string(), operator, right.to_string()))
}

fn navigate_remaining(node: &SyntaxNode, segments: &[crate::selector::SelectorSegment]) -> Vec<SyntaxNode> {
  let mut current_nodes = vec![node.clone()];

  for segment in segments {
    let mut next_nodes = Vec::new();

    for current in &current_nodes {
      next_nodes.extend(resolve_segment(current, segment));
    }

    if next_nodes.is_empty() {
      return Vec::new();
    }

    current_nodes = next_nodes;
  }

  current_nodes
}

fn resolve_segment(node: &SyntaxNode, segment: &crate::selector::SelectorSegment) -> Vec<SyntaxNode> {
  use crate::selector::SelectorSegment;

  match segment {
    SelectorSegment::AllItems => {
      if let Some(sequence) = find_block_sequence(node) {
        sequence.entries().map(|entry| entry.syntax().clone()).collect()
      } else if let Some(sequence) = find_flow_sequence(node) {
        flow_sequence_entries(&sequence)
      } else {
        Vec::new()
      }
    }

    SelectorSegment::Index(index) => {
      if let Some(sequence) = find_block_sequence(node) {
        sequence.entries().nth(*index).map(|entry| vec![entry.syntax().clone()]).unwrap_or_default()
      } else if let Some(sequence) = find_flow_sequence(node) {
        flow_sequence_entries(&sequence)
          .into_iter()
          .nth(*index)
          .map(|entry| vec![entry])
          .unwrap_or_default()
      } else {
        Vec::new()
      }
    }

    SelectorSegment::IndexFromEnd(_) => {
      if let Some(sequence) = find_block_sequence(node) {
        segment
          .sequence_index(sequence.entries().count())
          .and_then(|index| sequence.entries().nth(index))
          .map(|entry| vec![entry.syntax().clone()])
          .unwrap_or_default()
      } else if let Some(sequence) = find_flow_sequence(node) {
        let entries = flow_sequence_entries(&sequence);

        segment
          .sequence_index(entries.len())
          .and_then(|index| entries.into_iter().nth(index))
          .map(|entry| vec![entry])
          .unwrap_or_default()
      } else {
        Vec::new()
      }
    }

    SelectorSegment::AllKeys => {
      if let Some(map) = find_block_map(node) {
        map.entries().filter_map(|entry| entry.value().map(|value| value.syntax().clone())).collect()
      } else if let Some(map) = find_flow_map(node) {
        flow_map_entries(&map)
          .into_iter()
          .filter_map(|entry| entry.value().map(|value| value.syntax().clone()))
          .collect()
      } else {
        Vec::new()
      }
    }

    SelectorSegment::Key(key) => {
      if let Some(map) = find_block_map(node) {
        if let Some(entry) = find_entry_by_key(&map, key) {
          if let Some(value) = entry.value() {
            return vec![value.syntax().clone()];
          }
        }

        return Vec::new();
      }

      if let Some(map) = find_flow_map(node) {
        if let Some(entry) = find_flow_entry_by_key(&map, key) {
          if let Some(value) = entry.value() {
            return vec![value.syntax().clone()];
          }
        }
      }

      Vec::new()
    }
  }
}

pub(crate) fn navigate_from_node(node: &SyntaxNode, selector: &str) -> Vec<SyntaxNode> {
  let parsed = crate::selector::Selector::parse(selector);

  navigate_remaining(node, parsed.segments())
}

#[derive(Debug, Clone)]
pub(crate) struct EntryGroup {
  pub(crate) separator: String,
  pub(crate) preceding: String,
  pub(crate) gap: String,
  pub(crate) body: String,
}

impl EntryGroup {
  pub(crate) fn full_text(&self) -> String {
    if self.preceding.is_empty() {
      self.body.clone()
    } else {
      format!("{}{}{}", self.preceding, self.gap, self.body)
    }
  }
}

pub(crate) fn collect_blank_line_edits(node: &SyntaxNode, blank_lines: usize, edits: &mut Vec<(TextRange, String)>) {
  use crate::syntax::preceding_whitespace_token;

  if let Some(whitespace_token) = preceding_whitespace_token(node).map(leading_comment_whitespace) {
    let whitespace_text = whitespace_token.text();
    let newline_count = whitespace_text.chars().filter(|character| *character == '\n').count();

    let indent = whitespace_text.rfind('\n').map(|position| &whitespace_text[position + 1..]).unwrap_or("");

    let desired_newlines = blank_lines + 1;

    if newline_count != desired_newlines {
      let new_whitespace = format!("{}{}", "\n".repeat(desired_newlines), indent);

      edits.push((whitespace_token.text_range(), new_whitespace));
    }
  }
}

fn leading_comment_whitespace(whitespace_token: SyntaxToken) -> SyntaxToken {
  let mut current = whitespace_token;

  loop {
    if current.text().matches('\n').count() != 1 {
      return current;
    }

    let Some(comment) = current.prev_sibling_or_token().and_then(|sibling| sibling.into_token()) else {
      return current;
    };

    if comment.kind() != SyntaxKind::COMMENT {
      return current;
    }

    let Some(previous) = comment.prev_sibling_or_token().and_then(|sibling| sibling.into_token()) else {
      return current;
    };

    if previous.kind() != SyntaxKind::WHITESPACE || !previous.text().contains('\n') {
      return current;
    }

    current = previous;
  }
}

fn collect_entry_groups(parent: &SyntaxNode) -> Vec<EntryGroup> {
  let mut groups: Vec<EntryGroup> = Vec::new();
  let mut buffer = String::new();

  for child in parent.children_with_tokens() {
    let is_entry = child.as_node().is_some() && matches!(child.as_node().unwrap().kind(), SyntaxKind::BLOCK_MAP_ENTRY | SyntaxKind::BLOCK_SEQ_ENTRY);

    if is_entry {
      let entry_text = child.as_node().unwrap().text().to_string();

      if groups.is_empty() {
        let (preceding, gap) = split_gap(buffer.trim_start_matches('\n'));

        groups.push(EntryGroup {
          separator: String::new(),
          preceding,
          gap,
          body: entry_text,
        });
      } else {
        let (trailing, separator, preceding) = split_at_blank_line(&buffer);
        let (preceding, gap) = split_gap(&preceding);

        if let Some(last) = groups.last_mut() {
          last.body.push_str(&trailing);
        }

        groups.push(EntryGroup {
          separator,
          preceding,
          gap,
          body: entry_text,
        });
      }

      buffer.clear();
    } else {
      let text = match &child {
        rowan::NodeOrToken::Node(node) => node.text().to_string(),
        rowan::NodeOrToken::Token(token) => token.text().to_string(),
      };

      buffer.push_str(&text);
    }
  }

  if let Some(last) = groups.last_mut() {
    let trimmed = buffer.trim_end_matches(['\n', ' ', '\t']);

    if !trimmed.is_empty() {
      last.body.push_str(trimmed);
    }
  }

  for group in &mut groups {
    let trimmed = group.body.trim_end_matches(['\n', ' ', '\t']);

    group.body = trimmed.to_string();
  }

  groups
}

fn split_at_blank_line(text: &str) -> (String, String, String) {
  if let Some(position) = text.find("\n\n") {
    let trailing = text[..position].to_string();
    let rest = &text[position..];
    let content_start = rest.len() - rest.trim_start_matches('\n').len();
    let separator = rest[..content_start].to_string();
    let preceding = rest[content_start..].to_string();

    (trailing, separator, preceding)
  } else {
    (text.to_string(), String::new(), String::new())
  }
}

fn split_gap(text: &str) -> (String, String) {
  let content = text.trim_end_matches(['\n', ' ', '\t']);
  let newlines = text[content.len()..].matches('\n').count().max(1);

  (content.to_string(), "\n".repeat(newlines))
}

pub(crate) fn collect_preceding_sibling_comments(parent: &SyntaxNode) -> (String, String, Option<rowan::TextSize>) {
  let mut comments: Vec<(String, usize)> = Vec::new();
  let mut newlines = 0;
  let mut earliest_start = None;
  let mut node = parent.clone();

  loop {
    let mut sibling = node.prev_sibling_or_token();

    while let Some(ref element) = sibling {
      match element {
        rowan::NodeOrToken::Token(token) => {
          if token.kind() == SyntaxKind::COMMENT {
            comments.push((token.text().to_string(), newlines));
            newlines = 0;
            earliest_start = Some(token.text_range().start());
          } else if token.kind() == SyntaxKind::WHITESPACE {
            newlines += token.text().matches('\n').count();
          } else {
            break;
          }
        }
        _ => break,
      }

      sibling = match element {
        rowan::NodeOrToken::Token(token) => token.prev_sibling_or_token(),
        rowan::NodeOrToken::Node(node) => node.prev_sibling_or_token(),
      };
    }

    if !comments.is_empty() || sibling.is_some() {
      break;
    }

    match node.parent() {
      Some(parent) if parent.kind() == SyntaxKind::BLOCK || parent.kind() == SyntaxKind::DOCUMENT || parent.kind() == SyntaxKind::BLOCK_MAP_VALUE => {
        node = parent
      }
      _ => break,
    }
  }

  let gap = "\n".repeat(comments.first().map_or(1, |(_, newlines)| (*newlines).max(1)));

  comments.reverse();

  let text = comments
    .iter()
    .enumerate()
    .map(|(index, (comment, newlines))| {
      if index + 1 < comments.len() {
        format!("{}{}", comment, "\n".repeat((*newlines).max(1)))
      } else {
        comment.clone()
      }
    })
    .collect();

  (text, gap, earliest_start)
}

pub(crate) fn collect_groups_with_range(parent: &SyntaxNode) -> (Vec<EntryGroup>, TextRange) {
  let mut groups = collect_entry_groups(parent);

  let (sibling_comments, sibling_gap, earliest_start) = collect_preceding_sibling_comments(parent);

  if !sibling_comments.is_empty() {
    if let Some(first) = groups.first_mut() {
      if first.preceding.is_empty() {
        first.preceding = sibling_comments;
        first.gap = sibling_gap;
      } else {
        first.preceding = format!("{}{}{}", sibling_comments, sibling_gap, first.preceding);
      }
    }
  }

  let range = match earliest_start {
    Some(start) => TextRange::new(start, parent.text_range().end()),
    None => parent.text_range(),
  };

  (groups, range)
}

pub(crate) fn rebuild_from_groups(groups: &[EntryGroup], indent: &str, preserve_separators: bool) -> String {
  let default_separator = if preserve_separators {
    groups
      .iter()
      .find(|group| !group.separator.is_empty())
      .map(|group| group.separator.clone())
      .unwrap_or_else(|| "\n".to_string())
  } else {
    "\n".to_string()
  };

  groups
    .iter()
    .enumerate()
    .map(|(index, group)| {
      if index == 0 {
        group.full_text()
      } else {
        let separator = if preserve_separators && !group.separator.is_empty() {
          &group.separator
        } else {
          &default_separator
        };

        if group.preceding.is_empty() {
          format!("{}{}{}", separator, indent, group.body)
        } else {
          format!("{}{}{}{}{}", separator, group.preceding, group.gap, indent, group.body)
        }
      }
    })
    .collect()
}
