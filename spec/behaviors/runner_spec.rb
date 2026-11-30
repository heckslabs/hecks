require "hecks/behaviors"

RSpec.describe Hecks::Behaviors do
  def fixture(name) = File.join(File.expand_path("fixtures", __dir__), name)

  describe "parse errors" do
    it "names the fix for a missing vision" do
      result = described_class.run(fixture("no_vision.behaviors"))
      expect(result.parse_error).to include("no `vision")
    end

    it "names the fix for a missing loads" do
      result = described_class.run(fixture("no_loads.behaviors"))
      expect(result.parse_error).to include("no `loads")
    end

    it "reports a file that loads without ever calling Hecks.behaviors" do
      result = described_class.run(fixture("no_op.behaviors"))
      expect(result.parse_error).to eq("file loaded but called no Hecks.behaviors")
    end

    it "refuses Hecks.behaviors called outside the runner" do
      expect { Hecks.behaviors("Direct") { vision "x" } }.to raise_error(Hecks::Behaviors::LoadOutsideRunner)
    end
  end

  # Each of these would pass vacuously without a build-time guard: each runner
  # (run_command/run_query) reads only a subset of the `expect` keys.
  describe "expect validation closes the silent-pass paths" do
    it "refuses a test with no expect at all" do
      result = described_class.run(fixture("no_expect.behaviors"))
      expect(result.parse_error).to include("has no `expect`")
    end

    it "refuses count: on a command" do
      result = described_class.run(fixture("count_on_command.behaviors"))
      expect(result.parse_error).to include("count:` only applies to queries")
    end

    it "refuses emits: on a query" do
      result = described_class.run(fixture("emits_on_query.behaviors"))
      expect(result.parse_error).to include("emits:` only applies to commands")
    end
  end

  describe "persistence isolation" do
    it "refuses a suite whose loads resolves to a non-Memory binding", :aggregate_failures do
      result = described_class.run(fixture("sqlite_binding.behaviors"))
      expect(result.parse_error).to be_nil # the DSL itself is well-formed
      expect(result.runs.first.status).to eq(:error)
      expect(result.runs.first.message).to include("SqlitePersistence")
      expect(result.runs.first.message).to include("Memory")
    end
  end

  describe "a sweep that never confuses a stale suite for a fresh one" do
    it "does not let a no-op file after a real one reuse the prior suite", :aggregate_failures do
      real  = described_class.run(fixture("pizzas_edge_cases.behaviors"))
      no_op = described_class.run(fixture("no_op.behaviors"))

      expect(real.parse_error).to be_nil
      expect(no_op.parse_error).to eq("file loaded but called no Hecks.behaviors")
    end
  end

  describe "one test, start to finish" do
    let(:runs) do
      described_class.run(fixture("pizzas_edge_cases.behaviors")).runs.to_h { |r| [r.description, r] }
    end

    it "reports a setup refusal as an error, never a fail or a pass", :aggregate_failures do
      run = runs.fetch("a setup refusal is an error, never a fail or a pass")
      expect(run.status).to eq(:error)
      expect(run.message).to include('setup "CreatePizza" refused')
    end

    it "sees a policy cascade in emits:, in order" do
      run = runs.fetch("emits sees a policy cascade through a port operation, in order")
      expect(run.status).to eq(:pass)
    end

    it "fails an unknown expect field, naming the five valid keys", :aggregate_failures do
      run = runs.fetch("an unknown expect field fails, naming the five valid keys")
      expect(run.status).to eq(:fail)
      expect(run.message).to include("ok:, refused:, emits:, emits_including:, count:")
    end

    it "accepts both the bare and the wrapped value-object spelling" do
      run = runs.fetch("a field expectation accepts both the bare and the wrapped value-object spelling")
      expect(run.status).to eq(:pass)
    end
  end

  # Pins the `to:` collision: MovePiece's destination fact shares its name with
  # Dispatcher#dispatch's routing envelope, so the runner must keep the two apart.
  describe "a domain whose own command fact is named `to`" do
    let(:result) { described_class.run(fixture("board_moves.behaviors")) }

    it "runs every test through the envelope — setups and the tested dispatch alike", :aggregate_failures do
      expect(result.parse_error).to be_nil
      statuses = result.runs.to_h { |r| [r.description, [r.status, r.message]] }
      expect(statuses.values.map(&:first)).to all(eq(:pass)), statuses.inspect
    end
  end

  describe ".run_all" do
    it "sweeps every .behaviors file under a directory and reports how many it found", :aggregate_failures do
      sweep = described_class.run_all(File.expand_path("fixtures", __dir__))

      expect(sweep.files_swept).to eq(10)
      expect(sweep.summary[:parse_errors]).to eq(7) # no_vision, no_loads, no_op,
      # no_expect, count_on_command, emits_on_query, emits_including_on_query
    end
  end
end
