require_relative "../../../indifferent_key"
require_relative "../../../ports/persistence/plugins/era/revision_resolution"
require_relative "../../../ports/persistence/plugins/era/storage_shape"
require_relative "../../../ports/persistence/plugins/era/edge_coverage"
require_relative "../../../ports/persistence/plugins/era/held_revision"
require_relative "../../../ports/persistence/plugins/era/translation/implicit_edge"

module Hecks
  module Adapters
    class HekiEra < Heki
      # The era gate of a Heki directory: the boot's resolution of which era its shape is, and the
      # one place that moves the files on. A shape no era holds mints the next era only through a
      # translation edge (a written one in `translations/`, or the implicit one for a move that
      # only adds); any other move is refused by name. The first boot of a directory holds era 1,
      # since the store's owner is the copy that boots it. Postgres refuses an unheld database
      # until a mint entry point holds the first era; a directory has no second party to ask.
      module Gate
        # Whether this copy may move the directory on, absent a word from its world: it may, since
        # the files are its own. A world that shares the directory sets `mint_eras false`.
        MINT_BY_DEFAULT = true

        SCAFFOLD = "write the edge in bluebook/translations/ (hecks SchemaRevision.scaffold_translation " \
                   "domain.value=… writes it), then boot again".freeze

        # One boot, carried through the resolution so each step is handed what it needs.
        Boot = Struct.new(:ledger, :registry, :bluebook, :text, :dir, :settings, :translations)

        module_function

        # Resolves this boot's era and records it on the registry, minting the next one when an
        # edge covers the drift.
        #
        # @param registry [Runtime::Registry] the booting registry, holding the loaded translations
        # @param bluebook [Bluebook::Declaration] the bluebook as it stands
        # @param current_text [String] its source text, frozen into an era a mint holds
        # @param dir [String] the absolute Heki directory
        # @param settings [Hash] the persistence settings; `mint_eras` is read
        # @return [Integer] the era this boot reads
        # @raise [Runtime::WiringError] when the shape changed and no edge covers it, the world
        #   forbids
        #   the mint, a held text was edited, or the audit refuses the records
        def check!(registry:, bluebook:, current_text:, dir:, settings:)
          ledger = Ledger.new(dir, bluebook.name)
          boot = Boot.new(ledger, registry, bluebook, current_text, dir, settings, registry.translations)
          ledger.exclusive do
            held = ledger.eras
            ordinal = held.empty? ? hold_first!(ledger, bluebook, current_text) : resolve!(boot, held)
            record(registry, bluebook, ledger, ordinal)
          end
        end

        # What a boot of this bluebook would resolve, read from the ledger and writing nothing.
        #
        # @return [Runtime::RevisionResolution::Answer]
        def status(registry:, bluebook:, dir:)
          Runtime::RevisionResolution.resolve(
            eras: Ledger.new(dir, bluebook.name).eras, bluebook: bluebook, translations: registry.translations,
            directory: dir
          ) { 0 }
        end

        def hold_first!(ledger, bluebook, text)
          hash = Runtime::StorageShape.mint_hash(bluebook)
          ledger.hold_first!(text: text, hash: hash, label: hash[0, Runtime::StorageShape::LABEL_LENGTH],
                             projection: Runtime::StorageShape.project(bluebook))
        end

        # The era an existing ledger gives this shape: the one that holds it, else the one a mint
        # makes. A superseded shape reads its own era and the registry notes the era above it.
        def resolve!(boot, held)
          answer = Runtime::RevisionResolution.resolve(eras: held, bluebook: boot.bluebook,
                                                       translations: boot.translations,
                                                       directory: boot.dir) { 0 }
          return answer.ordinal if answer.matched?

          refuse_uncovered!(boot.bluebook, answer) unless answer.status == "behind"
          refuse_unpermitted!(boot.bluebook, answer) unless permitted?(boot.settings)
          mint!(boot, answer)
        end

        def mint!(boot, answer)
          latest = answer.latest
          verdict = answer.verdict
          edge = verdict.edge
          bluebook = boot.bluebook
          Runtime::EdgeCoverage.check_coverage!(boot.registry, bluebook, Runtime::HeldRevision.held_bluebook(latest), edge)
          old_stores = Mint.new(dir: boot.dir, bluebook: bluebook, edge: edge, latest: latest).run!
          ordinal = append_era!(boot, latest[:ordinal] + 1, edge)
          old_stores.each(&:remove!)
          ordinal
        end

        def append_era!(boot, ordinal, edge)
          hash = Runtime::StorageShape.mint_hash(boot.bluebook)
          boot.ledger.append!(
            ordinal: ordinal, text: boot.text, hash: hash, label: hash[0, Runtime::StorageShape::LABEL_LENGTH],
            projection: Runtime::StorageShape.project(boot.bluebook),
            edge: edge.is_a?(Translation::ImplicitEdge) ? Translation::ImplicitEdge::RECORD : nil
          )
        end

        def record(registry, bluebook, ledger, ordinal)
          registry.resolved_eras[bluebook.name] = ordinal
          latest = ledger.latest_ordinal
          registry.superseded_eras[bluebook.name] = latest if latest > ordinal
          ordinal
        end

        def permitted?(settings)
          given = IndifferentKey.read(settings, :mint_eras)
          given.nil? ? MINT_BY_DEFAULT : [true, "true"].include?(given)
        end

        def refuse_uncovered!(bluebook, answer)
          latest = answer.latest
          verdict = answer.verdict
          why = verdict&.verdict == "refused" ? "#{verdict.edges.size} translation edges lead it, keep one" : nil
          raise Runtime::WiringError,
                "cannot boot #{bluebook.name}: the shape changed (era #{latest[:ordinal] + 1}) and no translation " \
                "edge covers it from era #{latest[:ordinal]} (#{answer.held_label}) to #{answer.current_label} — " \
                "#{why || SCAFFOLD}"
        end

        def refuse_unpermitted!(bluebook, answer)
          raise Runtime::WiringError,
                "cannot boot #{bluebook.name}: a translation edge covers the move from era #{answer.ordinal} " \
                "(#{answer.held_label}) to #{answer.current_label}, but this copy may not mint: it would migrate " \
                "files other checkouts read. Mint from the copy that owns them, by leaving `mint_eras` unset or true " \
                "in the persisted_by block of its world"
        end
      end
    end
  end
end
