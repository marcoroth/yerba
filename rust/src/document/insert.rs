use super::*;

impl Document {
  pub fn append(&mut self, selector: &str, value: &str) -> Result<(), YerbaError> {
    self.insert_into(selector, value, InsertPosition::Last)
  }

  pub fn detect_sequence_quote_style(&self, selector: &str) -> QuoteStyle {
    let try_paths = if selector.is_empty() {
      vec!["[]".to_string(), "[0]".to_string()]
    } else {
      vec![format!("{}[]", selector), format!("{}[0]", selector)]
    };

    for try_path in &try_paths {
      for scalar in self.get_all_typed(try_path) {
        if scalar.kind == SyntaxKind::DOUBLE_QUOTED_SCALAR {
          return QuoteStyle::Double;
        } else if scalar.kind == SyntaxKind::SINGLE_QUOTED_SCALAR {
          return QuoteStyle::Single;
        }
      }
    }

    if let Some(yaml_serde::Value::Sequence(sequence)) = self.get_value(selector).as_ref() {
      if let Some(yaml_serde::Value::Mapping(map)) = sequence.first() {
        if let Some((yaml_serde::Value::String(key_name), _)) = map.iter().next() {
          let deep_selector = if selector.is_empty() {
            format!("[].{}", key_name)
          } else {
            format!("{}[].{}", selector, key_name)
          };

          for scalar in self.get_all_typed(&deep_selector) {
            if scalar.kind == SyntaxKind::DOUBLE_QUOTED_SCALAR {
              return QuoteStyle::Double;
            } else if scalar.kind == SyntaxKind::SINGLE_QUOTED_SCALAR {
              return QuoteStyle::Single;
            }
          }
        }
      }
    }

    QuoteStyle::Plain
  }

  pub fn insert_object(&mut self, selector: &str, json_value: &serde_json::Value, position: InsertPosition) -> Result<(), YerbaError> {
    let quote_style = self.detect_sequence_quote_style(selector);
    let yaml_text = crate::yaml_writer::json_to_yaml_text(json_value, &quote_style, 0);

    self.insert_into(selector, &yaml_text, position)
  }

  pub fn insert_objects(&mut self, selector: &str, json_values: &[serde_json::Value]) -> Result<(), YerbaError> {
    if json_values.is_empty() {
      return Ok(());
    }

    let quote_style = self.detect_sequence_quote_style(selector);
    let current_node = self.navigate(selector)?;

    Self::refuse_flow_sequence(&current_node, selector)?;

    let sequence = find_block_sequence(&current_node).ok_or_else(|| YerbaError::NotASequence(selector.to_string()))?;

    let entries: Vec<_> = sequence.entries().collect();

    if entries.is_empty() {
      return Err(YerbaError::SelectorNotFound(selector.to_string()));
    }

    let indent = entries
      .get(1)
      .or(entries.first())
      .map(|entry| preceding_whitespace_indent(entry.syntax()))
      .unwrap_or_default();

    let mut new_text = String::new();

    for json_value in json_values {
      let yaml_text = crate::yaml_writer::json_to_yaml_text(json_value, &quote_style, 0);
      let new_item = Self::format_sequence_item(&yaml_text, &indent);

      new_text.push_str(&format!("\n{}{}", indent, new_item));
    }

    let last_entry = entries.last().unwrap();

    self.insert_after_node(last_entry.syntax(), &new_text)
  }

  pub fn insert_into(&mut self, selector: &str, value: &str, position: InsertPosition) -> Result<(), YerbaError> {
    self.insert_with(selector, value, position, false)
  }

  pub fn insert_fragment_into(&mut self, selector: &str, value: &str, position: InsertPosition) -> Result<(), YerbaError> {
    self.insert_with(selector, value, position, true)
  }

