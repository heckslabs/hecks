# frozen_string_literal: true

require "spec_helper"
require_relative "support/registry_double"
require "hecks/hecks/adapters/epic_notes"

# The EpicNotes port's adapter against a stubbed Epic repository: the outcome with a dated note
# after it.
RSpec.describe Hecks::Adapters::EpicNotes do
  include RegistryDouble

  def composed(outcome, key = "e1")
    registry = registry_double
    allow(registry).to receive(:repository).and_return(Struct.new(:all).new([{ epic: "e1", outcome: outcome }]))
    allow(Hecks::Adapters::EpicNotes).to receive(:epic_aggregate).and_return(Object.new)
    described_class.new(registry: registry)
                   .compose_epic_note(epic: { value: key }, note: { value: "waits" }, dated: { value: "2026-11-30" })
  end

  it "puts the dated note after the outcome, a blank line between" do
    expect(composed("why")).to eq(outcome: { value: "why\n\n2026-11-30: waits" })
  end

  it "refuses by name an epic that is not recorded" do
    expect { composed("why", "nope") }.to raise_error(Hecks::Adapters::ConsoleCapture::Failure, /no epic is named nope/)
  end
end
