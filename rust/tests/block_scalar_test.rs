mod support;

use std::str::FromStr;

use indoc::indoc;
use support::parse;
use yerba::QuoteStyle;

fn assert_matches_yaml_serde(yaml: &str, selector: &str, expected: &str) {
  let document = parse(yaml);

  assert_eq!(document.get(selector), Some(expected.to_string()), "get({selector:?}) failed for:\n{yaml}");
  assert_eq!(
    document.get_value(selector),
    Some(yaml_serde::Value::String(expected.to_string())),
    "get_value({selector:?}) failed for:\n{yaml}"
  );

  let parsed: yaml_serde::Value = yaml_serde::from_str(yaml).expect("fixture should be valid YAML 1.2");
  let reference = lookup_yaml_serde(&parsed, selector);

  assert_eq!(
    reference,
    Some(expected),
    "expected value disagreed with yaml_serde for selector {selector:?} on:\n{yaml}"
  );
}

fn lookup_yaml_serde<'a>(mut value: &'a yaml_serde::Value, selector: &str) -> Option<&'a str> {
  if selector.is_empty() {
    return value.as_str();
  }

  for segment in selector.split('.') {
    if let Some(bracket_start) = segment.find('[') {
      let key = &segment[..bracket_start];
      if !key.is_empty() {
        value = value.get(key)?;
      }
      let index: usize = segment[bracket_start + 1..segment.len() - 1].parse().ok()?;
      value = value.get(index)?;
    } else {
      value = value.get(segment)?;
    }
  }

  value.as_str()
}

// --- Literal chomping (|- / | / |+) ---

#[test]
fn test_literal_keep_preserves_trailing_newlines_before_next_key() {
  assert_matches_yaml_serde("msg: |+\n  hello\n\n\nnext: 1\n", "msg", "hello\n\n\n");
}

#[test]
fn test_literal_clip_keeps_single_trailing_newline() {
  assert_matches_yaml_serde("msg: |\n  hello\n\n\nnext: 1\n", "msg", "hello\n");
  assert_matches_yaml_serde("msg: |\n  hello\n", "msg", "hello\n");
  assert_matches_yaml_serde("msg: |\n  line 1\n  line 2\n", "msg", "line 1\nline 2\n");
}

#[test]
fn test_literal_strip_removes_trailing_newlines() {
  assert_matches_yaml_serde("msg: |-\n  hello\n\n\nnext: 1\n", "msg", "hello");
  assert_matches_yaml_serde("msg: |-\n  hello\n", "msg", "hello");
}

#[test]
fn test_literal_chomping_at_eof() {
  assert_matches_yaml_serde("msg: |+\n  hello\n\n\n", "msg", "hello\n\n\n");
  assert_matches_yaml_serde("msg: |\n  hello\n\n\n", "msg", "hello\n");
  assert_matches_yaml_serde("msg: |-\n  hello\n\n\n", "msg", "hello");
}

#[test]
fn test_literal_chomping_without_final_newline_at_eof() {
  assert_matches_yaml_serde("msg: |+\n  hello", "msg", "hello");
  assert_matches_yaml_serde("msg: |\n  hello", "msg", "hello");
  assert_matches_yaml_serde("msg: |-\n  hello", "msg", "hello");
}

#[test]
fn test_literal_keep_stops_at_trailing_comment() {
  assert_matches_yaml_serde("msg: |+\n  hello\n\n# comment\n\nnext: 1\n", "msg", "hello\n\n");
  assert_matches_yaml_serde("msg: |+\n  hello\n\n # indented comment\n\nnext: 1\n", "msg", "hello\n\n");
}

#[test]
fn test_literal_keep_before_document_end() {
  assert_matches_yaml_serde("msg: |+\n  hello\n\n...\n", "msg", "hello\n\n");
}

#[test]
fn test_literal_empty_block_scalars() {
  assert_matches_yaml_serde("msg: |+\n\n\nnext: 1\n", "msg", "\n\n");
  assert_matches_yaml_serde("msg: |\n\n\nnext: 1\n", "msg", "");
  assert_matches_yaml_serde("msg: |-\n\n\nnext: 1\n", "msg", "");
  assert_matches_yaml_serde("msg: |+\n\n", "msg", "\n");
  assert_matches_yaml_serde("msg: |+\n", "msg", "");
  assert_matches_yaml_serde("msg: |+\nnext: 1\n", "msg", "");
}

#[test]
fn test_literal_leading_empty_lines_and_trailing_spaces() {
  assert_matches_yaml_serde("msg: |-\n\n\n  hello\n", "msg", "\n\nhello");
  assert_matches_yaml_serde("msg: |-\n  hello  \n  world  \n", "msg", "hello  \nworld  ");
}

