# frozen_string_literal: true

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
      case value
      when Hash then value.transform_values { |child| wrap_literals(child) }
      when Array then value.map { |child| wrap_literals(child) }
      when Float then value.finite? ? value : { LITERAL_KEY => translate_float(value) }
      when Integer then JSON_INTEGERS.cover?(value) ? value : { LITERAL_KEY => value.to_s }
      else value
      end
    end

    private_class_method :wrap_literals

    def self.quote(value, style)
      Yerba.quote_scalar(value.to_s, style)
    end

    def self.to_yaml_value(value)
      case value
      when Array
        return "[]" if value.empty?

        items = value.map { |item| to_yaml_value(item) }

        "[#{items.join(", ")}]"
      when Hash
        return "{}" if value.empty?

        pairs = value.map { |key, value| "#{key}: #{to_yaml_value(value)}" }

        "{#{pairs.join(", ")}}"
      else
        to_scalar_value(value, style: "flow")
      end
    end

    def self.to_block_yaml_value(value, indent = 0)
      prefix = "  " * indent

      case value
      when Array
        return "[]" if value.empty?

        value.map { |item|
          if item.is_a?(Hash)
            inner = to_block_yaml_value(item, indent + 1)
            "#{prefix}- #{inner.lstrip}"
          else
            "#{prefix}- #{to_scalar_value(item)}"
          end
        }.join("\n")
      when Hash
        return "{}" if value.empty?

        value.map { |key, value|
          case value
          when Array, Hash
            if value.empty?
              "#{prefix}#{key}: #{to_yaml_value(value)}"
            else
              "#{prefix}#{key}:\n#{to_block_yaml_value(value, indent + 1)}"
            end
          else
            "#{prefix}#{key}: #{to_scalar_value(value)}"
          end
        }.join("\n")
      else
        to_scalar_value(value)
      end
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
      case value
      when Array
        value.empty? ? "---\n[]\n" : "---\n#{to_block_yaml_value(value)}\n"
      when Hash
        value.empty? ? "---\n{}\n" : "---\n#{to_block_yaml_value(value)}\n"
      else
        raise ArgumentError, "expected Array or Hash, got #{value.class}"
      end
    end
  end
end
