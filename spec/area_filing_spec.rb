# frozen_string_literal: true

require "spec_helper"
require "tmpdir"
require "fileutils"
require "hecks/hecks/adapters/area_filing"

# A planned work item's area is refused at filing when it names nothing, is a protected path the
# Tickets world lists, or is empty where the world requires one; the refusal names the nearest
# takeable area.
RSpec.describe Hecks::Adapters::AreaFiling do
  let(:root) { Dir.mktmpdir.tap { |dir| FileUtils.mkdir_p(File.join(dir, "lib/hecks/agents")) } }
  let(:declared) { { checked: true, required: true, protected: ["lib/hecks/agents/", ".claude/"] } }
  let(:world) { instance_double(Hecks::Bluebook::World, for_verb: declared) }
  let(:registry) { instance_double(Hecks::Runtime::Registry, world: world) }

  after { FileUtils.remove_entry(root) }

  def refusal(*words) = described_class.refusal("w1", words, registry: registry, root: root)

  it "takes an area that names a directory and is not protected" do
    expect(refusal("lib/hecks")).to be_nil
  end

  it "refuses a protected area, naming the nearest takeable one" do
    expect(refusal("lib/hecks/agents")).to eq(
      "w1 has the protected path lib/hecks/agents in its area: left for the owner; nearest takeable area: lib/hecks"
    )
  end

  it "refuses an area that names nothing, naming the nearest takeable one" do
    expect(refusal("lib/nope/x")).to end_with("nearest takeable area: lib")
  end

  it "refuses an empty area where the world requires one" do
    expect(refusal).to eq("w1 has no area: name a directory in the landing repo")
  end

  it "takes an empty area where the world does not require one" do
    declared.delete(:required)
    expect(refusal).to be_nil
  end
end
