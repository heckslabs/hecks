require_relative "../../../../ports/persistence/plugins/era/revision_resolution"
require_relative "../lineage"

module Hecks
  module Adapters
    class PostgresEra
      module LineageManager
        # The one answer to which era a bluebook's shape resolves to (`Runtime::RevisionResolution`,
        # shared with every era store), and the one thing Postgres adds: reading the eras from its
        # own database.
        module RevisionResolution
          extend Runtime::RevisionResolution

          Answer = Runtime::RevisionResolution::Answer
          Reasons = Runtime::RevisionResolution::Reasons

          module_function

          # Resolves a bluebook against the eras its own database holds, over a connection that
          # can only read: nothing is provisioned, and the session refuses any write.
          #
          # @param bluebook [Bluebook::Declaration] the bluebook as it stands
          # @param settings [Hash] the persistence settings its world declares; needs `database`
          # @param translations [Array<Object>] the translation edges the registry loaded
          # @param directory [String, nil] the domain's bluebook directory
          # @return [Answer]
          # @raise [Runtime::WiringError] if the connection is refused or a held text fails its
          #   integrity check
          def read(bluebook:, settings:, translations:, directory: nil)
            db = PostgresEra.connect_for(bluebook.name, settings, provision: false)
            db.exec("SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY")
            lineage = Lineage.new(db, bluebook.name, formerly_known_as: bluebook.formerly_known_as, reading: true)
            resolve(eras: lineage.eras, bluebook: bluebook, translations: translations, directory: directory) do
              lineage.last_ordinal
            end
          ensure
            db&.close
          end
        end
      end
    end
  end
end
