# frozen_string_literal: true

require "test_helper"

class PanicTest < Minitest::Spec
  test "turns a panic into an exception instead of taking the process down" do
    error = assert_raises(Yerba::PanicError) { Yerba.send(:panic_for_test) }

    assert_equal "a deliberate panic", error.message
    assert_kind_of Yerba::Error, error
  end

  test "a panic is reported once, and later calls work" do
    assert_raises(Yerba::PanicError) { Yerba.send(:panic_for_test) }

    document = Yerba::Document.parse("name: Yerba\n")

    assert document.exists?("name")
    refute document.exists?("missing")
  end
end