  fn insert_with(&mut self, selector: &str, value: &str, position: InsertPosition, fragment: bool) -> Result<(), YerbaError> {
    Self::validate_selector(selector)?;
    self.refuse_flow_target(selector)?;

    if let Some((parent_selector, _)) = selector.rsplit_once('.') {
      if let Ok(parent) = self.navigate(parent_selector) {
        let occupied_flow = find_flow_map(&parent).map(|map| !flow_map_entries(&map).is_empty()).unwrap_or(false)
          || find_flow_sequence(&parent)
            .map(|sequence| !flow_sequence_entries(&sequence).is_empty())
            .unwrap_or(false);

        if occupied_flow {
          return Err(YerbaError::FlowCollectionNotWritable(selector.to_string()));
        }
      }
    }

    if crate::selector::Selector::parse(selector)
      .segments()
      .iter()
      .any(|segment| matches!(segment, crate::selector::SelectorSegment::AllKeys))
    {
      return Err(YerbaError::SelectorNotFound(selector.to_string()));
    }

    if let Ok(current_node) = self.navigate(selector) {
      if find_block_sequence(&current_node).is_some()
        || matches!(self.get_value(selector).as_ref(), Some(yaml_serde::Value::Sequence(sequence)) if sequence.is_empty())
      {
        return self.insert_sequence_item(selector, value, position);
      }

      if !crate::selector::Selector::parse(selector).has_wildcard() {
        Self::refuse_flow_sequence(&current_node, selector)?;
      }
    }

    let parsed = crate::selector::Selector::parse(selector);
    let has_wildcard = parsed.has_wildcard() || parsed.has_brackets();
    let (parent_selector, key) = selector.rsplit_once('.').unwrap_or(("", selector));

    if has_wildcard {
      let count = self.navigate_all_compact(parent_selector).len();

      if count == 0 {
        return Ok(());
      }

      for i in (0..count).rev() {
        let nodes = self.navigate_all_compact(parent_selector);

        let node = match nodes.get(i) {
          Some(node) => node.clone(),
          None => continue,
        };

        let map = match find_block_map(&node) {
          Some(map) => map,
          None => {
            let has_empty_flow_map = node
              .descendants()
              .any(|descendant| descendant.kind() == SyntaxKind::FLOW_MAP && !descendant.descendants().any(|child| child.kind() == SyntaxKind::FLOW_MAP_ENTRY));

            if has_empty_flow_map {
              let selectors = self.resolve_selectors(parent_selector);

              if let Some(item_selector) = selectors.get(i) {
                self.replace_empty_inline_map(item_selector, key, value)?;
                continue;
              }
            }

            continue;
          }
        };

        if find_entry_by_key(&map, key).is_some() {
          continue;
        }

        let entries: Vec<_> = map.entries().collect();

        if entries.is_empty() {
          continue;
        }

        let first_entry = entries.first().unwrap();

        let start_col = {
          let offset: usize = first_entry.syntax().text_range().start().into();
          let source = self.source_text();

          column_at(&source, offset)
        };

        let indent = " ".repeat(start_col);
        let new_entry_text = Self::format_map_entry(key, value, &indent, fragment);

        match &position {
          InsertPosition::After(target_key) => {
            let target = find_entry_by_key(&map, target_key);
            let after_node = target.map(|e| e.syntax().clone()).unwrap_or_else(|| entries.last().unwrap().syntax().clone());
            let new_text = format!("\n{}{}", indent, new_entry_text);

            self.insert_after_node(&after_node, &new_text)?;
          }

          InsertPosition::Before(target_key) => {
            if let Some(target_entry) = find_entry_by_key(&map, target_key) {
              let target_range = target_entry.syntax().text_range();
              let replacement = format!("{}\n{}", new_entry_text, indent);
              let insert_range = TextRange::new(target_range.start(), target_range.start());

              self.apply_edit(insert_range, &replacement)?;
            } else {
              let last_entry = entries.last().unwrap();
              let new_text = format!("\n{}{}", indent, new_entry_text);

              self.insert_after_node(last_entry.syntax(), &new_text)?;
            }
          }

          _ => {
            let last_entry = entries.last().unwrap();
            let new_text = format!("\n{}{}", indent, new_entry_text);

            self.insert_after_node(last_entry.syntax(), &new_text)?;
          }
        }
      }

      return Ok(());
    }

    self.insert_map_key(parent_selector, key, value, position, fragment)
  }

