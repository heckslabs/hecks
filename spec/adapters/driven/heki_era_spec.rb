require "hecks"
require "hecks/adapters/driven/heki_era"
require "json"
require "tmpdir"
require_relative "../../support/era_registry_loading"

# `revisions true` on Heki keeps the schema lineage the way Postgres does, in Heki's file store: the
# store records the era (shape digest) of its domain, a changed shape mints a new era only through a
# translation edge, writes in an old era's shape are fenced, and the held text is integrity-checked.
RSpec.describe Hecks::Adapters::HekiEra do
  include EraRegistryLoading

  around do |example|
    @dir = Dir.mktmpdir("hecks-heki-era-")
    example.run
  ensure
    FileUtils.remove_entry(@dir) if @dir
  end

  def shape(field)
    <<~BLUEBOOK
      Hecks.bluebook "Ledger" do
        aggregate "Acct" do
          identified_by :kind

          attribute :#{field}, Money
          attribute :kind, Kind

          value_object "Money" do
            attribute :cents, Integer
          end

          value_object "Kind" do
            attribute :label, String
          end
        end
      end
    BLUEBOOK
  end

  def shape_v1 = shape("cost")

  def shape_v2 = shape("amount")

  def shape_v3 = shape("total")

  def label_of(source) = Hecks::Runtime::StorageShape.mint_label(load_registry(source).bluebooks.values.first)

  def edge_v1_to_v2
    <<~RUBY
      Hecks.data_translation("Ledger", from: #{label_of(shape_v1).inspect}, to: #{label_of(shape_v2).inspect}) do
        aggregate("Acct") do
          rename :cost, to: :amount
        end
      end
    RUBY
  end

  # Boots the era check of `source`, as a boot of that checkout would.
  def boot(source, translation_source: nil, settings: {})
    registry = load_registry(source, translation_source: translation_source)
    described_class.era_check!(registry: registry, bluebook: registry.bluebooks.values.first,
                               current_text: source, settings: { dir: @dir }.merge(settings))
    registry
  end

  def adapter_for(registry)
    aggregate = registry.bluebooks.values.first.aggregate("Acct")
    settings = { dir: @dir, domain: "Ledger", era: registry.resolved_eras["Ledger"],
                 superseded_by: registry.superseded_eras["Ledger"], unminted: registry.unminted_eras.key?("Ledger") }
    described_class.new(aggregate: aggregate, settings: settings)
  end

  def acct(registry, field)
    aggregate = registry.bluebooks.values.first.aggregate("Acct")
    Hecks::Runtime::Instance.new(aggregate: aggregate, id: "main",
                                 state: { field => { "cents" => 500 }, kind: { "label" => "main" } })
  end

  def ledger_file = Dir[File.join(@dir, "*.eras.json")].first

  it "is lineage-capable, so the boot gate asks it for eras" do
    expect(described_class.lineage_capable?).to be(true)
  end

  it "is the class Heki's layout picks for a domain whose hecksagon says revisions true", :aggregate_failures do
    expect(Hecks::Adapters::Heki.layout_class(revisions: true)).to eq(described_class)
    expect(Hecks::Adapters::Heki.layout_class(revisions: false)).to eq(Hecks::Adapters::Heki)
  end

  describe "the first boot" do
    it "holds era 1 in the store, beside the data", :aggregate_failures do
      registry = boot(shape_v1)

      expect(registry.resolved_eras["Ledger"]).to eq(1)
      expect(JSON.parse(File.read(ledger_file)).fetch("eras").map { |era| era["ordinal"] }).to eq([1])
    end

    it "boots again on the same shape and stays in era 1" do
      boot(shape_v1)

      expect(boot(shape_v1).resolved_eras["Ledger"]).to eq(1)
    end
  end

  describe "a shape change" do
    before do
      registry = boot(shape_v1)
      adapter_for(registry).save(acct(registry, :cost))
    end

    it "is refused when no translation edge covers it, and the store stays in era 1", :aggregate_failures do
      expect { boot(shape_v2) }
        .to raise_error(Hecks::Runtime::WiringError, /cannot boot Ledger.*no translation edge/m)
      expect(JSON.parse(File.read(ledger_file)).fetch("eras").size).to eq(1)
    end

    it "mints era 2 through a translation edge", :aggregate_failures do
      registry = boot(shape_v2, translation_source: edge_v1_to_v2)

      expect(registry.resolved_eras["Ledger"]).to eq(2)
      expect(JSON.parse(File.read(ledger_file)).fetch("eras").map { |era| era["ordinal"] }).to eq([1, 2])
    end

    it "reads the records written in era 1 through the edge", :aggregate_failures do
      registry = boot(shape_v2, translation_source: edge_v1_to_v2)

      state = adapter_for(registry).find("main").state
      expect(state[:amount].cents).to eq(500)
      expect(state).not_to have_key(:cost)
    end

    it "refuses a mint the world forbids with mint_eras false" do
      expect { boot(shape_v2, translation_source: edge_v1_to_v2, settings: { mint_eras: false }) }
        .to raise_error(Hecks::Runtime::WiringError, /may not mint/)
    end

    it "refuses a shape the edge does not lead to" do
      expect { boot(shape_v3, translation_source: edge_v1_to_v2) }
        .to raise_error(Hecks::Runtime::WiringError, /no translation edge/)
    end
  end

  describe "the write fence" do
    it "refuses a write from a checkout still in era 1 once era 2 is minted" do
      old = boot(shape_v1)
      old_adapter = adapter_for(old)
      boot(shape_v2, translation_source: edge_v1_to_v2)

      expect { old_adapter.save(acct(old, :cost)) }
        .to raise_error(Hecks::Runtime::WiringError, /superseded/)
    end

    it "refuses a write from a checkout booted on an older era's shape, and still reads", :aggregate_failures do
      old = boot(shape_v1)
      adapter_for(old).save(acct(old, :cost))
      boot(shape_v2, translation_source: edge_v1_to_v2)

      stale = boot(shape_v1, translation_source: edge_v1_to_v2)
      expect(stale.superseded_eras["Ledger"]).to eq(2)
      expect { adapter_for(stale).save(acct(stale, :cost)) }.to raise_error(Hecks::Runtime::WiringError, /superseded/)
      expect(adapter_for(stale).count).to eq(1)
    end
  end

  describe "integrity" do
    it "refuses a boot whose held era text was edited after it was frozen" do
      boot(shape_v1)
      held = JSON.parse(File.read(ledger_file))
      held["eras"][0]["held_text"] = "#{held["eras"][0]["held_text"]}\n# edited"
      File.write(ledger_file, JSON.generate(held))

      expect { boot(shape_v1) }.to raise_error(Hecks::Runtime::WiringError, /edited after it was frozen/)
    end
  end
end
