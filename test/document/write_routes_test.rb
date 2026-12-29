# frozen_string_literal: true

require "test_helper"
require "yaml"

class DocumentWriteRoutesTest < Minitest::Spec
  SOURCE = <<~YAML
    map:
      first: x
      last: y
    list:
      - a: x
    quoted:
      - "x"
    deep:
      - inner:
          list:
            - x
  YAML

  ROUTES = {
    "Document.from" => [
      ->(_document, value) { Yerba::Document.from({ "value" => value }) },
      ->(data) { data["value"] }
    ],
    "replacing a map value" => [
      ->(document, value) { document["map"]["first"] = value },
      ->(data) { data["map"]["first"] }
    ],
    "adding a map value" => [
      ->(document, value) { document["map"]["new"] = value },
      ->(data) { data["map"]["new"] }
    ],
    "setting a flow value" => [
      ->(document, value) { document["map"].set("first", value, style: :flow) },
      ->(data) { data["map"]["first"] }
    ],
    "<<" => [
      ->(document, value) { document["list"] << value },
      ->(data) { data["list"].last }
    ],
    "<< to a quoted list" => [
      ->(document, value) { document["quoted"] << value },
      ->(data) { data["quoted"].last }
    ],
    "<< to a nested list" => [
      ->(document, value) { document["deep[0].inner.list"] << value },
      ->(data) { data["deep"][0]["inner"]["list"].last }
    ],
    "concat" => [
      lambda { |document, value|
        items = [value, 1]
        document["list"].concat(items)
      },
      ->(data) { data["list"][-2] }
    ],
  }.freeze

  VALUES = {
    "an empty array" => [],
    "an empty hash" => {},
    "empty collections in an array" => [[], {}],
    "empty collections in a hash" => { "a" => [], "b" => {} },
    "nested arrays" => [[1, 2], [3]],
    "a hash in a nested array" => [[{ "a" => 1, "b" => "x, y" }]],
    "nested hashes" => { "a" => [{ "b" => 1, "c" => { "d" => [1, 2] } }] },
    "nil in a nested array" => [[nil, true]],
    "infinity in a nested array" => [[Float::INFINITY, 2**70]],
    "strings that look like other types" => { "a" => ["true", "1", "null", ""] },
    "a multi-line string" => { "a" => "one\ntwo\n" },
    "a date" => { "a" => Date.new(2026, 1, 2) },
    "a key with a colon" => { "a: b" => 1 },
    "a key ending in a colon" => { "a:" => 1 },
    "a key starting with a dash" => { "- a" => 1 },
    "a key starting with a hash sign" => { "#a" => 1 },
    "a key with a comma" => { "a, b" => 1 },
    "a key with a line break" => { "a\nb" => 1 },
    "an empty key" => { "" => 1 },
    "an integer key" => { 1 => 2 },
  }.freeze

  ROUTES.each do |route, (write, read)|
    VALUES.each do |name, value|
      test "#{route} writes #{name}" do
        document = Yerba.parse(SOURCE)
        result = write.call(document, value)
        document = result if route == "Document.from"

        data = YAML.safe_load(document.to_s, permitted_classes: [Date])

        assert_equal value, read.call(data)
      end
    end
  end

  test "keys that look like other types stay plain" do
    document = Yerba::Document.from({ "1" => "a", "true" => "b" })

    assert_equal "---\n1: a\ntrue: b\n", document.to_s
  end

  test "symbols are written as strings" do
    document = Yerba::Document.from({ "a" => :abc, "b" => :true }) # rubocop:disable Lint/BooleanSymbol

    assert_equal "---\na: abc\nb: \"true\"\n", document.to_s
  end

  test "nested Yerba nodes are written as their values" do
    scalar = Yerba::Scalar.new("x", quote_style: :single)
    document = Yerba::Document.from({ "a" => scalar, "b" => Yerba::Map.new({ "c" => 1 }), "d" => Yerba::Sequence.new([1]) })

    assert_equal "---\na: 'x'\nb:\n  c: 1\nd:\n  - 1\n", document.to_s
  end

  test "standalone nodes render nested and unsafe values" do
    assert_equal "a: \"true\"\nb:\n  - 1", Yerba::Map.new({ "a" => "true", "b" => [1] }).to_yaml
    assert_equal "- \"a: b\"\n- [1]\n- c: 1", Yerba::Sequence.new(["a: b", [1], { "c" => 1 }]).to_yaml
    assert_equal "{}", Yerba::Map.new({}).to_yaml
    assert_equal "[]", Yerba::Sequence.new([]).to_yaml
  end
end
