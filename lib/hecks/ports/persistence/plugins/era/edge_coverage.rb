require_relative "lineage"
require_relative "era_guard"
require_relative "../../../../runtime/identity"
require_relative "../../../../runtime/registry"

module Hecks
  module Runtime
    # What a mint must prove first, whichever store it moves: the edge covers the whole shape
    # diff, and no identity path was re-keyed without a rule. Postgres's `CoverageCheck` and
    # Heki's mint both begin here.
    module EdgeCoverage
      extend self

      # Refuses a mint whose translation edge leaves any part of the shape change unexplained.
      #
      # Every vanished or retyped path in the held-to-current diff must be explained and every
      # held aggregate claimed; the refusal is RevisionGuard's own, byte for byte.
      #
      # @param registry [Runtime::Registry] where translations may claim a held aggregate
      # @param bluebook [Bluebook::Declaration] the domain as currently declared
      # @param held_bluebook [Bluebook::Declaration] the domain as the latest held era declares
      #   it
      # @param edge [Bluebook::Translation] the one edge leaving the latest held era
      # @raise [Runtime::WiringError] on an unruled identity change or an uncovered path
      def check_coverage!(registry, bluebook, held_bluebook, edge)
        bluebook.aggregates.each do |aggregate|
          check_aggregate_coverage!(bluebook, aggregate, held_bluebook, edge)
        end
        Runtime::RevisionGuard.check_vanished_aggregates!(registry, bluebook, held_bluebook)
      end

      # Refuses an identity change, an uncovered path or an unsafe addition in one aggregate.
      #
      # @param bluebook [Bluebook::Declaration] the domain as currently declared
      # @param aggregate [Bluebook::Aggregate] the aggregate as currently declared
      # @param held_bluebook [Bluebook::Declaration] the domain as the latest held era declares
      #   it
      # @param edge [Bluebook::Translation] the one edge leaving the latest held era
      # @raise [Runtime::WiringError] on an unruled identity change or an uncovered path
      def check_aggregate_coverage!(bluebook, aggregate, held_bluebook, edge)
        rules = Ports::Persistence::Lineage.from_declared(edge.for_aggregate(aggregate.name), aggregate.name)
        held_aggregate = held_bluebook.aggregate(rules&.ancestor_name || aggregate.name)
        return unless held_aggregate

        check_identity_unchanged!(bluebook, aggregate, held_aggregate, rules)
        uncovered = Runtime::RevisionGuard.uncovered_attributes(aggregate, held_aggregate, rules)
        Runtime::RevisionGuard.refuse_uncovered!(bluebook, aggregate, uncovered) unless uncovered.empty?

        unsafe = Runtime::RevisionGuard.unsafe_additions(aggregate, held_aggregate, rules)
        Runtime::RevisionGuard.refuse_unsafe_addition!(bluebook, aggregate, unsafe) unless unsafe.empty?
      end

      # Refuses a mint that changes an aggregate's identity paths without declaring a `rekey`.
      #
      # Stored ids were fixed under the prior key, so the edge must declare a `rekey` for it;
      # `rules.rekey?` is the one source of truth for that fact.
      #
      # @param bluebook [Bluebook::Declaration] the domain, named in the refusal
      # @param aggregate [Bluebook::Aggregate] the aggregate as currently declared
      # @param held_aggregate [Bluebook::Aggregate] the same aggregate in the held era
      # @param rules [Ports::Persistence::Lineage, nil] the edge's rules; nil excuses nothing
      # @raise [Runtime::WiringError] if the identity paths differ and no `rekey` is declared
      def check_identity_unchanged!(bluebook, aggregate, held_aggregate, rules)
        # Full path lists, not the single-head shortcut: it is nil for every composite identity
        # and would let two different composites compare equal.
        return if held_aggregate.identity_paths == aggregate.identity_paths
        return if rules&.rekey?

        held_identity = Runtime::Identity.reading(held_aggregate)
        current_identity = Runtime::Identity.reading(aggregate)
        raise Runtime::WiringError,
              "cannot mint an era for #{bluebook.name}::#{aggregate.name}: its identity path changed " \
              "(#{held_identity} → #{current_identity}), and that is a re-keying, not a translation — " \
              "stored ids were minted under #{held_identity}, and no rule declares rows the same " \
              "entity under a new key. Keep the identity path, declare a rekey rule, or migrate the " \
              "data explicitly"
      end
    end
  end
end
