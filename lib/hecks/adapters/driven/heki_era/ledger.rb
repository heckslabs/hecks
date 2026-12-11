require "json"
require "digest"
require "fileutils"
require_relative "../../../naming"
require_relative "../../../runtime/errors"
require_relative "../../../ports/persistence/plugins/era/era_tamper"

module Hecks
  module Adapters
    class HekiEra < Heki
      # The era ledger of one domain in one Heki directory: `<domain>.eras.json` beside the `.heki`
      # files it governs. Each era holds what a Postgres era row holds — the shape digest (`hash`,
      # its short `label`), the bluebook text frozen at the mint, that text's digest, the storage
      # shape projection, and the edge an implicit mint recorded. Eras are only ever appended, and
      # each held text is checked against its digest every time the ledger is read.
      class Ledger
        # The ledger file's name suffix, after the snake-cased domain name.
        SUFFIX = ".eras.json".freeze

        # The lock file's suffix: writers hold it shared, a mint holds it exclusive.
        LOCK_SUFFIX = ".lock".freeze

        attr_reader :path, :domain

        # @param dir [String] the directory holding the domain's `.heki` files
        # @param domain [String] the domain's declared name
        def initialize(dir, domain)
          @domain = domain.to_s
          @path = File.join(dir, "#{Naming.snake(@domain)}#{SUFFIX}")
        end

        # The held eras, oldest first, each text verified against its stored digest.
        #
        # @return [Array<Hash>] `ordinal`, `hash`, `label`, `held_text`, `held_digest`,
        #   `projection` and `edge` for each era; `[]` for a directory never held
        # @raise [Runtime::WiringError] when the ledger is unreadable or a held text was edited
        def eras
          document.fetch("eras").map { |row| verified(era_from(row)) }
        end

        # The ordinal of the latest held era, read without verifying the texts: a writer asks it
        # every write, and the boot has verified them.
        #
        # @return [Integer] the ordinal; 0 when none is held
        def latest_ordinal = document.fetch("eras").last&.fetch("ordinal") || 0

        # Holds the first era. Call only while no era is held, under `exclusive`.
        #
        # @param text [String] the bluebook source frozen into the era
        # @param hash [String] the shape digest of the bluebook
        # @param label [String] the short name of the shape
        # @param projection [Hash] the storage shape the era holds
        # @return [Integer] the ordinal held, 1
        def hold_first!(text:, hash:, label:, projection:)
          append!(ordinal: 1, text: text, hash: hash, label: label, projection: projection, edge: nil)
        end

        # Appends the next era. Call only under `exclusive`.
        #
        # @param ordinal [Integer] the era's ordinal, one past the latest held
        # @param edge [Hash, nil] the implicit edge record when the mint ran on one
        # @return [Integer] `ordinal`
        # @raise [Runtime::WiringError] when `ordinal` is not the next one
        def append!(ordinal:, **era)
          held = document.fetch("eras")
          unless ordinal == held.size + 1
            raise Runtime::WiringError, "cannot hold era #{ordinal} of #{@domain}: #{held.size} held"
          end

          text = era.fetch(:text)
          held << { "ordinal" => ordinal, "hash" => era[:hash], "label" => era[:label], "held_text" => text,
                    "held_digest" => Digest::SHA256.hexdigest(text), "projection" => era[:projection],
                    "edge" => era[:edge] }
          write!("domain" => @domain, "eras" => held)
          ordinal
        end

        # Runs the block holding the ledger exclusively: no store of the domain writes meanwhile.
        def exclusive(&) = locked(File::LOCK_EX, &)

        # Runs the block holding the ledger shared: stores write together, never during a mint.
        def shared(&) = locked(File::LOCK_SH, &)

        private

        def document
          return { "eras" => [] } unless File.exist?(@path)

          JSON.parse(File.read(@path, encoding: "UTF-8")).tap do |found|
            raise JSON::ParserError, "no eras list" unless found["eras"].is_a?(Array)
          end
        rescue JSON::ParserError => e
          raise Runtime::WiringError, "cannot boot #{@domain}: its era ledger #{@path} is unreadable (#{e.message})"
        end

        def era_from(row)
          { ordinal: row.fetch("ordinal"), hash: row["hash"], label: row["label"], held_text: row.fetch("held_text"),
            held_digest: row["held_digest"], projection: row["projection"],
            edge: row["edge"]&.transform_keys(&:to_sym) }
        end

        def verified(era)
          stored = era[:held_digest]
          if stored && stored != Digest::SHA256.hexdigest(era[:held_text])
            raise Runtime::WiringError, Runtime::RevisionTamper.refusal(domain: @domain, ordinal: era[:ordinal])
          end

          era
        end

        # Temp file, fsync, then rename, so a reader never sees a partial ledger.
        def write!(content)
          FileUtils.mkdir_p(File.dirname(@path))
          tmp = "#{@path}.tmp.#{Process.pid}.#{object_id}"
          File.open(tmp, "w") do |file|
            file.write(JSON.pretty_generate(content))
            file.flush
            file.fsync
          end
          File.rename(tmp, @path)
        end

        def locked(mode)
          FileUtils.mkdir_p(File.dirname(@path))
          File.open("#{@path}#{LOCK_SUFFIX}", File::CREAT | File::RDWR, 0o644) do |lock|
            lock.flock(mode)
            yield
          ensure
            lock.flock(File::LOCK_UN)
          end
        end
      end
    end
  end
end
