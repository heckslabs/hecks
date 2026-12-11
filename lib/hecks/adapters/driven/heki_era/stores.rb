require "json"
require "fileutils"

module Hecks
  module Adapters
    class HekiEra < Heki
      # One aggregate's files in a Heki directory, read and written by storage name rather than
      # through an adapter built for the aggregate's current shape: the `.heki` snapshot and its
      # `.heki.journal`. A mint reads the files as the held era shaped them and writes them as the
      # new era shapes them, and the old name differs from the new one when an edge renames the
      # aggregate.
      class Stores
        include Heki::Snapshot

        # @param dir [String] the directory holding the `.heki` files
        # @param storage_name [String] the aggregate's snake-cased storage name
        def initialize(dir, storage_name)
          @path = File.join(dir, "#{storage_name}.heki")
          @journal_path = "#{@path}.journal"
        end

        attr_reader :path, :journal_path

        # @return [Boolean] whether either file exists
        def present? = File.exist?(@path) || File.exist?(@journal_path)

        # The snapshot, as stored.
        #
        # @return [Hash{String => Hash}] the encoded state per id; `{}` when there is no snapshot
        def snapshot = read_snapshot

        # The journal's lines, parsed, in append order.
        #
        # @return [Array<Hash>] `operation`, `id`, `state` and `mirrors` of each line
        def journal
          return [] unless File.exist?(@journal_path)

          File.readlines(@journal_path, chomp: true).reject(&:empty?).map { |line| JSON.parse(line) }
        end

        # The records now: the snapshot with the journal replayed over it.
        #
        # @return [Hash{String => Hash}] the encoded state per id
        def head
          journal.each_with_object(snapshot) do |line, records|
            line.fetch("operation") == "save" ? records[line.fetch("id")] = line["state"] : records.delete(line.fetch("id"))
          end
        end

        # Replaces both files with the given records and journal lines.
        #
        # @param records [Hash{String => Hash}] the snapshot to write
        # @param lines [Array<Hash>] the journal lines to write, in order
        # @return [void]
        def replace!(records, lines)
          write(records)
          tmp = "#{@journal_path}.tmp.#{Process.pid}"
          File.write(tmp, lines.map { |line| "#{JSON.generate(line)}\n" }.join)
          File.rename(tmp, @journal_path)
        end

        # @return [Array<String>] the paths of the files that exist
        def files = [@path, @journal_path].select { |file| File.exist?(file) }

        # Removes both files.
        def remove! = files.each { |file| File.delete(file) }
      end
    end
  end
end
