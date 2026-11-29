require "spec_helper"
require_relative "support/new_work_started"

# A yield returns a started Work item to the plan, and the plan keeps the area the item was scoped
# to: a rescoped item that is started and yielded is offered again with the same area, so no one
# has to rescope it by hand. Each example boots its own Hecks domain.
RSpec.describe "A yield keeps the item's area" do
  include_context "with new work started"

  AREA = "lib/hecks/agents/agents.bluebook".freeze

  def hecks = @hecks ||= boot_hecks_in_memory

  def cli_text(*argv)
    out, = Hecks::Adapters::Driving::CliRunner.call(runtime: hecks, program: "hecks", argv: ["tickets", *argv])
    out
  end

  def row(key = "w/y") = JSON.parse(cli_text("work.undone")).find { |found| found["work"] == key }

  def rescoped_item
    cli_text("work.plan!", "work.value=w/y", "title.value=Scoped", "detail.value=d", "step.value=2", "area=lib/hecks")
    cli_text("work.rescope!", "to=w/y", "area=#{AREA}")
  end

  def item_area = row["area"].first

  def start_it
    cli_text("work.start!", "to=w/y", "claimed_by.value=session-a", "claimed_at.value=2026-11-03T09:00:00Z",
             "area.value=#{item_area}")
  end

  it "keeps a rescoped item's area through a start" do
    rescoped_item
    start_it

    expect(row["area"].to_s).to include(AREA)
  end

  it "keeps a rescoped item's area through a yield and a restart", :aggregate_failures do
    rescoped_item
    start_it
    cli_text("work.yield!", "to=w/y", "reason.value=area taken")

    expect(row).to include("status" => "planned")
    expect(row["area"].to_s).to include(AREA)
  end
end