  fn refuse_flow_sequence(node: &SyntaxNode, selector: &str) -> Result<(), YerbaError> {
    match find_flow_sequence(node) {
      Some(sequence) if !flow_sequence_entries(&sequence).is_empty() => Err(YerbaError::FlowCollectionNotWritable(selector.to_string())),
      _ => Ok(()),
    }
  }

  fn insert_sequence_item(&mut self, selector: &str, value: &str, position: InsertPosition) -> Result<(), YerbaError> {
    let current_node = self.navigate(selector)?;

    let Some(sequence) = find_block_sequence(&current_node) else {
      if matches!(self.get_value(selector).as_ref(), Some(yaml_serde::Value::Sequence(sequence)) if sequence.is_empty()) {
        return self.replace_empty_inline_sequence(selector, value);
      }

      return Err(YerbaError::NotASequence(selector.to_string()));
    };

    let entries: Vec<_> = sequence.entries().collect();

    if entries.is_empty() {
      return Err(YerbaError::SelectorNotFound(selector.to_string()));
    }

    let indent = entries
      .get(1)
      .or(entries.first())
      .map(|entry| preceding_whitespace_indent(entry.syntax()))
      .unwrap_or_default();

    let new_item = Self::format_sequence_item(value, &indent);

    match position {
      InsertPosition::Last => {
        let last_entry = entries.last().unwrap();
        let new_text = format!("\n{}{}", indent, new_item);

        self.insert_after_node(last_entry.syntax(), &new_text)
      }

      InsertPosition::At(index) => {
        if index >= entries.len() {
          let last_entry = entries.last().unwrap();
          let new_text = format!("\n{}{}", indent, new_item);

          self.insert_after_node(last_entry.syntax(), &new_text)
        } else {
          let target_entry = &entries[index];
          let target_range = target_entry.syntax().text_range();
          let replacement = format!("{}\n{}", new_item, indent);
          let insert_range = TextRange::new(target_range.start(), target_range.start());

          self.apply_edit(insert_range, &replacement)
        }
      }

      InsertPosition::Before(target_value) => {
        let target_entry = entries
          .iter()
          .find(|entry| {
            entry
              .flow()
              .and_then(|flow| extract_scalar_text(flow.syntax()))
              .map(|text| text == target_value)
              .unwrap_or(false)
          })
          .ok_or_else(|| YerbaError::SelectorNotFound(format!("{} item '{}'", selector, target_value)))?;

        let target_range = target_entry.syntax().text_range();
        let replacement = format!("{}\n{}", new_item, indent);
        let insert_range = TextRange::new(target_range.start(), target_range.start());

        self.apply_edit(insert_range, &replacement)
      }

      InsertPosition::After(target_value) => {
        let target_entry = entries
          .iter()
          .find(|entry| {
            entry
              .flow()
              .and_then(|flow| extract_scalar_text(flow.syntax()))
              .map(|text| text == target_value)
              .unwrap_or(false)
          })
          .ok_or_else(|| YerbaError::SelectorNotFound(format!("{} item '{}'", selector, target_value)))?;

        let new_text = format!("\n{}{}", indent, new_item);

        self.insert_after_node(target_entry.syntax(), &new_text)
      }

      InsertPosition::BeforeCondition(condition) => {
        let target_entry = entries
          .iter()
          .find(|entry| self.evaluate_condition_on_node(entry.syntax(), &condition))
          .ok_or_else(|| YerbaError::SelectorNotFound(format!("{} condition '{}'", selector, condition)))?;

        let target_range = target_entry.syntax().text_range();
        let replacement = format!("{}\n{}", new_item, indent);
        let insert_range = TextRange::new(target_range.start(), target_range.start());

        self.apply_edit(insert_range, &replacement)
      }

      InsertPosition::AfterCondition(condition) => {
        let target_entry = entries
          .iter()
          .find(|entry| self.evaluate_condition_on_node(entry.syntax(), &condition))
          .ok_or_else(|| YerbaError::SelectorNotFound(format!("{} condition '{}'", selector, condition)))?;

        let new_text = format!("\n{}{}", indent, new_item);

        self.insert_after_node(target_entry.syntax(), &new_text)
      }

      InsertPosition::FromSortOrder(_) => {
        let last_entry = entries.last().unwrap();
        let new_text = format!("\n{}{}", indent, new_item);

        self.insert_after_node(last_entry.syntax(), &new_text)
      }
    }
  }

