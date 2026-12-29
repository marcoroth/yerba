use yerba::{Document, InsertPosition};

fn json_items(source: &str, value: serde_json::Value) -> [String; 2] {
  let mut single = Document::parse(source).unwrap();
  single.insert_object("items", &value, InsertPosition::Last).unwrap();

  let mut several = Document::parse(source).unwrap();
  several.insert_objects("items", &[value]).unwrap();

  [single.to_string(), several.to_string()]
}

fn fragment(value: &str) -> String {
  let mut document = Document::parse("items:\n  - a: x\n").unwrap();
  document.insert_fragment_into("items", value, InsertPosition::Last).unwrap();

  document.to_string()
}

#[test]
fn test_object_with_a_collection_under_its_only_key() {
  let source = "items:\n  - a: x\n";

  for output in json_items(source, serde_json::json!({ "a": { "b": 0 } })) {
    assert_eq!(output, "items:\n  - a: x\n  - a:\n      b: 0\n");
  }

  for output in json_items(source, serde_json::json!({ "a": { "b": { "c": [1, 2] }, "d": 3 } })) {
    assert_eq!(
      output,
      "items:\n  - a: x\n  - a:\n      b:\n        c:\n          - 1\n          - 2\n      d: 3\n"
    );
  }
}

#[test]
fn test_fragment_that_is_valid_on_its_own_keeps_its_indentation() {
  assert_eq!(fragment("a:\n  b: 0"), "items:\n  - a: x\n  - a:\n      b: 0\n");
  assert_eq!(fragment("a: # note\n  b: 0"), "items:\n  - a: x\n  - a: # note\n      b: 0\n");
  assert_eq!(fragment("a: |\n  text"), "items:\n  - a: x\n  - a: |\n      text\n");
}

#[test]
fn test_fragment_cut_out_of_an_indented_block_is_dedented() {
  assert_eq!(fragment("name: x\n    id: 1"), "items:\n  - a: x\n  - name: x\n    id: 1\n");
  assert_eq!(fragment("a:\n      b: 0\n    c: 1"), "items:\n  - a: x\n  - a:\n      b: 0\n    c: 1\n");
  assert_eq!(fragment("- x\n    - y"), "items:\n  - a: x\n  - - x\n    - y\n");
}
