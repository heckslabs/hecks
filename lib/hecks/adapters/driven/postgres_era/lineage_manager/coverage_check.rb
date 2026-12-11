require_relative "../../../../ports/persistence/plugins/era/edge_coverage"
require_relative "../../../../ports/persistence/plugins/era/translation/audit"

module Hecks
  module Adapters
    class PostgresEra
      module LineageManager
        # What a mint must prove first: the edge covers the whole diff, no identity path was
        # re-keyed, and the audit's first two layers pass over the compiled chain.
        module CoverageCheck
          include Runtime::EdgeCoverage

          # Previews each aggregate's translated head through the pending chain and audits it.
          # Runs before anything is minted, so a refusal leaves no half-born era.
          #
          # @param bluebook [Bluebook::Declaration] the domain as currently declared
          # @param lineage [Adapters::PostgresEra::Lineage] the domain's lineage, on an open db
          # @param chain [Array<Hash>] the full edge chain ending in `edge`, per `edge_chain`
          # @param ordinal [Integer] the ordinal of the era about to be minted
          # @param edge [Bluebook::Translation] the pending edge
          # @raise [Runtime::WiringError] if a preview query fails or the audit reports a violation
          # @raise [PG::Error] if Postgres refuses the "before" query
          def audit!(bluebook, lineage, chain, ordinal, edge)
            violations = bluebook.aggregates.flat_map do |aggregate|
              after = translated_after(bluebook, lineage, aggregate, ordinal, chain)
              before = translated_before(lineage, aggregate, ordinal, chain)
              verdict = Translation::Audit.check(aggregate: aggregate, declared: edge.for_aggregate(aggregate.name),
                                                 before: before, after: after)
              verdict.violations
            end
            return if violations.empty?

            raise Runtime::WiringError,
                  "cannot mint era #{ordinal} of #{bluebook.name}: the audit refused —\n  - #{violations.join("\n  - ")}"
          end

          private

          # The aggregate's head translated through the whole chain, as the mint would write it.
          def translated_after(bluebook, lineage, aggregate, ordinal, chain)
            lineage.translated_latest(aggregate, ordinal, chain)
          rescue PG::Error => e
            raise Runtime::WiringError, "cannot mint era #{ordinal} of #{bluebook.name}: #{e.message.strip}"
          end

          # The aggregate's head as the chain's last step receives it.
          def translated_before(lineage, aggregate, ordinal, chain)
            split = lineage.split_latest(aggregate, chain)
            return split if split
            return lineage.ancestor_latest(aggregate, ordinal, chain) unless chain.size > 1

            lineage.received_latest(aggregate, ordinal, chain)
          end
        end
      end
    end
  end
end
