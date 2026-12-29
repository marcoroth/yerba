# frozen_string_literal: true

require "test_helper"
require "yaml"

class DocumentScalarValuesTest < Minitest::Spec
  VALUES = [
    true,
    false,
    nil,
    0,
    -42,
    (2**62),
    (2**64) - 1,
    2**64,
    2**70,
    -(2**63),
    -(2**63) - 1,
    -(2**70),
    10**100
  ].freeze

  WRITERS = {
    "Document#[]=" => ->(document, value) { document["target"] = value },
    "Document#set" => ->(document, value) { document.set("target", value) },
    "Document#insert" => ->(document, value) { document.insert("new", value) },
    "a hash assignment" => ->(document, value) { document["target"] = { "a" => value } },
    "Sequence#<<" => ->(document, value) { document["list"] << value },
    "Sequence#<< on a quoted sequence" => ->(document, value) { document["quoted"] << value },
    "Sequence#<< with a hash" => ->(document, value) { document["maps"] << { "a" => value } },
    "Sequence#<< with a nested hash" => ->(document, value) { document["maps"] << { "id" => 1, "a" => { "b" => [value] } } },
    "Sequence#concat" => ->(document, value) { [value, "last"].then { |items| document["list"].concat(items) } },
    "Sequence#concat with hashes" => ->(document, value) { [value, "last"].map { |item| { "a" => item } }.then { |items| document["maps"].concat(items) } },
  }.freeze

  EXPECTED = {
    "Document#[]=" => ->(result) { result["target"] },
    "Document#set" => ->(result) { result["target"] },
    "Document#insert" => ->(result) { result.fetch("new") },
    "a hash assignment" => ->(result) { result["target"].fetch("a") },
    "Sequence#<<" => ->(result) { result["list"].fetch(1) },
    "Sequence#<< on a quoted sequence" => ->(result) { result["quoted"].fetch(1) },
    "Sequence#<< with a hash" => ->(result) { result["maps"].fetch(1).fetch("a") },
    "Sequence#<< with a nested hash" => ->(result) { result["maps"].fetch(1).fetch("a").fetch("b").fetch(0) },
    "Sequence#concat" => ->(result) { result["list"].fetch(1) },
    "Sequence#concat with hashes" => ->(result) { result["maps"].fetch(1).fetch("a") },
  }.freeze

  SOURCE = <<~YAML
    target: placeholder
    list:
      - placeholder
    quoted:
      - "placeholder"
    maps:
      - a: placeholder
  YAML

  WRITERS.each do |name, writer|
    VALUES.each do |value|
      test "#{name} keeps #{value.inspect}" do
        document = Yerba.parse(SOURCE)
        writer.call(document, value)
        actual = EXPECTED.fetch(name).call(YAML.safe_load(document.to_s))

        value.nil? ? assert_nil(actual) : assert_equal(value, actual)
      end
    end
  end

  test "Sequence#<< keeps strings that read as another type quoted" do
    document = Yerba.parse("list:\n  - a\n")
    ["true", "null", "", ".inf", (2**70).to_s].each { |string| document["list"] << string }

    assert_equal ["a", "true", "null", "", ".inf", (2**70).to_s], YAML.safe_load(document.to_s)["list"]
  end

  test "a large integer survives garbage collection while it is written" do
    document = Yerba.parse("target: x\n")

    GC.stress = true
    document["target"] = 10**100
    GC.stress = false

    assert_equal "target: #{10**100}\n", document.to_s
  ensure
    GC.stress = false
  end
end
