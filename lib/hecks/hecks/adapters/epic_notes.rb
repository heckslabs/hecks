# frozen_string_literal: true

require_relative "started_work"
require_relative "console_capture"

module Hecks
  module Adapters
    # The `EpicNotes` port's adapter for `Tickets::Epic`: the outcome of an epic with a dated note
    # after it (the epic counterpart of `WorkNotes`). It joins text, which a bluebook rule cannot,
    # and reads the epic's current outcome from the booted registry. It writes nothing: setting the
    # outcome is the bluebook's.
    class EpicNotes
      # @param registry [Runtime::Registry, nil] the booted registry whose epics are read
      # @return [Object, nil] the Tickets bluebook's Epic aggregate, nil when it is not loaded
      def self.epic_aggregate(registry)
        bluebook = registry&.bluebook("Tickets")
        bluebook&.aggregates&.find { |candidate| candidate.hecks_name == "Epic" }
      end

      # @param registry [Runtime::Registry, nil] the booted registry whose epics are read
      # @param aggregate [Object, nil] unused
      def initialize(registry: nil, aggregate: nil)
        @registry = registry
      end

      # @param held [Hash] the Epic `epic`, the `note` and the `dated` day
      # @return [Hash{Symbol => Hash}] `outcome:` the epic's outcome, a blank line, then `on: note`
      # @raise [ConsoleCapture::Failure] naming the epic when it is not recorded
      def compose_epic_note(**held)
        key = plain(held[:epic]).to_s
        record = record_of(key)
        raise ConsoleCapture::Failure, "no epic is named #{key}" unless record

        line = "#{plain(held[:dated])}: #{plain(held[:note])}"
        { outcome: { value: [StartedWork.value(record, :outcome).to_s, line].reject(&:empty?).join("\n\n") } }
      end

      private

      def record_of(key)
        aggregate = self.class.epic_aggregate(@registry)
        return unless aggregate

        @registry.repository("Tickets", aggregate).all.find { |epic| StartedWork.value(epic, :epic).to_s == key }
      end

      def plain(argument) = argument.is_a?(Hash) ? argument[:value] : argument
    end
  end
end
