# frozen_string_literal: true

require "test_helper"
require "yaml"

class DocumentFloatTest < Minitest::Spec
  FLOATS = {
    46.948093 => "46.948093",
    139.691711 => "139.691711",
    1_234_567.89 => "1234567.89",
    0.1 + 0.2 => "0.30000000000000004",
    -0.5 => "-0.5",
    1.0 => "1.0",
    1e20 => "1.0e+20",
    1e-7 => "1.0e-07",
    Float::MAX => "1.7976931348623157e+308",
    Float::INFINITY => ".inf",
    -Float::INFINITY => "-.inf",
    Float::NAN => ".nan",
  }.freeze

  WRITERS = {
    "Document#[]= on an existing key" => ->(document, float) { document["value"] = float },
    "Document#[]= on a new key" => ->(document, float) { document["new"] = float },
    "Document#set" => ->(document, float) { document.set("value", float) },
    "Document#insert" => ->(document, float) { document.insert("new", float) },
    "Scalar#value=" => ->(document, float) { document["value"].value = float },
    "Map#[]=" => ->(document, float) { document["map"]["a"] = float },
    "Map#insert" => ->(document, float) { document["map"].insert("b", float, before: "a") },
    "a hash assignment" => ->(document, float) { document["map"] = { "a" => float } },
    "an array assignment" => ->(document, float) { document["list"] = [float] },
    "Sequence#<<" => ->(document, float) { document["list"] << float },
    "Sequence#<< on a quoted sequence" => ->(document, float) { document["quoted"] << float },
    "Sequence#<< with a Scalar" => ->(document, float) { document["list"] << Yerba::Scalar.new(float) },
  }.freeze

  SOURCE = <<~YAML
    value: placeholder
    map:
      a: placeholder
    list:
      - placeholder
    quoted:
      - "placeholder"
  YAML

  def floats_in(value)
    case value
    when Hash then value.values.flat_map { |child| floats_in(child) }
    when Array then value.flat_map { |child| floats_in(child) }
    when Float then [value]
    else []
    end
  end

  def assert_float_written(expected, document)
    actual = floats_in(YAML.safe_load(document.to_s))

    assert_equal 1, actual.length, document.to_s

    if expected.nan?
      assert_predicate actual.first, :nan?
    else
      assert_equal [expected], actual
    end
  end

  WRITERS.each do |name, writer|
    FLOATS.each do |float, text|
      test "#{name} writes #{text}" do
        document = Yerba.parse(SOURCE)
        writer.call(document, float)

        assert_includes document.to_s, text
        assert_float_written float, document
      end
    end
  end

  FLOATS.each do |float, text|
    next unless float.finite?

    test "Sequence#concat keeps #{text} a float" do
      document = Yerba.parse(SOURCE)
      items = [float]
      document["list"].concat(items)

      assert_float_written float, document
    end

    test "Sequence#<< with a hash keeps #{text} a float" do
      document = Yerba.parse("list:\n  - a: x\n")
      document["list"] << { "a" => float }

      assert_float_written float, document
    end
  end

  test "Sequence#<< writes integers unquoted" do
    document = Yerba.parse("list:\n  - \"a\"\n")
    document["list"] << 42
    document["list"] << (2**70)

    assert_equal "list:\n  - \"a\"\n  - 42\n  - #{2**70}\n", document.to_s
  end

  test "Sequence#<< keeps a number-like string quoted" do
    document = Yerba.parse("list:\n  - 1.5\n")
    document["list"] << "46.948093"

    assert_equal "list:\n  - 1.5\n  - \"46.948093\"\n", document.to_s
  end

  test "a disconnected sequence formats special floats" do
    sequence = Yerba::Sequence.new([Float::INFINITY, Float::NAN, 1.5])

    assert_equal "- .inf\n- .nan\n- 1.5", sequence.to_yaml
  end

  test "a disconnected map formats special floats" do
    map = Yerba::Map.new({ "a" => Float::INFINITY, "b" => Float::NAN, "c" => 1.5 })

    assert_equal "a: .inf\nb: .nan\nc: 1.5", map.to_yaml
  end
end
