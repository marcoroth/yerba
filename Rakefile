# frozen_string_literal: true

require "bundler/gem_tasks"
require "rake/testtask"

begin
  require "rake/extensiontask"

  PLATFORMS = [
    "aarch64-linux-gnu",
    "aarch64-linux-musl",
    "arm-linux-gnu",
    "arm64-darwin",
    "x86_64-darwin",
    "x86_64-linux-gnu",
    "x86_64-linux-musl"
  ].freeze

  RCD_NATIVE_RUBY = "4.1.0-preview2"

  RUST_TARGETS = {
    "aarch64-linux-gnu" => "aarch64-unknown-linux-gnu",
    "aarch64-linux-musl" => "aarch64-unknown-linux-musl",
    "arm-linux-gnu" => "armv7-unknown-linux-gnueabihf",
    "arm64-darwin" => "aarch64-apple-darwin",
    "x86_64-darwin" => "x86_64-apple-darwin",
    "x86_64-linux-gnu" => "x86_64-unknown-linux-gnu",
    "x86_64-linux-musl" => "x86_64-unknown-linux-musl",
  }.freeze

  RUST_TOOLCHAIN_PREFIXES = {
    "aarch64-unknown-linux-gnu" => "aarch64-linux-gnu",
    "aarch64-unknown-linux-musl" => "aarch64-linux-musl",
    "armv7-unknown-linux-gnueabihf" => "arm-linux-gnueabihf",
    "aarch64-apple-darwin" => "aarch64-apple-darwin",
    "x86_64-apple-darwin" => "x86_64-apple-darwin",
    "x86_64-unknown-linux-musl" => "x86_64-linux-musl",
  }.freeze

  exttask = Rake::ExtensionTask.new do |ext|
    ext.name = "yerba"
    ext.source_pattern = "*.{c,h}"
    ext.ext_dir = "ext/yerba"
    ext.lib_dir = "lib/yerba"
    ext.gem_spec = Gem::Specification.load("yerba.gemspec")
    ext.cross_compile = true
    ext.cross_platform = PLATFORMS
  end

  desc "Build the Rust library for the native platform"
  task :cargo do
    sh "cargo build --release"

    FileUtils.rm_f(Dir.glob("tmp/*/yerba/*/yerba.{bundle,so}"))
  end

  Rake::Task["compile"].prerequisites.unshift("cargo")

  namespace "gem" do
    task "prepare" do
      require "rake_compiler_dock"

      sh "bundle config set cache_all true"

      gemspec_path = File.expand_path("./yerba.gemspec", __dir__)
      spec = eval(File.read(gemspec_path), binding, gemspec_path) # rubocop:disable Security/Eval

      RakeCompilerDock.set_ruby_cc_version(spec.required_ruby_version.as_list)
    rescue LoadError
      abort "rake_compiler_dock is required for this task"
    end

    PLATFORMS.each do |platform|
      desc "Build all native binary gems in parallel"
      multitask "native" => platform

      desc "Build the native gem for #{platform}"
      task platform => "prepare" do
        rust_target = RUST_TARGETS.fetch(platform)
        rust_env = ["RCD_PLATFORM=#{platform}"]

        if (prefix = RUST_TOOLCHAIN_PREFIXES[rust_target])
          target_env = rust_target.upcase.tr("-", "_")
          compiler = rust_target.include?("darwin") ? "#{prefix}-clang" : "#{prefix}-gcc"

          rust_env << "CARGO_TARGET_#{target_env}_LINKER=#{compiler}"
          rust_env << "CC_#{rust_target.tr("-", "_")}=#{compiler}"
          rust_env << "AR_#{rust_target.tr("-", "_")}=#{prefix}-ar"
        end

        # The rake-compiler-dock images do not ship a Rust toolchain, so install one
        # into the container before building.
        install_rust = "command -v cargo >/dev/null || " \
                       "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | " \
                       "sh -s -- -y --profile minimal --default-toolchain stable; " \
                       '[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"; ' \
                       "rustup target add #{rust_target}"

        RakeCompilerDock.sh(
          "#{install_rust} && " \
          "export #{rust_env.join(" ")} && " \
          "cargo build --release --target #{rust_target} && " \
          "mkdir -p exe/#{platform} && cp target/#{rust_target}/release/yerba exe/#{platform}/yerba && " \
          "rake native:#{platform} gem RUBY_CC_VERSION='#{ENV.fetch("RUBY_CC_VERSION", nil)}'",
          platform: platform,
          ruby: RCD_NATIVE_RUBY
        )
      end
    end
  end
rescue LoadError => e
  warn "WARNING: Failed to load extension tasks: #{e.message}"

  desc "Compile task not available (rake-compiler not installed)"
  task :compile do
    abort "rake-compiler is required: #{e.message}\n\nRun: bundle install"
  end
end

Rake::TestTask.new(:test) do |t|
  t.libs << "test"
  t.libs << "lib"
  t.libs << "ext"
  t.test_files = FileList["test/**/*_test.rb"]
end

task test: :compile
task default: [:test]

Dir["rakelib/**/*.rake"].each { |f| load f }
