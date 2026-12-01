require_relative "lifecycle_checks"

module Hecks
  module Bluebook
    module ModelCheck
      # The checks over an aggregate's size: one that keeps collecting commands, entities and
      # states usually holds more than one consistency boundary (ADR 0137). Its lifecycle states
      # are counted with {LifecycleChecks#full_states}, so the two come together.
      module AggregateChecks
        include LifecycleChecks

        # How much an aggregate may declare before it is reported: its commands, entities and
        # lifecycle states, counted together.
        LARGE_AGGREGATE_LIMIT = 40

        # How many of the least-attached commands the message names.
        SUGGESTED_COMMANDS = 3

        # @param bluebook [Bluebook::Declaration] the assembled bluebook to check
        # @param limit [Integer] the weight an aggregate may reach before it is reported
        # @return [Array<Finding>] one :large_aggregate warning per aggregate over the limit
        def large_aggregate_findings(bluebook, limit: LARGE_AGGREGATE_LIMIT)
          bluebook.aggregates.filter_map { |aggregate| large_aggregate_finding(aggregate, limit) }
        end

        # An aggregate with no commands has nothing that changes it and no command surface for a
        # diagram to draw from. Reads are queries; a change needs a command.
        #
        # @param bluebook [Bluebook::Declaration] the assembled bluebook to check
        # @return [Array<Finding>] one :no_command_surface error per aggregate with no commands
        def no_command_surface_findings(bluebook)
          unacknowledged_commandless(bluebook).map do |aggregate|
            Finding.new(kind: :no_command_surface, severity: :error, subject: aggregate.hecks_name,
                        message: "declares no commands, so nothing changes it and no command surface can " \
                                 "be drawn — give it a command")
          end
        end

        # @return [Array<Bluebook::Aggregate>] the aggregates with no commands that do not
        #   acknowledge it
        def unacknowledged_commandless(bluebook)
          commandless = bluebook.aggregates.select { |aggregate| aggregate.commands.empty? }
          commandless.reject { |aggregate| Acknowledgements.held?(aggregate, :no_command_surface) }
        end

        # Every finding about an aggregate's size, its command surface and its blank-able results.
        #
        # @param bluebook [Bluebook::Declaration] the assembled bluebook to check
        # @return [Array<Finding>] the size and command-surface findings, in that order
        def aggregate_findings(bluebook)
          [*large_aggregate_findings(bluebook), *no_command_surface_findings(bluebook),
           *blank_result_findings(bluebook), *creates_or_acts_findings(bluebook)]
        end

        # @return [Finding, nil] the warning for an aggregate heavier than `limit`
        def large_aggregate_finding(aggregate, limit)
          weight = aggregate_weight(aggregate)
          return unless weight > limit
          return if Acknowledgements.held?(aggregate, :large_aggregate)

          Finding.new(kind: :large_aggregate, severity: :warning, subject: aggregate.hecks_name,
                      message: "declares #{weight} commands, entities and states together, past the " \
                               "limit of #{limit} — it may hold more than one consistency boundary" \
                               "#{loosest_commands_hint(aggregate)}")
        end

        # @return [Integer] the aggregate's commands, entities and states, counted together
        def aggregate_weight(aggregate)
          aggregate.commands.size + aggregate.entities.size + lifecycle_state_count(aggregate.lifecycle)
        end

        # @return [Integer] the states the lifecycle names, or zero without one
        def lifecycle_state_count(lifecycle)
          lifecycle ? full_states(lifecycle).size : 0
        end

        # The commands that set the fewest of the aggregate's own fields are the likeliest to
        # belong to another aggregate, so the message names them; of those setting as few, the
        # first declared, so the clause reads the same in every run and in the Rust check.
        #
        # @return [String] a clause naming those commands, or an empty string if none set a field
        def loosest_commands_hint(aggregate)
          setting = aggregate.commands.reject { |command| fields_set_by(command).empty? }
          loosest = setting.each_with_index.min_by(SUGGESTED_COMMANDS) { |command, at| [fields_set_by(command).size, at] }
                           .map(&:first)
          return "" if loosest.empty?

          "; the commands setting the fewest fields are #{loosest.map(&:hecks_name).join(", ")}"
        end

        # @return [Array<String>] the own fields a command sets; a delegation names none of its own
        def fields_set_by(command)
          own = command.mutations.reject { |mutation| mutation.op == :delegate }
          own.map { |mutation| mutation.target.to_s }.uniq
        end
      end
    end
  end
end
