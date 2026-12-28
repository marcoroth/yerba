# frozen_string_literal: true

require "test_helper"
require "yaml"

class DocumentInsertNestedItemTest < Minitest::Spec
  ITEMS = [
    { "a" => { "b" => 0 } },
    { "a" => { "b" => { "c" => 0 } } },
    { "a" => { "b" => [0, 1] } },
    { "a" => { "b" => 0, "c" => 1 } },
    { "a" => [0, 1] },
    { "a" => [{ "b" => 0, "c" => 1 }, { "b" => 2 }] },
    { "a" => { "b" => 0 }, "z" => 1 },
    { "a" => { "b" => 0 }, "z" => { "y" => 1 } },
    { "z" => 1, "a" => { "b" => 0 } },
    { "a" => { "b" => "line one\nline two" } }
  ].freeze

  SOURCES = {
    "an indented sequence" => ["items:\n  - a: x\n", ->(document) { document["items"] }, ->(result) { result["items"] }],
    "a compact sequence" => ["items:\n- a: x\n", ->(document) { document["items"] }, ->(result) { result["items"] }],
    "an empty sequence" => ["items: []\n", ->(document) { document["items"] }, ->(result) { result["items"] }],
    "a root sequence" => ["- a: x\n", :root.to_proc, :itself.to_proc],
  }.freeze

  SOURCES.each do |name, (source, sequence, items)|
    ITEMS.each do |item|
      test "<< on #{name} keeps #{item}" do
        document = Yerba.parse(source)
        sequence.call(document) << item

        assert_equal item, items.call(YAML.safe_load(document.to_s)).last
      end

      next if name == "an empty sequence"

      test "concat on #{name} keeps #{item}" do
        document = Yerba.parse(source)
        added = [item, { "last" => true }]
        sequence.call(document).concat(added)

        assert_equal added, items.call(YAML.safe_load(document.to_s)).last(2)
      end
    end
  end

  test "<< with a map read from another document keeps its nesting" do
    source = Yerba.parse("list:\n  - a:\n      b: 0\n")
    document = Yerba.parse("items:\n  - x: 1\n")
    document["items"] << source["list[0]"]

    assert_equal "items:\n  - x: 1\n  - a:\n      b: 0\n", document.to_s
  end
end
