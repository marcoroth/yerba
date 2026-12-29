use crate::syntax::{format_scalar_value, is_plain_safe, is_plain_safe_in_flow, is_single_quotable, needs_quoting, needs_quoting_in_flow};
use crate::QuoteStyle;
use std::borrow::Cow;
use yaml_parser::SyntaxKind;

const LITERAL_KEY: &str = "$yerba::private::Literal";

enum Node<'a> {
  Literal(Cow<'a, str>),
  String(&'a str),
  Sequence(Vec<Node<'a>>),
  Mapping(Vec<(Node<'a>, Node<'a>)>),
}

impl<'a> From<&'a serde_json::Value> for Node<'a> {
  fn from(value: &'a serde_json::Value) -> Self {
    match value {
      serde_json::Value::Null => Node::Literal("null".into()),
      serde_json::Value::Bool(boolean) => Node::Literal(boolean.to_string().into()),
      serde_json::Value::Number(number) => Node::Literal(format_number(number.to_string()).into()),
      serde_json::Value::String(string) => Node::String(string),
      serde_json::Value::Array(array) => Node::Sequence(array.iter().map(Node::from).collect()),

      serde_json::Value::Object(map) => match map.get(LITERAL_KEY) {
        Some(serde_json::Value::String(text)) if map.len() == 1 => Node::Literal(text.into()),
        _ => Node::Mapping(map.iter().map(|(key, value)| (Node::String(key), Node::from(value))).collect()),
      },
    }
  }
}

impl<'a> From<&'a yaml_serde::Value> for Node<'a> {
  fn from(value: &'a yaml_serde::Value) -> Self {
    match value {
      yaml_serde::Value::Null => Node::Literal("null".into()),
      yaml_serde::Value::Bool(boolean) => Node::Literal(boolean.to_string().into()),
      yaml_serde::Value::Number(number) => Node::Literal(format_number(number.to_string()).into()),
      yaml_serde::Value::String(string) => Node::String(string),
      yaml_serde::Value::Sequence(sequence) => Node::Sequence(sequence.iter().map(Node::from).collect()),
      yaml_serde::Value::Mapping(mapping) => Node::Mapping(mapping.iter().map(|(key, value)| (Node::from(key), Node::from(value))).collect()),
      yaml_serde::Value::Tagged(tagged) => Node::from(&tagged.value),
    }
  }
}

impl Node<'_> {
  fn is_occupied_collection(&self) -> bool {
    match self {
      Node::Sequence(items) => !items.is_empty(),
      Node::Mapping(entries) => !entries.is_empty(),
      _ => false,
    }
  }
}

struct Writer<'a> {
  output: String,
  quote_style: &'a QuoteStyle,
  needs_quoting: fn(&str) -> bool,
}

impl<'a> Writer<'a> {
  fn new(quote_style: &'a QuoteStyle, needs_quoting: fn(&str) -> bool) -> Self {
    Writer {
      output: String::new(),
      quote_style,
      needs_quoting,
    }
  }

  fn into_block(mut self, node: &Node, indent: usize) -> String {
    self.indent(indent);
    self.block(node, indent);
    self.output
  }

  fn into_flow(mut self, node: &Node) -> String {
    self.flow(node);
    self.output
  }

  fn indent(&mut self, indent: usize) {
    for _ in 0..indent {
      self.output.push(' ');
    }
  }

  fn line_break(&mut self, indent: usize) {
    self.output.push('\n');
    self.indent(indent);
  }

  fn block(&mut self, node: &Node, indent: usize) {
    match node {
      Node::Sequence(items) if !items.is_empty() => {
        for (index, item) in items.iter().enumerate() {
          if index > 0 {
            self.line_break(indent);
          }

          self.output.push_str("- ");

          match item {
            Node::Mapping(_) => self.block(item, indent + 2),
            _ => self.inline(item),
          }
        }
      }

      Node::Mapping(entries) if !entries.is_empty() => {
        for (index, (key, value)) in entries.iter().enumerate() {
          if index > 0 {
            self.line_break(indent);
          }

          self.key(key, is_plain_safe);
          self.output.push(':');

          if value.is_occupied_collection() {
            self.line_break(indent + 2);
            self.block(value, indent + 2);
          } else {
            self.output.push(' ');
            self.inline(value);
          }
        }
      }

      _ => self.inline(node),
    }
  }

  fn inline(&mut self, node: &Node) {
    match node {
      Node::String(string) => self.string(string, self.needs_quoting),
      _ => self.flow(node),
    }
  }

  fn flow(&mut self, node: &Node) {
    match node {
      Node::Literal(text) => self.output.push_str(text),
      Node::String(string) => self.string(string, needs_quoting_in_flow),

      Node::Sequence(items) => {
        self.output.push('[');

        for (index, item) in items.iter().enumerate() {
          if index > 0 {
            self.output.push_str(", ");
          }

          self.flow(item);
        }

        self.output.push(']');
      }

      Node::Mapping(entries) => {
        self.output.push('{');

        for (index, (key, value)) in entries.iter().enumerate() {
          if index > 0 {
            self.output.push_str(", ");
          }

          self.key(key, is_plain_safe_in_flow);
          self.output.push_str(": ");
          self.flow(value);
        }

        self.output.push('}');
      }
    }
  }

  fn key(&mut self, key: &Node, is_plain_safe: fn(&str) -> bool) {
    match key {
      Node::String(string) if is_plain_safe(string) => self.output.push_str(string),
      Node::String(string) => self.quoted(string, SyntaxKind::DOUBLE_QUOTED_SCALAR),
      _ => self.flow(key),
    }
  }

  fn string(&mut self, string: &str, needs_quoting: fn(&str) -> bool) {
    match self.quote_style {
      QuoteStyle::Single if is_single_quotable(string) => self.quoted(string, SyntaxKind::SINGLE_QUOTED_SCALAR),
      QuoteStyle::Plain if !needs_quoting(string) => self.output.push_str(string),
      _ => self.quoted(string, SyntaxKind::DOUBLE_QUOTED_SCALAR),
    }
  }

  fn quoted(&mut self, string: &str, kind: SyntaxKind) {
    self.output.push_str(&format_scalar_value(string, kind));
  }
}

pub fn json_to_yaml_text(value: &serde_json::Value, quote_style: &QuoteStyle, indent: usize) -> String {
  Writer::new(quote_style, needs_quoting).into_block(&Node::from(value), indent)
}

pub fn json_to_yaml_flow_text(value: &serde_json::Value, quote_style: &QuoteStyle) -> String {
  Writer::new(quote_style, needs_quoting).into_flow(&Node::from(value))
}

pub fn yaml_value_to_block_text(value: &yaml_serde::Value, indent: usize) -> String {
  Writer::new(&QuoteStyle::Plain, needs_quoting_in_flow).into_block(&Node::from(value), indent)
}

pub fn yaml_value_to_flow_text(value: &yaml_serde::Value) -> String {
  Writer::new(&QuoteStyle::Plain, needs_quoting_in_flow).into_flow(&Node::from(value))
}

fn format_number(number: String) -> String {
  let Some((mantissa, exponent)) = number.split_once('e') else {
    return number;
  };

  let point = if mantissa.contains('.') { "" } else { ".0" };
  let (sign, digits) = match exponent.strip_prefix('-') {
    Some(digits) => ('-', digits),
    None => ('+', exponent.trim_start_matches('+')),
  };

  format!("{mantissa}{point}e{sign}{digits:0>2}")
}
