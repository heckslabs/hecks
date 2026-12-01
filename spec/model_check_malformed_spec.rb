require "spec_helper"
require "hecks"
require "hecks/tools/model_check"
require "fileutils"
require "tmpdir"

# `hecks model_check` names a malformed bluebook and exits 1; it never prints a stack trace.
RSpec.describe Hecks::Tools::ModelCheck do
  MALFORMED_BLUEBOOK = <<~RUBY.freeze
    Hecks.bluebook "Bad" do
      aggregate "Thing" do
        attribute :name, String
      end
    end
  RUBY

  # Yields a scratch directory holding the malformed bluebook.
  def with_malformed_bluebook
    Dir.mktmpdir do |dir|
      File.write(File.join(dir, "bad.bluebook"), MALFORMED_BLUEBOOK)
      yield dir
    end
  end

  # The status the check exits with, or nil when it returns without exiting.
  def exit_status_of(dir)
    described_class.call([dir], program: "hecks model_check")
    nil
  rescue SystemExit => e
    e.status
  end

  it "reports the refusal on stderr and exits 1", :aggregate_failures do
    with_malformed_bluebook do |dir|
      status = nil
      expect { status = exit_status_of(dir) }.to output(/hecks model_check: Bad is not a well-formed bluebook/).to_stderr
      expect(status).to eq(1)
    end
  end

  # A well-formed bluebook beside a hecksagon whose wiring raises a NoMethodError as it loads.
  def with_unloadable_wiring
    Dir.mktmpdir do |dir|
      FileUtils.cp(File.expand_path("../examples/roster/bluebook/roster.bluebook", __dir__), dir)
      File.write(File.join(dir, "roster.hecksagon"), "Hecks.hecksagon \"Roster\" do\n  Roster.port \"Clock\" do\n  end\nend\n")
      yield dir
    end
  end

  it "refuses a domain whose files raise as they load, naming the error, and exits 1", :aggregate_failures do
    with_unloadable_wiring do |dir|
      status = nil
      expect { status = exit_status_of(dir) }.to output(/could not be loaded \(NoMethodError\)/).to_stderr
      expect(status).to eq(1)
    end
  end
end
