require "hecks/behaviors"
require "hecks/behaviors/expectations"

# `expect emits_including: [...]` passes when the listed events appear among those the tested
# dispatch emitted, in that order, with any others allowed before, between or after them.
# `emits:` stays the exact, ordered list.
RSpec.describe "expect emits_including:" do
  let(:expectations) { Hecks::Behaviors::Expectations }
  let(:root) { File.join(InMemoryDomain::ROOT, "examples/pizzas/bluebook") }
  let(:memory_hecksagon) { File.join(InMemoryDomain::ROOT, "examples/pizzas/pizzas_behaviors.hecksagon") }
  let(:suite) { Hecks::Behaviors::BehaviorsSuite.new(loads: [File.join(root, "pizzas.bluebook"), memory_hecksagon]) }

  def emitted(*names)
    Struct.new(:events).new(names.map { |name| Struct.new(:name).new(name) })
  end

  def margherita
    { name: { value: "Margherita" }, pizza: { price_cents: { cents: 900 }, size: { value: "small" } } }
  end

  def test_case(expect, kind: :command)
    Hecks::Behaviors::TestCase.new(description: "t", tests_command: "CreatePizza", on_aggregate: "Order",
                                   kind: kind, setups: [], expect: expect,
                                   input: margherita)
  end

  it "passes when the listed events appear in order among others" do
    test = test_case({ emits_including: %w[A C] })
    expect(expectations.unexpected_emits_including(test, emitted("A", "B", "C", "D"), 0)).to be_nil
  end

  it "fails naming what was emitted when a listed event is missing", :aggregate_failures do
    result = expectations.unexpected_emits_including(test_case({ emits_including: %w[A E] }), emitted("A", "B"), 0)
    expect(result.status).to eq(:fail)
    expect(result.message).to include('emits_including: ["A", "E"]', '["A", "B"]')
  end

  it "fails when the listed events appear out of order" do
    result = expectations.unexpected_emits_including(test_case({ emits_including: %w[C A] }), emitted("A", "C"), 0)
    expect(result.status).to eq(:fail)
  end

  it "looks only at events emitted after the dispatch began" do
    result = expectations.unexpected_emits_including(test_case({ emits_including: %w[A] }), emitted("A", "B"), 1)
    expect(result.status).to eq(:fail)
  end

  it "runs a real dispatch: PizzaCreated is among what CreatePizza emits" do
    expect(expectations.run_one(test_case({ emits_including: ["PizzaCreated"] }), suite).status).to eq(:pass)
  end

  it "runs a real dispatch: an event CreatePizza never emits fails it" do
    expect(expectations.run_one(test_case({ emits_including: ["PizzaPurchased"] }), suite).status).to eq(:fail)
  end

  it "is a special key, not a field name" do
    expect(Hecks::Behaviors::Expectations::SPECIAL_KEYS).to include(:emits_including)
  end

  it "is refused on a query, which never emits" do
    path = File.expand_path("fixtures/emits_including_on_query.behaviors", __dir__)
    expect(Hecks::Behaviors.run(path).parse_error).to include("emits_including:` only applies to commands")
  end
end
