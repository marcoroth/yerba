# frozen_string_literal: true

require "test_helper"

class DocumentCoordinatesTest < Minitest::Spec
  LOCATION = <<~YAML.freeze
    ---
    coordinates:
      latitude: 52.5200066
      longitude: 13.404954#{" "}
  YAML

  test "updating nested coordinates shortens them" do
    document = Yerba::Document.parse(LOCATION)
    document["coordinates.latitude"] = "38.7200024".to_f
    document["coordinates.longitude"] = "-9.1393366".to_f

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: 38.7200024
        longitude: -9.1393366#{" "}
    YAML
  end

  test "setting nested coordinates from a hash keeps them" do
    document = Yerba::Document.parse(LOCATION)
    document["coordinates"] = { latitude: "38.7200024".to_f, longitude: "-9.1393366".to_f }

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: 38.7200024
        longitude: -9.1393366#{" "}
    YAML
  end

  test "setting nested coordinates to NAN writes .nan" do
    document = Yerba::Document.parse(LOCATION)
    document["coordinates.latitude"] = Float::NAN
    document["coordinates.longitude"] = Float::NAN

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: .nan
        longitude: .nan#{" "}
    YAML
  end

  test "setting infinite coordinates from a hash" do
    document = Yerba::Document.parse(LOCATION)
    document["coordinates"] = { latitude: Float::INFINITY, longitude: -Float::INFINITY }

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: .inf
        longitude: -.inf#{" "}
    YAML
  end

  test "setting NaN coordinates from a hash writes .nan" do
    document = Yerba::Document.parse(LOCATION)
    document["coordinates"] = { latitude: Float::NAN, longitude: Float::NAN }

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: .nan
        longitude: .nan#{" "}
    YAML
  end

  test "setting nested coordinates to Infinity writes .inf and -.inf" do
    document = Yerba::Document.parse(LOCATION)
    document["coordinates.latitude"] = Float::INFINITY
    document["coordinates.longitude"] = -Float::INFINITY

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: .inf
        longitude: -.inf#{" "}
    YAML
  end

  test "set keeps full float precision" do
    document = Yerba::Document.parse(LOCATION)
    document.set("coordinates.latitude", "38.7200024".to_f)
    document.set("coordinates.longitude", "-9.1393366".to_f)

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: 38.7200024
        longitude: -9.1393366#{" "}
    YAML
  end

  test "set writes .nan for NaN" do
    document = Yerba::Document.parse(LOCATION)
    document.set("coordinates.latitude", Float::NAN)
    document.set("coordinates.longitude", Float::NAN)

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: .nan
        longitude: .nan#{" "}
    YAML
  end

  test "set writes .inf and -.inf for Infinity" do
    document = Yerba::Document.parse(LOCATION)
    document.set("coordinates.latitude", Float::INFINITY)
    document.set("coordinates.longitude", -Float::INFINITY)

    assert_equal <<~YAML, document.to_s
      ---
      coordinates:
        latitude: .inf
        longitude: -.inf#{" "}
    YAML
  end
end