#[test]
fn test_literal_spaces_on_blank_lines() {
  assert_matches_yaml_serde("msg: |+\n  hello\n \n\nnext: 1\n", "msg", "hello\n\n\n");
  assert_matches_yaml_serde("msg: |+\n  hello\n  \n\nnext: 1\n", "msg", "hello\n\n\n");
  assert_matches_yaml_serde("msg: |+\n  hello\n    \n\nnext: 1\n", "msg", "hello\n  \n\n");
  assert_matches_yaml_serde("msg: |\n  hello\n    \n\nnext: 1\n", "msg", "hello\n  \n");
  assert_matches_yaml_serde("msg: |-\n  hello\n    \n\nnext: 1\n", "msg", "hello\n  ");
  assert_matches_yaml_serde("msg: |+\n  hello\n  ", "msg", "hello\n");
  assert_matches_yaml_serde("msg: |+\n  hello\n    ", "msg", "hello\n  ");
}

#[test]
fn test_literal_crlf_line_endings() {
  assert_matches_yaml_serde("msg: |+\r\n  hello\r\n\r\nnext: 1\r\n", "msg", "hello\n\n");
  assert_matches_yaml_serde("msg: |\r\n  hello\r\n\r\nnext: 1\r\n", "msg", "hello\n");
  assert_matches_yaml_serde("msg: |-\r\n  hello\r\n\r\nnext: 1\r\n", "msg", "hello");
}

// --- Folded chomping (>- / > / >+) and YAML 1.2 §8.1.3 folding ---

#[test]
fn test_folded_chomping_modes() {
  assert_matches_yaml_serde("msg: >-\n  hello\n  world\n\n\nnext: 1\n", "msg", "hello world");
  assert_matches_yaml_serde("msg: >\n  hello\n  world\n\n\nnext: 1\n", "msg", "hello world\n");
  assert_matches_yaml_serde("msg: >+\n  hello\n  world\n\n\nnext: 1\n", "msg", "hello world\n\n\n");
  assert_matches_yaml_serde("msg: >+\n  hello\n  world", "msg", "hello world");
  assert_matches_yaml_serde("msg: >\n  hello\n  world", "msg", "hello world");
}

#[test]
fn test_folded_empty_block_scalars() {
  assert_matches_yaml_serde("msg: >+\n\n\nnext: 1\n", "msg", "\n\n");
  assert_matches_yaml_serde("msg: >\n\n\nnext: 1\n", "msg", "");
  assert_matches_yaml_serde("msg: >-\n\n\nnext: 1\n", "msg", "");
}

