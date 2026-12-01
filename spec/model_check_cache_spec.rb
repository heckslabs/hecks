require "spec_helper"
require "hecks"
require "hecks/tools/model_check"
require "hecks/tools/model_check/cache"
require "hecks/hecks/adapters/console_capture"
require "tmpdir"

# A model check of an unchanged domain answers its kept outcome; any change to a file it reads
# runs the check again.
RSpec.describe Hecks::Tools::ModelCheck::Cache do
  let(:outcome) { Hecks::Adapters::ConsoleCapture::Outcome.new("── probe\n", 0) }

  # Yields a checkout root and a domain folder inside it holding one bluebook.
  def with_domain
    Dir.mktmpdir do |root|
      domain = File.join(root, "probe")
      Dir.mkdir(domain)
      File.write(File.join(domain, "probe.bluebook"), "Hecks.bluebook \"Probe\" do\nend\n")
      yield root, domain
    end
  end

  # How many times the block ran across two fetches, with `between` run after the first.
  def runs_of(root, domain, between = -> {})
    runs = 0
    described_class.fetch([domain], root: root) { (runs += 1) && outcome }
    between.call
    described_class.fetch([domain], root: root) { (runs += 1) && outcome }
    runs
  end

  it "answers an unchanged domain from the cache" do
    with_domain { |root, domain| expect(runs_of(root, domain)).to eq(1) }
  end

  it "runs the check again when a file it reads changes" do
    with_domain do |root, domain|
      change = -> { File.write(File.join(domain, "probe.bluebook"), "Hecks.bluebook \"Probe\" do\n  vision \"x\"\nend\n") }
      expect(runs_of(root, domain, change)).to eq(2)
    end
  end

  it "keeps the status and text of the outcome", :aggregate_failures do
    with_domain do |root, domain|
      described_class.fetch([domain], root: root) { outcome }
      kept = described_class.fetch([domain], root: root) { raise "not run" }
      expect(kept).to include(output: "── probe\n", status: 0, cached: true)
    end
  end

  it "keeps nothing for the corpus sweep, which names no domain" do
    runs = 0
    2.times { described_class.fetch(["--strict"], root: Dir.tmpdir) { (runs += 1) && outcome } }
    expect(runs).to eq(2)
  end
end
