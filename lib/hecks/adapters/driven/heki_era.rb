require_relative "../../ports/persistence/plugins/era"
require_relative "heki"
require_relative "../../indifferent_key"
require_relative "../../naming"
require_relative "../../runtime/errors"
require_relative "../../runtime/registry"
require_relative "heki_era/ledger"
require_relative "heki_era/stores"
require_relative "heki_era/mint"
require_relative "heki_era/gate"

module Hecks
  module Adapters
    # Heki in its revision layout: the file store a hecksagon gets with `revisions true` (ADR 0182),
    # keeping the schema lineage the way `PostgresEra` keeps it in a database. The directory holds a
    # ledger of eras beside its `.heki` files (`HekiEra::Ledger`); a boot reads which era its shape
    # is, and a shape no era holds moves the files on only through a translation edge
    # (`HekiEra::Gate`). A checkout whose era a later mint superseded reads and cannot write.
    #
    # The era logic that is not a store's own is shared with Postgres: the decision
    # (`Runtime::MintDecision`), the resolution (`Runtime::RevisionResolution`), the held shape
    # (`Runtime::HeldRevision`), the coverage (`Runtime::EdgeCoverage`) and the translation of a
    # record (`Ports::Persistence::Lineage`).
    class HekiEra < Heki
      # The class-level surface the boot gate asks of an adapter that carries eras.
      module ClassMethods
        # Resolves this boot's era, minting the next one when the shape drifted and a translation
        # edge covers it.
        #
        # @param registry [Runtime::Registry] the booting registry
        # @param bluebook [Bluebook::Declaration] the bluebook as it stands
        # @param current_text [String] its source text
        # @param settings [Hash{Symbol, String => Object}] persistence settings; `dir` and `mint_eras`
        # @param directory [String, nil] the domain's bluebook directory, unused here
        # @return [Integer] the era this boot reads
        # @raise [Runtime::WiringError] when the boot is refused
        def era_check!(registry:, bluebook:, current_text:, settings:, directory: nil) # rubocop:disable Lint/UnusedMethodArgument
          Ports::Persistence::MintDoor.check!(bluebook, settings)
          Gate.check!(registry: registry, bluebook: bluebook, current_text: current_text,
                      dir: ledger_dir(settings, registry.root), settings: settings)
        end

        # What a boot of this bluebook would resolve, read from the ledger and writing nothing.
        #
        # @return [Runtime::RevisionResolution::Answer]
        def era_status(registry:, bluebook:, settings:, directory: nil) # rubocop:disable Lint/UnusedMethodArgument
          Gate.status(registry: registry, bluebook: bluebook, dir: ledger_dir(settings, registry.root))
        end

        # @return [String] the absolute directory the settings name, `data` under the root by default
        def ledger_dir(settings, root)
          declared = (IndifferentKey.read(settings, :dir) || "data").to_s
          declared.start_with?("/") ? declared : File.join(root || Dir.pwd, declared)
        end
      end

      extend ClassMethods

      # @return [Boolean] true: this layout carries eras, so the boot gate asks it for them
      def self.lineage_capable? = true

      # @return [Integer, nil] the era this boot reads
      attr_reader :era

      # @param aggregate [Bluebook::Aggregate] the aggregate this store persists
      # @param settings [Hash] as `Heki`, plus the boot's marks: `era`, and `superseded_by` when a
      #   later era superseded it
      # @param root [String, nil] as `Heki`
      def initialize(aggregate:, settings: {}, root: nil)
        super
        @ledger = Ledger.new(File.dirname(@path), @domain)
        @era = IndifferentKey.read(settings, :era)
        @superseded_by = IndifferentKey.read(settings, :superseded_by)
      end

      # Journals an entry, unless this store's era is no longer the ledger's latest.
      #
      # @param entry [Ports::Persistence::Entry] the save or delete to journal
      # @return [Ports::Persistence::Entry] `entry`, unchanged
      # @raise [Runtime::WiringError] when a later era superseded this one
      def append(entry)
        refuse_superseded!
        super
      end

      private

      # Writers hold the ledger shared while they write, so a mint, which holds it exclusive, never
      # rewrites a store under a write; the write that waited then finds its era superseded.
      def with_lock(&block)
        super { @ledger.shared(&block) }
      end

      # Reads the ledger every write, not once at boot: another process may have minted since.
      def refuse_superseded!
        latest = @superseded_by || @ledger.latest_ordinal
        return if @era.nil? || latest <= @era

        raise Runtime::WiringError,
              "cannot write #{@aggregate.storage_name} for #{@domain}: this checkout booted era #{@era}, which " \
              "era #{latest} has superseded — its shape was replaced by a mint, and a write here would land " \
              "in files no newer shape reads. Reads still work; pull the current bluebook and reboot to write again."
      end
    end
  end
end