  fn insert_map_key(&mut self, selector: &str, key: &str, value: &str, position: InsertPosition, fragment: bool) -> Result<(), YerbaError> {
    let current_node = self.navigate(selector)?;

    let map = match find_block_map(&current_node) {
      Some(map) => map,
      None => {
        let flow_map = current_node.descendants().find(|descendant| descendant.kind() == SyntaxKind::FLOW_MAP);

        if let Some(flow_map_node) = flow_map {
          let is_empty = !flow_map_node.descendants().any(|descendant| descendant.kind() == SyntaxKind::FLOW_MAP_ENTRY);

          if is_empty {
            return self.replace_empty_inline_map(selector, key, value);
          }
        }

        return Err(YerbaError::SelectorNotFound(selector.to_string()));
      }
    };

    let entries: Vec<_> = map.entries().collect();

    if entries.is_empty() {
      let indent = preceding_whitespace_indent(map.syntax());
      let new_entry = format!("\n{}{}: {}", indent, key, value);

      return self.insert_after_node(map.syntax(), &new_entry);
    }

    if find_entry_by_key(&map, key).is_some() {
      return Err(YerbaError::ParseError(format!("key '{}' already exists at '{}'", key, selector)));
    }

    let indent = entries
      .get(1)
      .or(entries.first())
      .map(|entry| preceding_whitespace_indent(entry.syntax()))
      .unwrap_or_default();

    let new_entry_text = Self::format_map_entry(key, value, &indent, fragment);

    match position {
      InsertPosition::Last => {
        let last_entry = entries.last().unwrap();
        let new_text = format!("\n{}{}", indent, new_entry_text);

        self.insert_after_node(last_entry.syntax(), &new_text)
      }

      InsertPosition::At(index) => {
        if index >= entries.len() {
          let last_entry = entries.last().unwrap();
          let new_text = format!("\n{}{}", indent, new_entry_text);

          self.insert_after_node(last_entry.syntax(), &new_text)
        } else {
          let target_entry = &entries[index];
          let target_range = target_entry.syntax().text_range();
          let replacement = format!("{}\n{}", new_entry_text, indent);
          let insert_range = TextRange::new(target_range.start(), target_range.start());

          self.apply_edit(insert_range, &replacement)
        }
      }

      InsertPosition::Before(target_key) => {
        let target_entry = find_entry_by_key(&map, &target_key).ok_or_else(|| YerbaError::SelectorNotFound(format!("{}.{}", selector, target_key)))?;

        let target_range = target_entry.syntax().text_range();
        let replacement = format!("{}\n{}", new_entry_text, indent);
        let insert_range = TextRange::new(target_range.start(), target_range.start());

        self.apply_edit(insert_range, &replacement)
      }

      InsertPosition::After(target_key) => {
        let target_entry = find_entry_by_key(&map, &target_key).ok_or_else(|| YerbaError::SelectorNotFound(format!("{}.{}", selector, target_key)))?;

        let new_text = format!("\n{}{}", indent, new_entry_text);

        self.insert_after_node(target_entry.syntax(), &new_text)
      }

      InsertPosition::BeforeCondition(_) | InsertPosition::AfterCondition(_) => self.insert_map_key(selector, key, value, InsertPosition::Last, fragment),

      InsertPosition::FromSortOrder(order) => {
        let new_key_position = order.iter().position(|ordered_key| ordered_key == key);

        let resolved = match new_key_position {
          Some(new_position) => {
            let mut insert_after: Option<String> = None;

            for ordered_key in order.iter().take(new_position).rev() {
              if find_entry_by_key(&map, ordered_key).is_some() {
                insert_after = Some(ordered_key.clone());
                break;
              }
            }

            match insert_after {
              Some(after_key) => InsertPosition::After(after_key),
              None => InsertPosition::At(0),
            }
          }

          None => InsertPosition::Last,
        };

        self.insert_map_key(selector, key, value, resolved, fragment)
      }
    }
  }

