require "spec_helper"
require "hecks/harness/run"
require_relative "support/hecks_harness_binary"

# A run survives a session whose tool runs longer than the run waits for a tell: a session mid-turn
# keeps the run alive until its own deadline, and one that says nothing past it ends the run,
# naming the session, even while the supervisor's clock ticks. The times are scaled down: a tell
# is waited for 0.4 s and a working session 1.2 s, where a real run waits 30 s and 900 s.
module HarnessSlowToolWorld
  TAPES = File.join(HecksHarnessBinary::DIR, "tests/tapes")

  # @return [Hecks::Harness::Run] a run of one session on the tape, opened
  def self.run_of(tape, tick_ms: nil)
    launch = Hecks::Harness::Launch.replay(TAPES, tapes: { "worker" => tape })
    Hecks::Harness::Run.new(launch: launch, tick_ms: tick_ms).tap { |run| run.open("worker", "You are the worker.") }
  end

  # Closes a run after a stall: the child it stalled on is stopped, which takes it a few seconds.
  def self.closed(run)
    run&.close
  rescue Hecks::Harness::Run::Stalled
    nil
  end

  def self.ended?(tells) = tells.any? { |tell| tell["tell"] == "turn_ended" }
end

RSpec.describe "A harness run and a session whose tool runs long", :io do
  include_context "with the hecks-harness binary"

  before do
    stub_const("Hecks::Harness::Run::TELL_SECONDS", 0.4)
    stub_const("Hecks::Harness::Run::WORK_SECONDS", 1.2)
  end

  it "waits for a working session's turn to end, though no tell comes in the usual time" do
    run = HarnessSlowToolWorld.run_of("slow_tool")
    expect { run.pump { |tells| HarnessSlowToolWorld.ended?(tells) } }.not_to raise_error
    run.close
  end

  it "ends the run naming a session that says nothing past its deadline" do
    run = HarnessSlowToolWorld.run_of("silent_session")
    expect { run.pump { false } }.to raise_error(Hecks::Harness::Run::Stalled, /worker/)
  ensure
    HarnessSlowToolWorld.closed(run)
  end

  it "ends the run naming the silent session though the supervisor's clock keeps ticking" do
    run = HarnessSlowToolWorld.run_of("silent_session", tick_ms: 100)
    expect { run.pump { false } }.to raise_error(Hecks::Harness::Run::Stalled, /worker/)
  ensure
    HarnessSlowToolWorld.closed(run)
  end

  it "ends the run when no session is working and no tell comes" do
    run = Hecks::Harness::Run.new(launch: ->(_) { {} })
    expect { run.pump { false } }.to raise_error(Hecks::Harness::Run::Stalled, /no tell/)
  ensure
    HarnessSlowToolWorld.closed(run)
  end
end
