use super::*;

fn is_plain_writable(value: &str) -> bool {
  crate::syntax::is_plain_safe(value) && !crate::syntax::is_yaml_non_string(value) && !crate::syntax::resolves_to_non_string_in_psych(value)
}

fn scalar_replacement_text(value: &str, kind: SyntaxKind) -> String {
  let representable = match kind {
    SyntaxKind::PLAIN_SCALAR => is_plain_writable(value),
    SyntaxKind::SINGLE_QUOTED_SCALAR => crate::syntax::is_single_quotable(value),
    _ => true,
  };

  if !representable {
    return format_scalar_value(value, SyntaxKind::DOUBLE_QUOTED_SCALAR);
  }

  format_scalar_value(value, kind)
}

fn holds_collection(node: &SyntaxNode) -> bool {
  node.descendants().any(|descendant| {
    matches!(
      descendant.kind(),
      SyntaxKind::BLOCK_MAP | SyntaxKind::BLOCK_SEQ | SyntaxKind::FLOW_MAP | SyntaxKind::FLOW_SEQ
    )
  })
}

struct ValueSpan {
  range: TextRange,
  separated: bool,
  comment: Option<String>,
}

fn value_span(node: &SyntaxNode) -> Option<ValueSpan> {
  let (container, separator_kind) = match node.kind() {
    SyntaxKind::BLOCK_MAP_VALUE | SyntaxKind::FLOW_MAP_VALUE => (node.parent()?, SyntaxKind::COLON),
    SyntaxKind::BLOCK_SEQ_ENTRY => (node.clone(), SyntaxKind::MINUS),

    SyntaxKind::FLOW_SEQ_ENTRY => {
      return Some(ValueSpan {
        range: node.text_range(),
        separated: false,
        comment: None,
      })
    }

    _ => return None,
  };

  let mut elements = container
    .children_with_tokens()
    .skip_while(|element| element.as_token().map(|token| token.kind() != separator_kind).unwrap_or(true));

  let separator = elements.next()?.into_token()?;
  let mut comment = None;

  for element in elements {
    match element.into_token() {
      Some(token) if token.kind() == SyntaxKind::COMMENT => comment = Some(token.text().trim_end().to_string()),
      Some(token) if token.kind() == SyntaxKind::WHITESPACE && token.text().contains('\n') => break,
      Some(_) => {}
      None => break,
    }
  }

  Some(ValueSpan {
    range: TextRange::new(separator.text_range().end(), node.text_range().end()),
    separated: true,
    comment,
  })
}

fn scalar_edit(source: &str, node: &SyntaxNode, value: &str, plain: bool) -> Option<(TextRange, String)> {
  if let Some(block_scalar) = node.descendants().find(|child| child.kind() == SyntaxKind::BLOCK_SCALAR) {
    if plain {
      return Some((block_scalar.text_range(), value.to_string()));
    }

    return Some(Document::block_scalar_edit(source, &block_scalar, value));
  }

  if holds_collection(node) {
    let replacement = if plain { value.to_string() } else { crate::syntax::quote_scalar(value) };

    return value_span(node).map(|span| (span.range, replacement_text(&span, &replacement)));
  }

  let scalar_token = find_scalar_token(node)?;

  let replacement = if plain {
    value.to_string()
  } else {
    scalar_replacement_text(value, scalar_token.kind())
  };

  Some((scalar_token.text_range(), replacement))
}

/// The line breaks below a block scalar, without the whitespace-only lines that belong to its old value because they are deeper than the content.
fn blank_lines_below(whitespace: &str, content_indent: usize) -> String {
  let mut lines: Vec<&str> = whitespace.split('\n').collect();
  let last_of_value = lines.iter().rposition(|line| line.trim_end_matches('\r').len() > content_indent);

  if let Some(position) = last_of_value {
    lines.drain(1..=position);
  }

  lines.join("\n").replace([' ', '\t'], "")
}

fn replacement_text(span: &ValueSpan, value: &str) -> String {
  let mut text = if span.separated { format!(" {}", value) } else { value.to_string() };

  if let Some(comment) = &span.comment {
    text.push(' ');
    text.push_str(comment);
  }

  text
}