  fn replace_empty_inline_map(&mut self, selector: &str, key: &str, value: &str) -> Result<(), YerbaError> {
    let current_node = self.navigate(selector)?;

    if selector.is_empty() {
      let flow_map = current_node
        .descendants()
        .find(|descendant| descendant.kind() == SyntaxKind::FLOW_MAP)
        .ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;

      let range = flow_map.text_range();

      let source = self.source_text();
      let start: usize = range.start().into();
      let before = &source[..start];
      let trimmed_length = before.trim_end_matches([' ', '\n']).len();

      let adjusted_range = TextRange::new(rowan::TextSize::from(trimmed_length as u32), range.end());
      let replacement = format!("\n{}: {}", key, value);

      return self.apply_edit(adjusted_range, &replacement);
    }

    let (parent_selector, map_key) = selector.rsplit_once('.').unwrap_or(("", selector));
    let parent_node = self.navigate(parent_selector)?;

    let map = find_block_map(&parent_node).ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;

    let entry = find_entry_by_key(&map, map_key).ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;
    let entry_indent = preceding_whitespace_indent(entry.syntax());
    let child_indent = format!("{}  ", entry_indent);
    let new_entry_text = format!("{}{}: {}", child_indent, key, value);

    let mut range = current_node.text_range();

    if let Some(previous) = current_node.prev_sibling_or_token().and_then(|element| element.into_token()) {
      if previous.kind() == SyntaxKind::WHITESPACE && !previous.text().contains('\n') {
        range = TextRange::new(previous.text_range().start(), range.end());
      }
    }

    let replacement = format!("\n{}", new_entry_text);

    self.apply_edit(range, &replacement)
  }

  fn replace_empty_inline_sequence(&mut self, selector: &str, value: &str) -> Result<(), YerbaError> {
    if selector.is_empty() {
      let current_node = self.navigate(selector)?;
      let flow_sequence = current_node
        .descendants()
        .find(|descendant| descendant.kind() == SyntaxKind::FLOW_SEQ)
        .ok_or_else(|| YerbaError::NotASequence(selector.to_string()))?;

      let new_item = Self::format_sequence_item(value, "");
      let range = flow_sequence.text_range();
      let source = self.source_text();
      let start: usize = range.start().into();
      let before = &source[..start];

      let trimmed_length = before.trim_end_matches([' ', '\n']).len();
      let adjusted_start = trimmed_length;

      let adjusted_range = TextRange::new(rowan::TextSize::from(adjusted_start as u32), range.end());
      let replacement = format!("\n{}", new_item);

      return self.apply_edit(adjusted_range, &replacement);
    }

    let (parent_selector, key) = selector.rsplit_once('.').unwrap_or(("", selector));
    let parent_node = self.navigate(parent_selector)?;

    let map = find_block_map(&parent_node).ok_or_else(|| YerbaError::NotASequence(selector.to_string()))?;

    let entry = find_entry_by_key(&map, key).ok_or_else(|| YerbaError::SelectorNotFound(selector.to_string()))?;
    let item_indent = format!("{}  ", preceding_whitespace_indent(entry.syntax()));
    let new_item = Self::format_sequence_item(value, &item_indent);
    let current_node = self.navigate(selector)?;
    let inline_comment = self.trailing_inline_comment(&current_node);

    let mut range = current_node.text_range();

    if let Some(previous) = current_node.prev_sibling_or_token().and_then(|element| element.into_token()) {
      if previous.kind() == SyntaxKind::WHITESPACE && !previous.text().contains('\n') {
        range = TextRange::new(previous.text_range().start(), range.end());
      }
    }

    if let Some((_, comment_end)) = inline_comment {
      range = TextRange::new(range.start(), comment_end);
    }

    let replacement = match inline_comment {
      Some((comment_text, _)) => format!(" {}\n{}{}", comment_text, item_indent, new_item),
      None => format!("\n{}{}", item_indent, new_item),
    };

    self.apply_edit(range, &replacement)
  }

