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

    let raw_header_line = block_scalar_header_text(block_scalar);
    let parsed_header = parse_block_scalar_header(&raw_header_line);
    let chomping = parsed_header.map(|header| header.chomping).unwrap_or(Chomping::Strip);
    let relative_indent = parsed_header.and_then(|header| header.indent).unwrap_or(2);
    let needs_explicit_indent =
      parsed_header.is_some_and(|header| header.indent.is_none()) && value.split('\n').find(|line| !line.is_empty()).is_some_and(|line| line.starts_with(' '));
    let header_line = if needs_explicit_indent {
      ensure_block_scalar_indent_indicator(&raw_header_line, relative_indent)
    } else {
      raw_header_line
    };
    let content_indent = block_scalar_base_indent(block_scalar) + relative_indent;
    let indent = " ".repeat(content_indent);

    let format_lines = |body: &str| {
      body
        .split('\n')
        .map(|line| if line.is_empty() { String::new() } else { format!("{}{}", indent, line) })
        .collect::<Vec<_>>()
        .join("\n")
    };

    match chomping {
      Chomping::Strip => {
        let body = value.trim_end_matches('\n');

        if body.is_empty() {
          return (range, format_scalar_value(value, SyntaxKind::DOUBLE_QUOTED_SCALAR));
        }

        (range, format!("{}\n{}", header_line, format_lines(body)))
      }

      Chomping::Clip => {
        let body = value.trim_end_matches('\n');

        if body.is_empty() {
          return (range, format_scalar_value(value, SyntaxKind::DOUBLE_QUOTED_SCALAR));
        }

        let end_offset: usize = range.end().into();
        let followed_by_linebreak = source[end_offset..].starts_with('\n') || source[end_offset..].starts_with('\r');

        let replacement = if !followed_by_linebreak && value.ends_with('\n') {
          format!("{}\n{}\n", header_line, format_lines(body))
        } else {
          format!("{}\n{}", header_line, format_lines(body))
        };

        (range, replacement)
      }

      Chomping::Keep => {
        let core = value.trim_end_matches('\n');
        let trailing_newlines = value.len() - core.len();

        if trailing_newlines > 0 {
          let trailing_end = block_scalar_trailing_range_end(block_scalar);
          let full_range = TextRange::new(range.start(), trailing_end);
          let replacement = if core.is_empty() {
            format!("{}\n{}", header_line, "\n".repeat(trailing_newlines))
          } else {
            format!("{}\n{}{}", header_line, format_lines(core), "\n".repeat(trailing_newlines))
          };

          (full_range, replacement)
        } else {
          (range, format!("{}\n{}", header_line, format_lines(value)))
        }
      }
    }
  }
}
