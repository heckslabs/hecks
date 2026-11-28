require "spec_helper"

# A session's "done" is not a landing: a work item whose session reported done and whose branch is
# not on main goes back to the plan carrying what is left, and the time from the report to the
# landing is kept on the item as two stamps. Each example boots its own Hecks domain.
RSpec.describe "a first session's done on a work item" do
  let(:hecks) { boot_hecks_in_memory }

  def cli_text(*argv)
    out, = Hecks::Adapters::Driving::CliRunner.call(runtime: hecks, program: "hecks", argv: ["tickets", *argv])
    out
  end

  def run_cli(*argv) = JSON.parse(cli_text(*argv))

  def started(key)
    run_cli("work.plan!", "work.value=#{key}", "title.value=Item #{key}")
    run_cli("work.start!", "to=#{key}", "claimed_by.value=session-a", "claimed_at.value=2026-11-28T09:00:00Z")
  end

  def row(key) = run_cli("work.undone").find { |work| work["work"] == key }

  def shown(key) = run_cli("work.show", "work=#{key}")

  it "stamps when the session reported done" do
    started("done/stamp")
    cli_text("work.report_done!", "to=done/stamp")

    expect(shown("done/stamp")["reported_done_at"].to_i).to be_positive
  end

  it "returns a reported-done item with no landing on main to the plan with its wrap-up" do
    started("done/unlanded")
    cli_text("work.report_done!", "to=done/unlanded")
    cli_text("work.finish!", "to=done/unlanded")

    expect(row("done/unlanded").values_at("status", "wrap_up").map(&:to_s))
      .to match([ "planned", a_string_matching(/not on main/) ])
  end

  it "leaves a started item alone when its finish is refused and no session reported done" do
    started("done/hand")
    cli_text("work.finish!", "to=done/hand")

    expect(row("done/hand")["status"]).to eq("started")
  end

  it "stamps when the item closed, after the stamp of the report" do
    started("done/closed")
    cli_text("work.report_done!", "to=done/closed")
    cli_text("work.finish!", "to=done/closed", "no_change.value=answer only")

    stamps = shown("done/closed").values_at("reported_done_at", "closed_at").map(&:to_i)
    expect(stamps.first).to be_positive
    expect(stamps.last).to be >= stamps.first
  end
end
