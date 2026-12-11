require_relative "../../../../ports/persistence/plugins/era/held_revision"

module Hecks
  module Adapters
    class PostgresEra
      module LineageManager
        # What a held era is. It is not Postgres's: every era store shares `Runtime::HeldRevision`,
        # and LineageManager extends it, so each method is called on LineageManager.
        HeldRevision = Runtime::HeldRevision
      end
    end
  end
end
