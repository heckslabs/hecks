require "json"
require "fileutils"
require_relative "../../../ports/persistence/plugins/era/lineage"
require_relative "../../../ports/persistence/plugins/era/translation/audit"
require_relative "../../../ports/persistence/plugins/era/translation/implicit_edge"
require_relative "../../../ports/persistence/plugins/era/edge_coverage"
require_relative "../../../ports/persistence/plugins/era/held_revision"

module Hecks
  module Adapters
    class HekiEra < Heki
      # Moves a directory of Heki stores to the next era through a translation edge. Each aggregate
      # the edge speaks of has its snapshot and journal translated entry by entry
      # (`Ports::Persistence::Lineage#translate`, the reference semantics every store shares), after
      # the edge's coverage and the audit's layers passed over the real records. The files as the
      # held era shaped them are kept whole under `eras/<domain>/era-<n>/`, and a mint that died
      # half way is restored from that copy before the next one begins, so a record is never
      # translated twice.
      class Mint
        # @param dir [String] the Heki directory
        # @param bluebook [Bluebook::Declaration] the current bluebook
        # @param edge [Bluebook::Translation, Translation::ImplicitEdge] the edge leaving the latest
        #   era
        # @param latest [Hash] the latest held era
        def initialize(dir:, bluebook:, edge:, latest:)
          @dir = dir
          @bluebook = bluebook
          @edge = edge
          @latest = latest
        end

        # Translates every governed store and returns once the files are in the new shape.
        #
        # @return [Array<Stores>] the stores an aggregate's rename left under their old name, for
        #   the
        #   caller to remove once the era is held
        # @raise [Runtime::WiringError] when the audit refuses the translation or a convert has no
        #   mapping
        def run!
          restore_interrupted!
          plans = @bluebook.aggregates.filter_map { |aggregate| plan_for(aggregate) }
          audit!(plans)
          archive!(plans)
          apply!(plans)
          renamed_sources(plans)
        end

        private

        def apply!(plans)
          plans.each { |plan| plan.fetch(:target).replace!(plan.fetch(:records), plan.fetch(:lines)) }
        end

        def renamed_sources(plans)
          plans.filter_map { |plan| plan.fetch(:source) unless plan.fetch(:source).path == plan.fetch(:target).path }
        end

        def archive_dir = File.join(@dir, "eras", Naming.snake(@bluebook.name), "era-#{@latest[:ordinal]}")

        # What an aggregate's stores become: nil when the edge says nothing of it, so its files
        # stay.
        def plan_for(aggregate)
          declared = @edge.for_aggregate(aggregate.name)
          rules = Ports::Persistence::Lineage.from_declared(declared, aggregate.name)
          return unless rules

          source = Stores.new(@dir, rules.ancestor_storage_name || aggregate.storage_name)
          return unless source.present?

          plan = { aggregate: aggregate, declared: declared, source: source,
                   target: Stores.new(@dir, aggregate.storage_name), before: source.head }
          plan.merge(translated(rules, source))
        end

        # The records, journal lines and head of a source store, through the edge's rules.
        def translated(rules, source)
          rekeyed = {}
          records = translated_records(rules, source.snapshot, rekeyed)
          { records: records, lines: source.journal.map { |line| translated_line(rules, line, rekeyed) },
            after: translated_head(rules, source.head) }
        end

        def translated_records(rules, records, rekeyed)
          records.to_h do |id, state|
            moved, new_state = translate(rules, id, state)
            rekeyed[id] = moved
            [moved, new_state]
          end
        end

        def translated_head(rules, records)
          records.to_h { |id, state| translate(rules, id, state) }
        end

        def translated_line(rules, line, rekeyed)
          return line.merge("id" => rekeyed.fetch(line["id"], line["id"])) unless line["operation"] == "save"

          moved, state = translate(rules, line["id"], line["state"])
          rekeyed[line["id"]] = moved
          line.merge("id" => moved, "state" => state)
        end

        # One record through the edge's rules, in the encoded form the file holds it in.
        def translate(rules, id, state)
          entry = Ports::Persistence::Entry.new(operation: "save", id: id, state: state.transform_keys(&:to_sym))
          out = rules.translate(entry)
          [out.id.to_s, JSON.parse(JSON.generate(out.state))]
        end

        def audit!(plans)
          violations = plans.flat_map do |plan|
            Translation::Audit.check(aggregate: plan[:aggregate], declared: plan[:declared],
                                     before: plan[:before], after: plan[:after]).violations
          end
          return if violations.empty?

          raise Runtime::WiringError,
                "cannot mint era #{@latest[:ordinal] + 1} of #{@bluebook.name}: the audit refused —\n  - " \
                "#{violations.join("\n  - ")}"
        end

        # Copies every store the mint rewrites, whole, to a directory built aside and renamed into
        # place, so the copy that exists is always complete.
        def archive!(plans)
          return if File.directory?(archive_dir) || plans.empty?

          aside = "#{archive_dir}.partial"
          FileUtils.rm_rf(aside)
          FileUtils.mkdir_p(aside)
          copy_into(aside, plans)
          FileUtils.mkdir_p(File.dirname(archive_dir))
          File.rename(aside, archive_dir)
        end

        def copy_into(dir, plans)
          plans.flat_map { |plan| plan[:source].files }.uniq.each { |file| FileUtils.cp(file, dir) }
        end

        # A mint that died after archiving and before holding its era left some files translated
        # and some not. The archive holds them as the latest era shaped them, so put them back.
        def restore_interrupted!
          return unless File.directory?(archive_dir)

          Dir[File.join(archive_dir, "*")].each { |file| FileUtils.cp(file, @dir) }
        end
      end
    end
  end
end
