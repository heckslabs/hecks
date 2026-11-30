# frozen_string_literal: true

require "spec_helper"
require "tmpdir"
require "hecks/tools/gate"

RSpec.describe Hecks::Tools::Gate, ".run_one with a check's needs" do
  let(:check) { { "id" => "styled", "run" => ["sh", "-c", "exit 1"], "needs" => ".rubocop.yml" } }

  it "skips, and says so, a check whose needs the checked repository does not have" do
    Dir.mktmpdir do |root|
      output, passed = described_class.run_one(check, {}, root)
      expect([passed, output]).to eq([true, "skipped: #{root} has no .rubocop.yml, so styled does not apply here"])
    end
  end

  it "runs the check when the repository has what it needs" do
    Dir.mktmpdir do |root|
      File.write(File.join(root, ".rubocop.yml"), "")
      expect(described_class.run_one(check, {}, root).last).to be(false)
    end
  end

  it "runs a check that needs nothing" do
    Dir.mktmpdir do |root|
      expect(described_class.run_one(check.merge("needs" => ""), {}, root).last).to be(false)
    end
  end

  it "reads each check's needs from the vocabulary" do
    checks = Hecks::Vocabulary.rows("GateCheck").to_h { |row| [row["name"], described_class.check(row)] }
    expect(checks.fetch("rubocop")["needs"]).to eq(".rubocop.yml")
  end
end