impl Document {
  pub fn set(&mut self, selector: &str, value: &str) -> Result<(), YerbaError> {
    self.set_with(selector, value, false)
  }

  pub fn set_all(&mut self, selector: &str, value: &str) -> Result<(), YerbaError> {
    self.set_all_with(selector, value, false)
  }

  pub fn set_all_plain(&mut self, selector: &str, value: &str) -> Result<(), YerbaError> {
    self.set_all_with(selector, value, true)
  }

  fn set_all_with(&mut self, selector: &str, value: &str, plain: bool) -> Result<(), YerbaError> {
    let nodes = self.navigate_all_compact(selector);

    if nodes.is_empty() {
      return Err(YerbaError::SelectorNotFound(selector.to_string()));
    }

    let source = self.source_text();
    let edits = nodes.iter().filter_map(|node| scalar_edit(&source, node, value, plain)).collect();

    self.apply_edits(edits)
  }

  pub fn set_where(
    &mut self,
    container_selector: &str,
    relative_selector: &str,
    value: &str,
    condition: &str,
    all: bool,
    plain: bool,
  ) -> Result<usize, YerbaError> {
    validate_item_condition(condition)?;

    let items = self.navigate_all_compact(container_selector);

    if items.is_empty() {
      return Err(YerbaError::SelectorNotFound(container_selector.to_string()));
    }

    let source = self.source_text();
    let mut targets: Vec<SyntaxNode> = Vec::new();

    for item in &items {
      if !self.evaluate_condition_on_node(item, condition) {
        continue;
      }

      targets.extend(navigate_from_node(item, relative_selector));
    }

    if targets.is_empty() {
      return Ok(0);
    }

    if !all && targets.len() > 1 {
      let selector = if container_selector.is_empty() {
        relative_selector.to_string()
      } else {
        format!("{}.{}", container_selector, relative_selector)
      };

      return Err(YerbaError::AmbiguousSelector(selector, targets.len()));
    }

    let edits: Vec<(TextRange, String)> = targets.iter().filter_map(|node| scalar_edit(&source, node, value, plain)).collect();
    let count = edits.len();

    self.apply_edits(edits)?;

    Ok(count)
  }

  pub fn set_scalar_style(&mut self, selector: &str, style: &QuoteStyle) -> Result<(), YerbaError> {
    let current_node = self.navigate(selector)?;
    let scalar_token = find_scalar_token(&current_node).ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;

    let current_kind = scalar_token.kind();
    let target_kind = style.to_syntax_kind();

    if current_kind == target_kind {
      return Ok(());
    }

    let raw_value = match raw_scalar_value(&scalar_token) {
      Some(value) => value,
      None => return Ok(()),
    };

    let new_text = format_scalar_value(&raw_value, target_kind);

    self.replace_token(&scalar_token, &new_text)
  }

  pub fn set_plain(&mut self, selector: &str, value: &str) -> Result<(), YerbaError> {
    self.set_with(selector, value, true)
  }

  fn set_with(&mut self, selector: &str, value: &str, plain: bool) -> Result<(), YerbaError> {
    let current_node = match self.navigate(selector) {
      Ok(node) => node,
      Err(error) => return self.set_valueless_entry(selector, value, plain).unwrap_or(Err(error)),
    };

    if let Some(block_scalar) = current_node.descendants().find(|node| node.kind() == SyntaxKind::BLOCK_SCALAR) {
      if plain {
        return self.apply_edit(block_scalar.text_range(), value);
      }

      let source = self.source_text();
      let (range, new_text) = Self::block_scalar_edit(&source, &block_scalar, value);

      return self.apply_edit(range, &new_text);
    }

    if holds_collection(&current_node) {
      let span = value_span(&current_node).ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;
      let replacement = if plain { value.to_string() } else { crate::syntax::quote_scalar(value) };

      return self.apply_edit(span.range, &replacement_text(&span, &replacement));
    }

    let scalar_token = find_scalar_token(&current_node).ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;

    if plain {
      return self.replace_token(&scalar_token, value);
    }

    let new_text = scalar_replacement_text(value, scalar_token.kind());

    self.replace_token(&scalar_token, &new_text)
  }

