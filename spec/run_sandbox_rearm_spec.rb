require "spec_helper"

RSpec.describe "a second run of the sandbox" do
  around do |example|
    File.write(File.join(RunSandbox.path("home"), "left-behind"), "x")
    saved = Dir.home
    RunSandbox.disarm!
    example.run
  ensure
    RunSandbox.arm!
    ENV["HOME"] = saved
  end

  it "gets the real environment back when the first ends" do
    expect(Dir.home).not_to start_with(RunSandbox.root)
  end

  it "forgets a cache root the process resolved before the run was armed" do
    resolve_cache_root_under(Dir.mktmpdir("hecks-earlier-cache"))
    RunSandbox.arm!
    expect(RunSandbox.inside?(Hecks::CacheDir.root)).to be(true)
  end

  it "starts from an empty home" do
    RunSandbox.arm!
    expect(Dir.children(RunSandbox.path("home"))).to be_empty
  end

  def resolve_cache_root_under(dir)
    saved = ENV.to_h
    ENV["XDG_CACHE_HOME"] = dir
    Hecks::CacheDir.reset!
    Hecks::CacheDir.root
  ensure
    ENV.replace(saved)
  end
end
