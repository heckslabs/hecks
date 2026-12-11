require "hecks"
require "hecks/adapters/driven/heki_era"
require "tmpdir"
require "fileutils"

# A hecksagon that says `revisions true` and binds Heki boots: the revisions rule names Heki beside
# Postgres as an adapter that keeps schema revisions.
RSpec.describe "revisions on Heki" do
  def bluebook_text
    <<~RUBY
      Hecks.bluebook "Lending" do
        vision "Lend something and take it back."
        supporting

        aggregate "Loan" do
          description "A thing lent out."
          attribute :name, LoanName
          identified_by :name

          value_object "LoanName" do
            attribute :value, String, matches: :present
            invariant("a loan is named") { !value.to_s.empty? }
          end

          command "OpenLoan" do
            goal "Lend something out"
            attribute :name, LoanName
            sets :name
            emits "LoanOpened"
          end
        end
      end
    RUBY
  end

  # The domain lives in `<root>/bluebook`, and Heki keeps its files in `<root>/data`.
  def boot_in(root, adapter: "Heki")
    dir = File.join(root, "bluebook")
    FileUtils.mkdir_p(dir)
    File.write(File.join(dir, "lending.bluebook"), bluebook_text)
    File.write(File.join(dir, "lending.hecksagon"),
               "Hecks.hecksagon \"Lending\" do\n  Lending::Loan.persisted_by(\"#{adapter}\")\n  revisions true\nend\n")
    Hecks.boot(dir, install_driving: false)
  end

  it "names Heki among the adapters that keep revisions" do
    expect(Hecks::Runtime::Registry::RevisionsRule::REVISIONS_ADAPTERS).to include("Postgres", "Heki")
  end

  it "boots, and holds the domain's first era beside its data", :aggregate_failures do
    Dir.mktmpdir("heki-revisions") do |root|
      runtime = boot_in(root)

      expect(runtime.registry.hecksagon("Lending").revisions?).to be(true)
      expect(runtime.registry.resolved_eras["Lending"]).to eq(1)
      expect(Dir[File.join(root, "data", "*.eras.json")]).not_to be_empty
    end
  end

  it "still refuses Memory, naming Postgres and Heki" do
    Dir.mktmpdir("heki-revisions") do |root|
      expect { boot_in(root, adapter: "Memory") }
        .to raise_error(Hecks::Runtime::WiringError, /revisions need one of Postgres, Heki\z/)
    end
  end
end
