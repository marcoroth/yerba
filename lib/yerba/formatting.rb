# frozen_string_literal: true

require "date"
require "json"

module Yerba
  module Formatting
    LITERAL_KEY = "$yerba::private::Literal"
    JSON_INTEGERS = (-(2**63)..((2**64) - 1))

    private_constant :LITERAL_KEY, :JSON_INTEGERS

    def self.to_json_text(value)
      JSON.generate(wrap_literals(value))
    end

    def self.wrap_literals(value)
      return value if value.is_a?(String)

      case value
      when Hash then value.transform_values { |child| wrap_literals(child) }
      when Array then value.map { |child| wrap_literals(child) }
      when Float then value.finite? ? value : { LITERAL_KEY => translate_float(value) }
      when Integer then JSON_INTEGERS.cover?(value) ? value : { LITERAL_KEY => value.to_s }
      when Date then { LITERAL_KEY => value.to_s }
      when Map then wrap_literals(value.to_hash)
      when Sequence then wrap_literals(value.to_a)
      when Scalar then wrap_scalar(value)
      else value
      end
    end

    def self.wrap_scalar(scalar)
      return wrap_literals(scalar.value) unless scalar.value.is_a?(String) && [:single, :double].include?(scalar.quote_style)

      { LITERAL_KEY => scalar.to_yaml }
    end

    private_class_method :wrap_literals, :wrap_scalar

    def self.quote(value, style)
      Yerba.quote_scalar(value.to_s, style)
    end

    def self.to_flow_yaml(value)
      json_to_yaml(to_json_text(value), true)
    end

    def self.to_block_yaml(value)
      json_to_yaml(to_json_text(value), false)
    end

    def self.to_scalar_value(value, style: nil)
      case value
      when true then "true"
      when false then "false"
      when nil then "null"
      when String then Yerba.quote_scalar(value, style)
      when Float then translate_float(value)
      else value.to_s
      end
    end

    def self.translate_float(value)
      if value.nan?
        ".nan"
      elsif value.infinite?
        value.negative? ? "-.inf" : ".inf"
      else
        value.to_s
      end
    end

    def self.to_yaml_document(value)
      raise ArgumentError, "expected Array or Hash, got #{value.class}" unless value.is_a?(Array) || value.is_a?(Hash)

      "---\n#{to_block_yaml(value)}\n"
    end
  end
end
