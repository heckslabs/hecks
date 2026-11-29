require "spec_helper"

# The rules the pipeline's coordinator was once told by hand and by memory note, now told to every
# coder by the Brief's standing sections, each with a `StandingRule` row that keeps its reason and
# evidence. Each example boots the Coder domain in Memory.
RSpec.describe "the Coder brief's coordinator rules" do
  let(:coder_root) { File.join(InMemoryDomain::ROOT, "lib/hecks/coder") }

  let(:runtime) do
    registry = Hecks::Runtime::Registry.new
    Hecks.with_registry(registry) do
      [InMemoryDomain::PERSISTENCE_PORT, InMemoryDomain::EXTRACTION_PORT, InMemoryDomain::MEMORY_ADAPTER,
       InMemoryDomain::PRISM_ADAPTER].each { |file| Kernel.load(file) }
      Kernel.load(File.join(coder_root, "coder.bluebook"))
      Kernel.load(File.join(coder_root, "coder.hecksagon"))
    end
    Hecks::Runtime::Loader.bind_runtime(Hecks::Runtime::Dispatcher.new(registry))
  end

  def brief
    runtime
    Coder::Brief.compose!(work: { value: "work/x" }, outcome: { value: "Keep main green" })
  end

  def section(name) = brief[name][:value]

  def rules
    bluebook = Hecks.describe(coder_root).registry.bluebooks.fetch("Coder")
    brief = bluebook.aggregates.find { |aggregate| aggregate.hecks_name == "Brief" }
    brief.value_objects.find { |object| object.hecks_name == "StandingRule" }.members
  end

  describe "the landing section" do
    it "tells the coder to revert first on a red main, as one new commit through the train" do
      expect(section(:landing)).to include("Revert first when CI on main is red", "one new commit through the push train",
                                           "never a force-push", "names the tip commit unambiguously")
    end

    it "puts all hands on a red, one coder per cause and never two" do
      expect(section(:landing)).to include("All hands on red", "one idle, blocked or finished pipeline coder per failing cause",
                                           "never two coders on one cause", "within the dispatch cap")
    end

    it "boards only when local main is ahead by exactly the coder's own commit" do
      expect(section(:landing)).to include("Board the push train only when local main is ahead of origin/main by exactly",
                                           "or its tree equals the last green tree", "otherwise stop and report")
    end
  end

  describe "the workflow section" do
    it "relies on events and never polls" do
      expect(section(:workflow)).to include("Act on events through Hecks commands: never poll",
                                            "never boot a domain to watch one")
    end

    it "stops, then removes, a finished session only when its commits are on origin and its worktree is gone" do
      expect(section(:workflow)).to include("Stop, then remove, a finished pipeline session only when its commits are on origin",
                                            "git merge-base --is-ancestor", "never while it is blocked or working",
                                            "only a session in the AgentRun journal is the pipeline's")
    end
  end

  describe "the restraints section" do
    it "leaves releases to the owner and refuses an automatic restore of a batch with a release commit" do
      expect(section(:restraints)).to include("A release is the owner's call", "Release-Approved-By",
                                              "refuses an automatic restore and wakes the coordinator")
    end

    it "keeps Landing.discard! owner-only" do
      expect(section(:restraints)).to include("Landing.discard! is owner-only", "reported with its tip sha, never discarded")
    end
  end

  describe "the report section" do
    it "reports done only when CI on the pushed sha is green, and kicks its own commit off first otherwise" do
      expect(section(:report)).to include("Report done only when CI on your own pushed sha is green",
                                          "kick your own commit off main first")
    end

    it "fixes the words work item and coder" do
      expect(section(:report)).to include("Say work item, never row; say coder, never builder or fixer")
    end
  end

  describe "the StandingRule rows" do
    it "name each of the nine rules once" do
      expect(rules.map { |row| row[:name] }).to contain_exactly(
        "revert-first-rollback", "all-hands-on-red", "board-only-when-exact", "report-only-on-green",
        "stop-then-remove-finished-sessions", "rely-on-events", "wording-work-item-and-coder",
        "releases-are-the-owners-call", "discard-is-owner-only"
      )
    end

    it "keep a reason and dated or named evidence on every rule" do
      expect(rules).to all(satisfy { |row| row[:reason].size > 20 && row[:evidence].size > 20 })
    end

    it "name only sections the Compose command sets" do
      expect(rules.map { |row| row[:section] }.uniq).to all(satisfy { |name| !brief[name.to_sym].nil? })
    end
  end
end
