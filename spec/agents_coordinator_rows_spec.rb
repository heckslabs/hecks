require "spec_helper"
require "hecks/agents/adapters/routing_guard"

# The orchestrator is the pipeline's coordinator. Its Role rows carry what the coordinator may issue
# (recording a lesson, the ancestry check behind removing a session) and name, for each owner-only
# command, whose decision it is. Nothing here touches a live ledger or tap.
RSpec.describe "the coordinator rows of the orchestrator role" do
  let(:root)  { InMemoryDomain::ROOT }
  let(:guard) { Hecks::Adapters::RoutingGuard.new }

  def verdict(command) = guard.guard(role: { value: "orchestrator" }, command: { value: command })

  def refusal(command)
    verdict(command)
  rescue Hecks::Adapters::RoutingGuard::Refused => e
    e.message
  end

  def rows(table)
    bluebook = Hecks.describe(File.join(root, "lib/hecks/agents")).registry.bluebooks.fetch("Agents")
    role = bluebook.aggregates.find { |aggregate| aggregate.hecks_name == "Role" }
    role.value_objects.find { |object| object.hecks_name == table }.members
  end

  def standing = rows("RoleRule").map { |row| row[:rule] }.find { |rule| rule.include?("pipeline's coordinator") }

  describe "what the coordinator may issue" do
    it "records a lesson and a sighting of a red cause" do
      expect([verdict("exe/hecks tickets Lesson.record! kind.value=x"), verdict("exe/hecks tickets Lesson.sighted! to=x")])
        .to all(eq(text: "allowed"))
    end

    it "checks a finished session's commits are on origin before removing it" do
      expect(verdict("git merge-base --is-ancestor abc123 origin/main")).to eq(text: "allowed")
    end

    it "is not pinned twice: the orchestrator row alone pins the coordinating session" do
      expect(rows("PinnedRole").map { |row| row[:role] }).to eq(["orchestrator"])
    end
  end

  describe "what the coordinator may never issue" do
    it "refuses Landing.discard! as the owner's alone" do
      expect(refusal("exe/hecks Landing.discard! reason.value=x --confirm"))
        .to include("Landing.discard! is the owner's alone", "never discarded by a role")
    end

    it "refuses Landing.land!: a coder lands, the coordinator boards" do
      expect(refusal("exe/hecks landing.land! --confirm")).to include("a coder lands its own branch", "SendTrain.board!")
    end

    it "refuses a release through the launcher as the owner's call" do
      expect(refusal("exe/hecks PublishingRun.publish! --confirm"))
        .to include("a release is the owner's call", "Release-Approved-By")
    end

    it "refuses a release through gh with the same words, not the bare gh hint" do
      expect(refusal("gh release create v1.0.0")).to include("a release is the owner's call")
    end

    it "refuses HECKS_OWNER_PUSH as the owner's override" do
      expect(refusal("HECKS_OWNER_PUSH=hotfix git push origin main"))
        .to include("the owner's one-off override", "SendTrain.board!")
    end

    it "still names the nearest verb for a refused verb of an aggregate with no owner-only hint" do
      expect(refusal("exe/hecks AgentRun.dispatch! run.value=x")).to include("use AgentRun.")
    end
  end

  describe "the coordinator's standing as data" do
    it "is a RoleRule row of the orchestrator" do
      expect(standing).not_to be_nil
    end

    it "names the exceptions that wake it" do
      expect(standing).to include("an exception wakes you, never routine", "restore or landing refused with a named reason",
                                  "no matching lesson", "release commit in a batch", "stalled session",
                                  "returns within an hour of green", "message held for approval")
    end

    it "hands the routine of a red main to the Triage domain's policies" do
      expect(standing).to include("the Triage domain's policies, not yours")
    end

    it "carries the red-main rules" do
      expect(standing).to include("Revert first", "All hands on red", "Board only when local main is ahead",
                                  "Report only when CI on your own pushed sha is green", "Stop, then remove",
                                  "never poll", "Say work item, never row", "Landing.discard! is owner-only")
    end
  end
end
