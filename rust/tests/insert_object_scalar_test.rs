use yerba::{json_to_yaml_text, QuoteStyle};

#[test]
fn multiline_strings_are_escaped_rather_than_broken_across_lines() {
  let value = serde_json::json!({ "desc": "line one\nline two" });
  let yaml = json_to_yaml_text(&value, &QuoteStyle::Double, 0);

  assert_eq!(yaml, "desc: \"line one\\nline two\"");
}

#[test]
fn tabs_and_control_characters_are_escaped() {
  let value = serde_json::json!({ "desc": "a\tb\u{7}c" });
  let yaml = json_to_yaml_text(&value, &QuoteStyle::Double, 0);

  assert_eq!(yaml, "desc: \"a\\tb\\x07c\"");
}

#[test]
fn an_empty_sequence_is_written_inline() {
  let value = serde_json::json!({ "speakers": [], "date": "x" });
  let yaml = json_to_yaml_text(&value, &QuoteStyle::Double, 0);

  assert_eq!(yaml, "speakers: []\ndate: \"x\"");
}

#[test]
fn an_empty_mapping_is_written_inline() {
  let value = serde_json::json!({ "meta": {}, "date": "x" });
  let yaml = json_to_yaml_text(&value, &QuoteStyle::Double, 0);

  assert_eq!(yaml, "meta: {}\ndate: \"x\"");
}

#[test]
fn a_multiline_string_cannot_be_single_quoted() {
  let value = serde_json::json!({ "desc": "line one\nline two" });
  let yaml = json_to_yaml_text(&value, &QuoteStyle::Single, 0);

  assert_eq!(yaml, "desc: \"line one\\nline two\"");
}

#[test]
fn test_float_exponents_keep_a_decimal_point_and_sign() {
  for (float, expected) in [
    (1e20, "1.0e+20"),
    (1e-7, "1.0e-07"),
    (1.5e300, "1.5e+300"),
    (46.948093, "46.948093"),
    (1.0, "1.0"),
  ] {
    let yaml = json_to_yaml_text(&serde_json::json!(float), &QuoteStyle::Plain, 0);

    assert_eq!(yaml, expected);
  }
}

#[test]
fn test_literals_are_written_as_they_are() {
  let literal = |text: &str| serde_json::json!({ "$yerba::private::Literal": text });
  let value = serde_json::json!({ "a": literal(".inf"), "b": [literal(".nan"), 1], "c": { "d": literal("1180591620717411303424") } });

  assert_eq!(json_to_yaml_text(&literal("-.inf"), &QuoteStyle::Double, 0), "-.inf");
  assert_eq!(json_to_yaml_text(&serde_json::json!([literal(".inf")]), &QuoteStyle::Double, 0), "- .inf");
  assert_eq!(
    json_to_yaml_text(&value, &QuoteStyle::Double, 0),
    "a: .inf\nb:\n  - .nan\n  - 1\nc:\n  d: 1180591620717411303424"
  );
}