  fn set_valueless_entry(&mut self, selector: &str, value: &str, plain: bool) -> Option<Result<(), YerbaError>> {
    let entry = self.find_entry(selector)?;

    if BlockMapEntry::cast(entry.clone())?.value().is_some() {
      return None;
    }

    let colon = entry.children_with_tokens().find(|element| element.kind() == SyntaxKind::COLON)?;
    let text = if plain {
      value.to_string()
    } else {
      scalar_replacement_text(value, SyntaxKind::PLAIN_SCALAR)
    };

    Some(self.apply_edit(TextRange::empty(colon.text_range().end()), &format!(" {}", text)))
  }

  fn block_scalar_edit(source: &str, block_scalar: &SyntaxNode, value: &str) -> (TextRange, String) {
    let range = block_scalar.text_range();

    if value.is_empty() {
      return (range, "\"\"".to_string());
    }

    if !value.contains('\n') {
      return (range, format_scalar_value(value, SyntaxKind::DOUBLE_QUOTED_SCALAR));
    }

    let body = value.trim_end_matches('\n');
    let trailing_newlines = value.len() - body.len();

    if body.is_empty() {
      return (range, format_scalar_value(value, SyntaxKind::DOUBLE_QUOTED_SCALAR));
    }

    let current_header = block_scalar_header_text(block_scalar);
    let parsed_header = parse_block_scalar_header(&current_header);
    let (style, chomping) = Self::block_scalar_style_for(parsed_header, body, trailing_newlines);

    let starts_with_whitespace = body.split('\n').find(|line| !line.is_empty()).is_some_and(|line| line.starts_with([' ', '\t']));

    // Keeping the content as deep as it was keeps a comment below it outside of the new value.
    let relative_indent = match block_scalar_relative_indent(block_scalar).unwrap_or(2) {
      indent if starts_with_whitespace => indent.min(9),
      indent => indent,
    };

    let mut header = rewrite_block_scalar_header(&current_header, style, chomping)
      .unwrap_or_else(|| BlockScalarHeader { style, chomping, indent: None }.to_quote_style().block_header().to_string());

    if starts_with_whitespace {
      header = ensure_block_scalar_indent_indicator(&header, relative_indent);
    }

    let indent = " ".repeat(block_scalar_base_indent(block_scalar) + relative_indent);
    let lines: Vec<String> = body
      .split('\n')
      .map(|line| if line.is_empty() { String::new() } else { format!("{}{}", indent, line) })
      .collect();

    let replacement = format!("{}\n{}", header, lines.join("\n"));

    let full_range = TextRange::new(range.start(), block_scalar_trailing_range_end(block_scalar));

    let blank_lines = blank_lines_below(&source[usize::from(range.end())..usize::from(full_range.end())], indent.len());

    match chomping {
      Chomping::Strip => (full_range, format!("{}{}", replacement, blank_lines)),
      Chomping::Clip if blank_lines.is_empty() => (full_range, format!("{}\n", replacement)),
      Chomping::Clip => (full_range, format!("{}{}", replacement, blank_lines)),
      Chomping::Keep => (full_range, format!("{}{}", replacement, "\n".repeat(trailing_newlines))),
    }
  }

  /// Keeps the current style and chomping when they can represent the value, and picks ones that can otherwise.
  fn block_scalar_style_for(current: Option<BlockScalarHeader>, body: &str, trailing_newlines: usize) -> (BlockScalarStyle, Chomping) {
    let folds_unchanged = fold_block_lines(&body.split('\n').collect::<Vec<_>>()) == body;

    let style = match current {
      Some(header) if header.style == BlockScalarStyle::Folded && folds_unchanged => BlockScalarStyle::Folded,
      _ => BlockScalarStyle::Literal,
    };

    let chomping = match (current.map(|header| header.chomping), trailing_newlines) {
      (_, 0) => Chomping::Strip,
      (Some(Chomping::Keep), _) => Chomping::Keep,
      (_, 1) => Chomping::Clip,
      _ => Chomping::Keep,
    };

    (style, chomping)
  }
}
