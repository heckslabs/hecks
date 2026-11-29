require "spec_helper"
require "tmpdir"
require "fileutils"
require_relative "support/hecks_harness_binary"

# A session opened for a role is started as that role's agent, so the project's guard hook hears
# the role and judges each Bash call; a role with no role file in the checkout is refused, since
# it would run unguarded. The child is a stand-in `claude` that writes its arguments.
RSpec.describe "A harness session held to its role", :io do
  include_context "with the hecks-harness binary"

  around do |example|
    Dir.mktmpdir("harness-role") do |dir|
      @dir = dir
      example.run
    end
  end

  def checkout(roles)
    FileUtils.mkdir_p(File.join(@dir, ".claude/agents"))
    roles.each { |role| File.write(File.join(@dir, ".claude/agents/#{role}.md"), "You are a role.\n") }
    claude = File.join(@dir, "claude")
    File.write(claude, "#!/bin/sh\necho \"$@\" > #{@dir}/argv\ncat > /dev/null\n")
    FileUtils.chmod(0o755, claude)
    claude
  end

  def open_coder(claude)
    launch = ->(_name) { { program: claude, role: "coder", cwd: @dir } }
    supervisor = Hecks::Harness::Supervisor.new(launch: launch)
    yield supervisor
  ensure
    supervisor&.quit
    supervisor&.close
  end

  def stopped_after(supervisor)
    yield
    supervisor.stop(name: "coder")
    loop { break if (supervisor.next_tell(5) || { "tell" => "stopped" })["tell"] == "stopped" }
  end

  it "starts the role's session as that role's agent" do
    open_coder(checkout(%w[coder])) do |supervisor|
      stopped_after(supervisor) { supervisor.open(name: "coder", brief: "go") }
      expect(File.read(File.join(@dir, "argv"))).to include("--agent coder")
    end
  end

  it "refuses a role whose role file the checkout lacks, naming the file" do
    open_coder(checkout([])) do |supervisor|
      expect { supervisor.open(name: "coder", brief: "go") }
        .to raise_error(Hecks::Harness::Supervisor::Refused, /coder\.md/)
    end
  end
end
