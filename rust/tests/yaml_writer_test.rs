use yerba::{json_to_yaml_flow_text, json_to_yaml_text, QuoteStyle};

#[test]
fn unsafe_keys_are_quoted() {
  let value = serde_json::json!({ "a: b": 1, "#c": 2, "": 3, "1": 4, "x, y": 5 });

  assert_eq!(
    json_to_yaml_text(&value, &QuoteStyle::Plain, 0),
    "\"a: b\": 1\n\"#c\": 2\n\"\": 3\n1: 4\nx, y: 5"
  );
  assert_eq!(
    json_to_yaml_flow_text(&value, &QuoteStyle::Plain),
    "{\"a: b\": 1, \"#c\": 2, \"\": 3, 1: 4, \"x, y\": 5}"
  );
}

#[test]
fn empty_and_nested_collections() {
  let value = serde_json::json!([{}, [], [[1, { "a": "b, c" }]], { "a": [{ "b": 1, "c": 2 }] }]);

  assert_eq!(
    json_to_yaml_text(&value, &QuoteStyle::Plain, 0),
    "- {}\n- []\n- [[1, {a: \"b, c\"}]]\n- a:\n    - b: 1\n      c: 2"
  );
}
