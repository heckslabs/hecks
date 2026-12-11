require_relative "../../../../ports/persistence/plugins/era/mint_decision"

module Hecks
  module Adapters
    class PostgresEra
      module LineageManager
        # The decision a mint and a rehearsal both make. It is not Postgres's: every era store
        # (Heki's ledger too) decides through `Runtime::MintDecision`, named here for the callers
        # that reach it through the lineage manager.
        MintDecision = Runtime::MintDecision
      end
    end
  end
end