  fn trailing_inline_comment(&self, node: &SyntaxNode) -> Option<(String, rowan::TextSize)> {
    let source = self.source_text();
    let start: usize = node.text_range().end().into();
    let rest = &source[start..];
    let line_end = rest.find('\n').unwrap_or(rest.len());
    let trailing = &rest[..line_end];
    let comment_start = trailing.find('#')?;

    if !trailing[..comment_start].trim().is_empty() {
      return None;
    }

    Some((trailing[comment_start..].to_string(), rowan::TextSize::from((start + line_end) as u32)))
  }

  fn format_map_entry(key: &str, value: &str, indent: &str, fragment: bool) -> String {
    let is_block_value = value.contains('\n') || value.starts_with("- ") || (fragment && is_block_collection(value));

    if !is_block_value {
      if crate::syntax::is_inline_scalar_safe(value) {
        return format!("{}: {}", key, value);
      }

      return format!("{}: {}", key, crate::syntax::quote_scalar(value));
    }

    let value_indent = format!("{}  ", indent);
    let lines: Vec<&str> = value.lines().collect();

    let min_indent = lines
      .iter()
      .filter(|line| !line.trim().is_empty())
      .map(|line| line.len() - line.trim_start().len())
      .min()
      .unwrap_or(0);

    let indented_lines: Vec<String> = lines
      .iter()
      .map(|line| {
        if line.trim().is_empty() {
          String::new()
        } else {
          let relative = &line[min_indent..];
          format!("{}{}", value_indent, relative)
        }
      })
      .collect();

    format!("{}:\n{}", key, indented_lines.join("\n"))
  }

  fn format_sequence_item(value: &str, indent: &str) -> String {
    if value.contains('\n') {
      let item_indent = format!("{}  ", indent);
      let lines: Vec<&str> = value.split('\n').collect();

      let min_indent = if is_indented_from_first_line(value) {
        0
      } else {
        lines
          .iter()
          .skip(1)
          .filter(|line| !line.trim().is_empty())
          .map(|line| line.len() - line.trim_start().len())
          .min()
          .unwrap_or(0)
      };

      let indented: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
          if index == 0 {
            line.to_string()
          } else if line.trim().is_empty() {
            String::new()
          } else {
            let relative = &line[min_indent..];
            format!("{}{}", item_indent, relative)
          }
        })
        .collect();

      format!("- {}", indented.join("\n"))
    } else {
      format!("- {}", value)
    }
  }
}

fn is_indented_from_first_line(value: &str) -> bool {
  let first_line = value.lines().next().unwrap_or_default().trim_end();
  let is_scalar_item = first_line.starts_with("- ") && !first_line.ends_with(':');

  !is_scalar_item && yaml_parser::parse(value).is_ok()
}

fn is_block_collection(value: &str) -> bool {
  !crate::syntax::is_flow_collection(value) && !crate::syntax::is_quoted_scalar(value) && !crate::syntax::is_plain_safe(value)
}
