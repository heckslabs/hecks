# frozen_string_literal: true

require "spec_helper"

# A sprint is a goal over a range of days and the work items scheduled into it, from any epic, under
# its own key; a day is a key too. An item sits in at most one open sprint; closing a sprint, or
# scheduling into a closed one, frees the item.
RSpec.describe "the Tickets Sprint" do
  let(:hecks) { boot_hecks_in_memory }

  def cli(*argv)
    Hecks::Adapters::Driving::CliRunner.call(runtime: hecks, program: "hecks", argv: ["tickets", *argv]).first
  end

  def sprint(day, goal = "Goal of #{day}", starts: day, ends: day)
    cli("sprint.open!", "sprint.value=#{day}", "goal.value=#{goal}", "starts.value=#{starts}", "ends.value=#{ends}")
  end

  def item(key, epic: nil)
    cli("work.plan!", "work.value=#{key}", "title.value=Item #{key}")
    return unless epic

    cli("epic.open!", "epic.value=#{epic}", "title.value=Epic #{epic}", "outcome.value=Done")
    cli("work.assign!", "to=#{key}", "epic=#{epic}")
  end

  def schedule(key, day) = cli("work.schedule!", "to=#{key}", "into=#{day}")

  def close(day) = cli("sprint.close!", "to=#{day}")

  def sprints(*days) = days.each { |day| sprint(day) }

  def plain(value) = value.respond_to?(:value) ? value.value : value

  def aggregate(name) = hecks.registry.bluebook("Tickets").aggregates.find { |declared| declared.hecks_name == name }

  def stored(name) = hecks.registry.repository("Tickets", aggregate(name)).all

  def sprint_of(key) = plain(stored("Work").find { |row| plain(row.work) == key }.sprint)

  def planned?(key) = plain(stored("Work").find { |row| plain(row.work) == key }.sprint_planned)

  def board
    stored("Sprint").map { |row| [plain(row.sprint), plain(row.goal), items_in(plain(row.sprint))] }
  end

  def items_in(day) = stored("Work").select { |row| plain(row.sprint) == day }.map { |row| plain(row.work) }.sort

  it "opens a sprint under its own key over a range of days" do
    sprint("2026-w49", "A week", starts: "2026-11-30", ends: "2026-12-04")
    row = stored("Sprint").first
    expect([plain(row.sprint), plain(row.starts), plain(row.ends)]).to eq(%w[2026-w49 2026-11-30 2026-12-04])
  end

  it "schedules an item into a sprint keyed by its own key" do
    sprint("2026-w49", "A week", starts: "2026-11-30", ends: "2026-12-04")
    item("a1")
    schedule("a1", "2026-w49")
    expect(sprint_of("a1")).to eq("2026-w49")
  end

  it "takes an item of epic A and one of epic B into the same upcoming sprint" do
    sprints("2026-11-23")
    item("a1", epic: "epic-a")
    item("b1", epic: "epic-b")
    %w[a1 b1].each { |key| schedule(key, "2026-11-23") }
    expect(items_in("2026-11-23")).to eq(%w[a1 b1])
  end

  it "refuses an item already in an open sprint a place in a second" do
    sprints("2026-11-23", "2026-11-24")
    item("a1")
    %w[2026-11-23 2026-11-24].each { |day| schedule("a1", day) }
    expect(sprint_of("a1")).to eq("2026-11-23")
  end

  it "lists each sprint with its goal and its items" do
    sprint("2026-11-23", "Ship sprints")
    item("a1")
    schedule("a1", "2026-11-23")
    expect(board).to eq([["2026-11-23", "Ship sprints", ["a1"]]])
  end

  it "frees the items of a closed sprint for another sprint" do
    sprints("2026-11-23", "2026-11-24")
    item("a1")
    schedule("a1", "2026-11-23").then { close("2026-11-23") }
    schedule("a1", "2026-11-24")
    expect(sprint_of("a1")).to eq("2026-11-24")
  end

  it "frees an item scheduled into a sprint already closed" do
    sprints("2026-11-23")
    close("2026-11-23")
    item("a1")
    schedule("a1", "2026-11-23")
    expect(sprint_of("a1").to_s).to eq("")
  end

  it "keeps an item planned for the sprint after the sprint closes" do
    sprints("2026-11-23")
    item("a1")
    schedule("a1", "2026-11-23")
    close("2026-11-23")
    expect([sprint_of("a1"), planned?("a1")]).to eq(["", true])
  end

  it "reads an item never scheduled as not planned for the sprint" do
    item("a1")
    expect(planned?("a1")).not_to be(true)
  end
end