#[test]
fn test_folded_more_indented_and_empty_lines() {
  assert_matches_yaml_serde("msg: >-\n  a\n\n  b\n\n\n  c\n", "msg", "a\nb\n\nc");
  assert_matches_yaml_serde("msg: >-\n  line1\n    indented\n  line2\n", "msg", "line1\n  indented\nline2");
  assert_matches_yaml_serde(
    "msg: >-\n  line1\n  line2\n\n    indented1\n    indented2\n\n  line3\n",
    "msg",
    "line1 line2\n\n  indented1\n  indented2\n\nline3",
  );
  assert_matches_yaml_serde("msg: >-\n  a\n  \tb\n  c\n", "msg", "a\n\tb\nc");
  assert_matches_yaml_serde("msg: >-\n  hello  \n  world\n", "msg", "hello   world");
  assert_matches_yaml_serde("msg: >-\n\n\n  hello\n  world\n", "msg", "\n\nhello world");

  let spec_example_8_14 = indoc! {"
    block:
      - >
        folded
        line

        next
        line
          * bullet

          * list
          * lines

        last
        line

    # Comment
  "};
  assert_matches_yaml_serde(
    spec_example_8_14,
    "block[0]",
    "folded line\nnext line\n  * bullet\n\n  * list\n  * lines\n\nlast line\n",
  );
}

// --- Explicit indentation indicators (|2, |2-, |-2, |2+, |+2, >2, >2-, >-2, >2+, >+2) ---

#[test]
fn test_literal_explicit_indent_all_chomping_and_orders() {
  assert_matches_yaml_serde("msg: |2\n    indented\n  less\n", "msg", "  indented\nless\n");
  assert_matches_yaml_serde("msg: |2-\n    indented\n  less\n", "msg", "  indented\nless");
  assert_matches_yaml_serde("msg: |-2\n    indented\n  less\n", "msg", "  indented\nless");
  assert_matches_yaml_serde("msg: |2+\n    indented\n  less\n\n\nnext: 1\n", "msg", "  indented\nless\n\n\n");
  assert_matches_yaml_serde("msg: |+2\n    indented\n  less\n\n\nnext: 1\n", "msg", "  indented\nless\n\n\n");
  assert_matches_yaml_serde("msg: |1-\n   indented\n less\n", "msg", "  indented\nless");
  assert_matches_yaml_serde("msg: |4-\n      indented\n    less\n", "msg", "  indented\nless");
  assert_matches_yaml_serde("msg: |2- # keep two spaces\n    indented\n  less\n", "msg", "  indented\nless");
  assert_matches_yaml_serde("msg: |2-\n\n    indented\n", "msg", "\n  indented");
  assert_matches_yaml_serde("msg: |2+\n    \n\nnext: 1\n", "msg", "  \n\n");
}

#[test]
fn test_folded_explicit_indent_all_chomping_and_orders() {
  assert_matches_yaml_serde("msg: >2\n    indented\n  less\n  more\n", "msg", "  indented\nless more\n");
  assert_matches_yaml_serde("msg: >2-\n    indented\n  less\n  more\n", "msg", "  indented\nless more");
  assert_matches_yaml_serde("msg: >-2\n    indented\n  less\n  more\n", "msg", "  indented\nless more");
  assert_matches_yaml_serde("msg: >2+\n    indented\n  less\n  more\n\n\nnext: 1\n", "msg", "  indented\nless more\n\n\n");
  assert_matches_yaml_serde("msg: >+2\n    indented\n  less\n  more\n\n\nnext: 1\n", "msg", "  indented\nless more\n\n\n");
  assert_matches_yaml_serde("msg: >2- # folded with indent\n    indented\n  less\n  more\n", "msg", "  indented\nless more");
}

#[test]
fn test_explicit_indent_in_nested_structures() {
  assert_matches_yaml_serde("a:\n  msg: |2\n      indented\n    less\n", "a.msg", "  indented\nless\n");
  assert_matches_yaml_serde("a:\n  msg: |2-\n      indented\n    less\n", "a.msg", "  indented\nless");
  assert_matches_yaml_serde("a:\n  b:\n    msg: |-3\n         indented\n       less\n", "a.b.msg", "  indented\nless");
  assert_matches_yaml_serde("- |2-\n    indented\n  less\n", "[0]", "  indented\nless");
  assert_matches_yaml_serde("items:\n  - |2-\n      indented\n    less\n", "items[0]", "  indented\nless");
  assert_matches_yaml_serde("- msg: |2-\n      indented\n    less\n", "[0].msg", "  indented\nless");
  assert_matches_yaml_serde("items:\n  - msg: |2-\n        indented\n      less\n", "items[0].msg", "  indented\nless");
  assert_matches_yaml_serde("msg:\n  |2-\n    indented\n  less\n", "msg", "  indented\nless");
  assert_matches_yaml_serde("|2-\n    indented\n  less\n", "", "  indented\nless");
}

// --- quote_style recognition & enforcement ---

#[test]
fn test_get_quote_style_recognizes_all_block_scalar_modifiers() {
  let cases = [
    ("msg: |-\n  hello\n", "literal"),
    ("msg: |2-\n    hello\n", "literal"),
    ("msg: |-2\n    hello\n", "literal"),
    ("msg: |9-\n           hello\n", "literal"),
    ("msg: |2- # comment\n    hello\n", "literal"),
    ("msg: |\n  hello\n", "literal-clip"),
    ("msg: |2\n    hello\n", "literal-clip"),
    ("msg: |4 # comment\n      hello\n", "literal-clip"),
    ("msg: |+\n  hello\n", "literal-keep"),
    ("msg: |2+\n    hello\n", "literal-keep"),
    ("msg: |+2\n    hello\n", "literal-keep"),
    ("msg: |+2 # comment\n    hello\n", "literal-keep"),
    ("msg: >-\n  hello\n", "folded"),
    ("msg: >2-\n    hello\n", "folded"),
    ("msg: >-2\n    hello\n", "folded"),
    ("msg: >2- # comment\n    hello\n", "folded"),
    ("msg: >\n  hello\n", "folded-clip"),
    ("msg: >2\n    hello\n", "folded-clip"),
    ("msg: >+\n  hello\n", "folded-keep"),
    ("msg: >2+\n    hello\n", "folded-keep"),
    ("msg: >+2\n    hello\n", "folded-keep"),
    ("msg: >+2 # comment\n    hello\n", "folded-keep"),
    ("msg: |+\n\nnext: 1\n", "literal-keep"),
    ("msg: |2-\nnext: 1\n", "literal"),
  ];

  for (yaml, expected) in cases {
    let document = parse(yaml);
    assert_eq!(document.get_quote_style("msg"), Some(expected), "failed for:\n{yaml}");
  }

  let seq_doc = parse("- |2-\n    hello\n- >+2\n    world\n");
  assert_eq!(seq_doc.get_quote_style("[0]"), Some("literal"));
  assert_eq!(seq_doc.get_quote_style("[1]"), Some("folded-keep"));
}

#[test]
fn test_quote_style_from_str_recognizes_block_headers_with_modifiers() {
  let valid = [
    ("|-", QuoteStyle::Literal),
    ("|2-", QuoteStyle::Literal),
    ("|-2", QuoteStyle::Literal),
    ("|", QuoteStyle::LiteralClip),
    ("|2", QuoteStyle::LiteralClip),
    ("|+", QuoteStyle::LiteralKeep),
    ("|2+", QuoteStyle::LiteralKeep),
    ("|+2", QuoteStyle::LiteralKeep),
    (">-", QuoteStyle::Folded),
    (">2-", QuoteStyle::Folded),
    (">-2", QuoteStyle::Folded),
    (">", QuoteStyle::FoldedClip),
    (">2", QuoteStyle::FoldedClip),
    (">+", QuoteStyle::FoldedKeep),
    (">2+", QuoteStyle::FoldedKeep),
    (">+2", QuoteStyle::FoldedKeep),
  ];

  for (input, expected) in valid {
    assert_eq!(QuoteStyle::from_str(input), Ok(expected), "failed for {input:?}");
  }

  for invalid in ["|0", "|10", "|--", "|+-", "|2-2", "|_2", "|2- # comment", ">0+"] {
    assert!(QuoteStyle::from_str(invalid).is_err(), "should reject {invalid:?}");
  }
}

#[test]
fn test_enforce_quotes_preserves_indent_indicator_and_header_comment() {
  let mut doc = parse("msg: |2-\n    indented\n  less\n");
  doc.enforce_quotes_at(&QuoteStyle::Literal, Some("msg")).unwrap();
  assert_eq!(doc.to_string(), "msg: |2-\n    indented\n  less\n");

  doc.enforce_quotes_at(&QuoteStyle::Folded, Some("msg")).unwrap();
  assert_eq!(doc.to_string(), "msg: >2-\n    indented\n  less\n");

  let mut doc2 = parse("msg: |-2 # keep order\n    indented\n  less\n");
  doc2.enforce_quotes_at(&QuoteStyle::LiteralKeep, Some("msg")).unwrap();
  assert_eq!(doc2.to_string(), "msg: |+2 # keep order\n    indented\n  less\n");

  doc2.enforce_quotes_at(&QuoteStyle::LiteralClip, Some("msg")).unwrap();
  assert_eq!(doc2.to_string(), "msg: |2 # keep order\n    indented\n  less\n");
}

#[test]
fn test_enforce_quotes_block_to_double_honors_indent_chomping_and_folding() {
  let mut doc = parse("msg: |2-\n    indented\n  less\n");
  doc.enforce_quotes_at(&QuoteStyle::Double, Some("msg")).unwrap();
  assert_eq!(doc.to_string(), "msg: \"  indented\\nless\"\n");

  let mut doc2 = parse("msg: >-\n  hello\n  world\n");
  doc2.enforce_quotes_at(&QuoteStyle::Double, Some("msg")).unwrap();
  assert_eq!(doc2.to_string(), "msg: \"hello world\"\n");

  let mut doc3 = parse("msg: |+\n  hello\n\n");
  doc3.enforce_quotes_at(&QuoteStyle::Double, Some("msg")).unwrap();
  assert_eq!(parse(&doc3.to_string()).get("msg"), Some("hello\n\n".to_string()));
}

// --- set preserves block scalar header, modifiers, explicit indent, and chomping ---

#[test]
fn test_set_preserves_block_scalar_headers_and_modifiers() {
  let cases = [
    ("msg: |\n  old\n", "line 1\nline 2\n", "msg: |\n  line 1\n  line 2\n"),
    ("msg: |-\n  old\n", "line 1\nline 2", "msg: |-\n  line 1\n  line 2\n"),
    ("msg: |+\n  old\n", "line 1\nline 2\n\n", "msg: |+\n  line 1\n  line 2\n\n"),
    ("msg: |2\n    old\n  less\n", "  indented\nless\n", "msg: |2\n    indented\n  less\n"),
    ("msg: |2-\n    old\n  less\n", "  indented\nless", "msg: |2-\n    indented\n  less\n"),
    ("msg: |-2\n    old\n  less\n", "  indented\nless", "msg: |-2\n    indented\n  less\n"),
    ("msg: |2+\n    old\n  less\n", "  indented\nless\n\n", "msg: |2+\n    indented\n  less\n\n"),
    ("msg: |+2\n    old\n  less\n", "  indented\nless\n\n", "msg: |+2\n    indented\n  less\n\n"),
    ("msg: |4-\n      old\n    less\n", "  indented\nless", "msg: |4-\n      indented\n    less\n"),
    ("msg: |1-\n   old\n less\n", "  indented\nless", "msg: |1-\n   indented\n less\n"),
    (
      "msg: |2- # note\n    old\n  less\n",
      "  indented\nless",
      "msg: |2- # note\n    indented\n  less\n",
    ),
    (
      "msg: >2\n    old\n  less\n",
      "  indented\nless\n\n  more\n",
      "msg: >2\n    indented\n  less\n\n    more\n",
    ),
    (
      "msg: >2-\n    old\n  less\n",
      "  indented\nless\n\n  more",
      "msg: >2-\n    indented\n  less\n\n    more\n",
    ),
    (
      "msg: >-2\n    old\n  less\n",
      "  indented\nless\n\n  more",
      "msg: >-2\n    indented\n  less\n\n    more\n",
    ),
    ("msg: >2+\n    old\n  less\n", "  indented\nless\n\n", "msg: >2+\n    indented\n  less\n\n"),
    ("msg: >+2\n    old\n  less\n", "  indented\nless\n\n", "msg: >+2\n    indented\n  less\n\n"),
  ];

  for (input, new_value, expected_yaml) in cases {
    let mut document = parse(input);
    document.set("msg", new_value).unwrap();

    assert_eq!(document.to_string(), expected_yaml, "output mismatch for input:\n{input}");
    assert_eq!(document.get("msg"), Some(new_value.to_string()), "readback mismatch for input:\n{input}");
  }
}

#[test]
fn test_set_switches_header_when_it_cannot_represent_the_value() {
  let cases = [
    ("msg: |\n  old\n", "a\nb", "msg: |-\n  a\n  b\n"),
    ("msg: |+\n  old\n\n\nnext: 1\n", "a\nb", "msg: |-\n  a\n  b\n\n\nnext: 1\n"),
    ("msg: |-\n  old\nnext: 1\n", "a\nb\n", "msg: |\n  a\n  b\nnext: 1\n"),
    ("msg: |\n  old\nnext: 1\n", "a\nb\n\n", "msg: |+\n  a\n  b\n\nnext: 1\n"),
    ("msg: >-\n  old\n", "a\nb", "msg: |-\n  a\n  b\n"),
    ("msg: >\n  old\n", "a\nb\n", "msg: |\n  a\n  b\n"),
    ("msg: >+\n  old\n", "a\nb\n\n", "msg: |+\n  a\n  b\n\n"),
    ("msg: >2- # note\n  old\n", "a\nb\n", "msg: |2 # note\n  a\n  b\n"),
  ];

  for (input, new_value, expected_yaml) in cases {
    let mut document = parse(input);
    document.set("msg", new_value).unwrap();

    assert_eq!(document.to_string(), expected_yaml, "output mismatch for input:\n{input}");
    assert_matches_yaml_serde(&document.to_string(), "msg", new_value);
  }
}

#[test]
fn test_set_reads_back_the_same_value_for_every_header() {
  let values = [
    "a\nb",
    "a\nb\n",
    "a\nb\n\n",
    "a\n\nb",
    "\na\nb",
    "  x\ny",
    "a\n  b\nc\n",
    "\tx\ny",
    "a \nb",
    "# h\nb",
    "one",
    "one\n",
    "\n",
    "",
  ];

  for style in ["|", ">"] {
    for modifiers in ["", "-", "+", "2", "2-", "2+"] {
      for trailing in ["", "\n\n"] {
        for value in values {
          let mut document = parse(&format!("a:\n  msg: {style}{modifiers}\n    old\n{trailing}  # comment\n  next: 1\n"));
          document.set("a.msg", value).unwrap();

          let output = document.to_string();

          assert_matches_yaml_serde(&output, "a.msg", value);
          assert!(output.contains("  # comment\n  next: 1\n"), "lost the sibling in:\n{output}");
        }
      }
    }
  }
}

#[test]
fn test_set_keep_chomping_updates_trailing_newlines_before_sibling_and_comment() {
  let mut doc = parse("msg: |+\n  old\n\n\nnext: 1\n");
  let roundtrip_value = doc.get("msg").unwrap();
  assert_eq!(roundtrip_value, "old\n\n\n");

  doc.set("msg", &roundtrip_value).unwrap();
  assert_eq!(doc.to_string(), "msg: |+\n  old\n\n\nnext: 1\n");

  doc.set("msg", "new 1\nnew 2\n\n").unwrap();
  assert_eq!(doc.to_string(), "msg: |+\n  new 1\n  new 2\n\nnext: 1\n");
  assert_eq!(doc.get("msg"), Some("new 1\nnew 2\n\n".to_string()));
  assert_eq!(doc.get("next"), Some("1".to_string()));

  doc.set("msg", "single\n").unwrap();
  assert_eq!(doc.to_string(), "msg: |+\n  single\nnext: 1\n");
  assert_eq!(doc.get("msg"), Some("single\n".to_string()));

  let mut nested = parse("outer:\n  msg: |+\n    old\n\n\n  # keep comment\n  next: 1\n");
  nested.set("outer.msg", "a\nb\n\n").unwrap();
  assert_eq!(nested.to_string(), "outer:\n  msg: |+\n    a\n    b\n\n  # keep comment\n  next: 1\n");
  assert_eq!(nested.get("outer.msg"), Some("a\nb\n\n".to_string()));
  assert_eq!(nested.get("outer.next"), Some("1".to_string()));
}

#[test]
fn test_set_preserves_nested_and_sequence_explicit_indent() {
  let mut nested = parse("a:\n  msg: |2-\n      old\n    less\n");
  nested.set("a.msg", "  indented\nless").unwrap();
  assert_eq!(nested.to_string(), "a:\n  msg: |2-\n      indented\n    less\n");
  assert_eq!(nested.get("a.msg"), Some("  indented\nless".to_string()));

  let mut seq_map = parse("- msg: |2-\n      old\n    less\n");
  seq_map.set("[0].msg", "  indented\nless").unwrap();
  assert_eq!(seq_map.to_string(), "- msg: |2-\n      indented\n    less\n");
  assert_eq!(seq_map.get("[0].msg"), Some("  indented\nless".to_string()));
}

#[test]
fn test_set_all_adapts_each_items_block_scalar_header() {
  let mut doc = parse(indoc! {"
    - msg: |
        old 1
    - msg: |2-
          old 2
        less 2
    - msg: >+
        old 3


    - msg: >-
        old 4
  "});

  doc.set_all("[].msg", "first\nsecond\n").unwrap();

  assert_eq!(
    doc.to_string(),
    indoc! {"
      - msg: |
          first
          second
      - msg: |2
          first
          second
      - msg: |+
          first
          second
      - msg: |
          first
          second
    "}
  );

  assert_eq!(doc.get_quote_style("[0].msg"), Some("literal-clip"));
  assert_eq!(doc.get_quote_style("[1].msg"), Some("literal-clip"));
  assert_eq!(doc.get_quote_style("[2].msg"), Some("literal-keep"));
  assert_eq!(doc.get_quote_style("[3].msg"), Some("literal-clip"));
}

#[test]
fn test_set_adds_indent_indicator_when_first_line_starts_with_spaces() {
  let mut doc = parse("msg: |-\n  old\n");
  doc.set("msg", "  indented\nless").unwrap();

  assert_eq!(doc.to_string(), "msg: |2-\n    indented\n  less\n");
  assert_eq!(doc.get("msg"), Some("  indented\nless".to_string()));
  assert_eq!(doc.get_quote_style("msg"), Some("literal"));

  let parsed: yaml_serde::Value = yaml_serde::from_str(&doc.to_string()).unwrap();
  assert_eq!(parsed.get("msg").and_then(|v| v.as_str()), Some("  indented\nless"));

  let mut doc_comment = parse("msg: | # keep comment\n  old\n");
  doc_comment.set("msg", "  indented\nless\n").unwrap();

  assert_eq!(doc_comment.to_string(), "msg: |2 # keep comment\n    indented\n  less\n");
  assert_eq!(doc_comment.get("msg"), Some("  indented\nless\n".to_string()));
  assert_eq!(doc_comment.get_quote_style("msg"), Some("literal-clip"));
}

// --- Moving block scalars to another map ---

fn assert_rename_keeps_value(yaml: &str, expected: &str) {
  let value = parse(yaml).get("a.msg");
  let mut document = parse(yaml);

  document.rename("a.msg", "b.msg").unwrap();

  let text = document.to_string();
  assert_eq!(text, expected);
  assert_eq!(document.get("b.msg"), value);

  let parsed: yaml_serde::Value = yaml_serde::from_str(&text).unwrap();
  assert_eq!(lookup_yaml_serde(&parsed, "b.msg"), value.as_deref(), "on:\n{text}");
}

#[test]
fn test_rename_to_other_map_keeps_block_scalar_text() {
  for text in ["key: value", "# heading", "@mention", "[draft] x", "- item", "123", "\"quoted\" text"] {
    for header in ["|", ">", "|-", "|+"] {
      assert_rename_keeps_value(
        &format!("a:\n  z: 1\n  msg: {header}\n    {text}\nb:\n  x: 1\n"),
        &format!("a:\n  z: 1\nb:\n  x: 1\n  msg: {header}\n    {text}\n"),
      );
    }
  }
}

#[test]
fn test_rename_to_other_map_keeps_multi_line_block_scalar() {
  assert_rename_keeps_value(
    "a:\n  msg: | # note\n      k: v\n        deeper\n\n      last\n  z: 1\nb:\n  x: 1\n",
    "a:\n  z: 1\nb:\n  x: 1\n  msg: | # note\n      k: v\n        deeper\n\n      last\n",
  );
  assert_rename_keeps_value(
    "a:\n  msg: |2-\n      indented\n    less\n  z: 1\nb:\n  x: 1\n",
    "a:\n  z: 1\nb:\n  x: 1\n  msg: |2-\n      indented\n    less\n",
  );
}

#[test]
fn test_rename_moves_block_scalar_between_depths() {
  let mut document = parse("a:\n  b:\n    msg: |\n      one\n      two\n    z: 1\nc: 1\n");
  document.rename("a.b.msg", "msg").unwrap();
  assert_eq!(document.to_string(), "a:\n  b:\n    z: 1\nc: 1\nmsg: |\n  one\n  two\n");

  document.rename("msg", "a.b.msg").unwrap();
  assert_eq!(document.to_string(), "a:\n  b:\n    z: 1\n    msg: |\n      one\n      two\nc: 1\n");
}

#[test]
fn test_rename_keeps_empty_and_quoted_multi_line_values() {
  let mut document = parse("a:\n  z: 1\n  msg: |\nb:\n  x: 1\n");
  document.rename("a.msg", "b.msg").unwrap();
  assert_eq!(document.get("b.msg"), Some(String::new()));

  let mut document = parse("a:\n  msg: \"k: v\\nl: w\"\n  z: 1\nb:\n  x: 1\n");
  document.rename("a.msg", "b.msg").unwrap();
  assert_eq!(document.to_string(), "a:\n  z: 1\nb:\n  x: 1\n  msg: \"k: v\\nl: w\"\n");
}

#[test]
fn test_rename_onto_a_sequence_adds_the_block_scalar_as_an_item() {
  let mut document = parse("a:\n  msg: |\n    k: v\n  z: 1\nlist:\n  - one\n  - two\n");
  document.rename("a.msg", "list").unwrap();
  assert_eq!(document.to_string(), "a:\n  z: 1\nlist:\n  - one\n  - two\n  - \"k: v\\n\"\n");
}

#[test]
fn test_failed_rename_leaves_the_document_alone() {
  let yaml = "a:\n  msg: |\n    text\n  z: 1\nb:\n  x: 1\n";
  let mut document = parse(yaml);

  assert!(document.rename("a.msg", "b.x").is_err());
  assert_eq!(document.to_string(), yaml);
}

// --- Whitespace and comments below a block scalar ---

#[test]
fn test_set_drops_old_whitespace_only_lines_from_the_new_value() {
  for header in ["|", "|-", "|+", ">", ">-", ">+"] {
    for value in ["x\n\ny", "x\n\ny\n", "x\n\ny\n\n"] {
      for blank in ["    \n", "        \n", "\n      \n"] {
        let mut document = parse(&format!("msg: {header}\n    hello\n{blank}next: 1\n"));
        document.set("msg", value).unwrap();

        assert_eq!(document.get("msg").as_deref(), Some(value), "{header:?} {blank:?}");
        let parsed: yaml_serde::Value = yaml_serde::from_str(&document.to_string()).unwrap();
        assert_eq!(parsed["msg"].as_str(), Some(value));
        assert_eq!(parsed["next"].as_i64(), Some(1));
      }
    }
  }
}

#[test]
fn test_setting_a_value_to_itself_does_not_grow_the_document() {
  let mut document = parse("msg: |\n  a\n  b\n    \nnext: 1\n");
  let value = document.get("msg").unwrap();

  document.set("msg", &value).unwrap();
  let once = document.to_string();
  document.set("msg", &value).unwrap();

  assert_eq!(document.to_string(), once);
  assert_eq!(document.get("msg"), Some(value));
}

#[test]
fn test_set_keeps_a_following_comment_and_the_content_indentation() {
  let mut document = parse("script: |\n    echo one\n  # run nightly\nnext: 1\n");
  document.set("script", "echo a\necho b\n").unwrap();
  assert_eq!(document.to_string(), "script: |\n    echo a\n    echo b\n  # run nightly\nnext: 1\n");

  let mut document = parse("- script: |\n        echo one\n    # run nightly\n  next: 1\n");
  document.set("[0].script", "echo a\necho b").unwrap();
  assert_eq!(
    document.to_string(),
    "- script: |-\n        echo a\n        echo b\n    # run nightly\n  next: 1\n"
  );
  assert_eq!(document.get("[0].script").as_deref(), Some("echo a\necho b"));
}

#[test]
fn test_set_uses_a_valid_indicator_for_deeply_indented_content() {
  let mut document = parse("msg: |\n            old\nnext: 1\n");
  document.set("msg", "  x\ny\n").unwrap();

  assert_matches_yaml_serde(&document.to_string(), "msg", "  x\ny\n");
}

// --- The final line break is optional when matching ---

#[test]
fn test_conditions_match_block_scalars_without_their_final_line_break() {
  for header in ["|", "|+", "|-", ">"] {
    let document = parse(&format!("- id: {header}\n    talk-1\n  title: A\n- id: talk-2\n  title: B\n"));

    assert_eq!(document.filter("[]", ".id == talk-1").unwrap().len(), 1);
    assert_eq!(document.filter("[]", ".id != talk-1").unwrap().len(), 1);
    assert!(document.evaluate_condition("[0]", ".id == talk-1").unwrap());
    assert!(!document.evaluate_condition("[0]", ".id != talk-1").unwrap());

    let nested = parse(&format!("status: {header}\n  published\n"));
    assert!(nested.evaluate_condition("", ".status == published").unwrap());
    assert!(!nested.evaluate_condition("", ".status != published").unwrap());
  }

  let document = parse("- id: |\n    talk-1\n");
  assert_eq!(document.filter("[]", ".id == \"talk-1\n\"").unwrap().len(), 1);
  assert_eq!(document.filter("[]", ".id == talk").unwrap().len(), 0);
}

#[test]
fn test_reorder_items_by_block_scalar_labels() {
  let yaml = "- title: |\n    B\n  id: 1\n- title: |\n    A\n  id: 2\n";

  for order in [["A", "B"], ["A\n", "B\n"]] {
    let mut document = parse(yaml);
    document.reorder_items("", ".title", &order).unwrap();
    assert_eq!(document.get_all("[].id"), ["2", "1"]);
  }
}

#[test]
fn test_sorting_by_keep_scalars_is_stable() {
  let mut document = parse("items:\n  - id: 1\n    t: |+\n      a\n\n    z: 9\n  - id: 2\n    t: b\n  - id: 3\n    t: |+\n      a\n\n");
  let fields = [yerba::SortField::asc("t")];

  document.sort_items("items", &fields, true).unwrap();
  let once = document.to_string();
  document.sort_items("items", &fields, true).unwrap();

  assert_eq!(document.to_string(), once);
  assert_eq!(document.get_all("items[].id"), ["1", "3", "2"]);
}

// --- Block scalars as keys ---

#[test]
fn test_block_scalar_keys_can_be_selected() {
  let yaml = "m:\n  ? |\n    a\n  : 1\n  b: 2\n";
  assert_eq!(parse(yaml).get("m.a").as_deref(), Some("1"));

  for selector in ["m.a", "m.a\n"] {
    let mut document = parse(yaml);
    document.set_plain(selector, "9").unwrap();
    assert_eq!(document.to_string(), "m:\n  ? |\n    a\n  : 9\n  b: 2\n");
  }

  let mut document = parse(yaml);
  document.sort_keys("m", &["b", "a"]).unwrap();
  assert_eq!(document.to_string(), "m:\n  b: 2\n  ? |\n    a\n  : 1\n");

  let mut document = parse(yaml);
  document.delete("m.a").unwrap();
  assert_eq!(document.to_string(), "m:\n  b: 2\n");
}

#[test]
fn test_exact_keys_win_over_keys_with_a_final_line_break() {
  let document = parse("? |\n  a\n: 1\na: 2\n");
  assert_eq!(document.get("a").as_deref(), Some("2"));
}

#[test]
fn test_collection_style_quotes_keys_that_need_it() {
  let mut document = parse("m:\n  ? |\n    a\n  : 1\n  \"a, b\": 2\n  1: 3\n  plain: 4\n");
  document.enforce_collection_style("flow", Some("m")).unwrap();
  assert_eq!(document.to_string(), "m: {\"a\\n\": 1, \"a, b\": 2, 1: 3, plain: 4}\n");
  assert!(yaml_serde::from_str::<yaml_serde::Value>(&document.to_string()).is_ok());

  let mut document = parse("m: {\"a: b\": 1, \"#c\": 2}\n");
  document.enforce_collection_style("block", Some("m")).unwrap();
  assert_eq!(document.to_string(), "m:\n  \"a: b\": 1\n  \"#c\": 2\n");
}

// --- Output ---

#[cfg(feature = "cli")]
#[test]
fn test_raw_output_prints_one_line_per_value() {
  let directory = std::env::temp_dir().join(format!("yerba-raw-{}", std::process::id()));
  std::fs::create_dir_all(&directory).unwrap();
  let file = directory.join("raw.yml");
  std::fs::write(&file, "- id: |\n    a\n- id: b\n").unwrap();

  let output = std::process::Command::new(env!("CARGO_BIN_EXE_yerba"))
    .args(["get", file.to_str().unwrap(), "[].id", "--raw"])
    .output()
    .unwrap();

  std::fs::remove_dir_all(&directory).unwrap();
  assert_eq!(String::from_utf8(output.stdout).unwrap(), "a\nb\n");
}

#[test]
fn test_annotations_escape_line_breaks() {
  let annotation = yerba::error::GitHubAnnotation {
    level: "error ",
    file: "a.yml".to_string(),
    line: Some(3),
    message: "duplicate: \"a\n\"".to_string(),
  };
  assert_eq!(annotation.to_string(), "::error file=a.yml,line=3::duplicate: \"a%0A\"");
}
