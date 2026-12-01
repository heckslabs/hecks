require "digest"
require "fileutils"
require "json"
require "tmpdir"

module Hecks
  module Tools
    module ModelCheck
      # The outcomes of earlier model checks, kept by what they read. A check of named domains is
      # keyed by the text of every declaration file under each domain (and the `vendor/` beside
      # it, which `attaches ... from: :vendor` reads), the words it was run with, and the version
      # of the checker: every declaration and Ruby file of the gem, and the Rust features table
      # the Rust-target check reads. An unchanged domain answers its kept outcome at once; any
      # change to what it reads makes a new key.
      module Cache
        # The files a check reads, by extension: everything else in a domain folder (data, specs,
        # adapters' Ruby) leaves its verdict as it was.
        DECLARATIONS = %w[bluebook hecksagon world contextmap adapter port].freeze

        # The checker's own files, by extension, under the gem's `lib/hecks`.
        CHECKER = "**/*.{rb,bluebook,hecksagon,world,contextmap,adapter,port}".freeze

        # A local overlay names where this checkout keeps its records, which no verdict reads.
        LOCAL_OVERLAY = ".local.hecksagon".freeze

        # Where the outcomes are kept, under the checkout (or the system's temporary directory).
        DIRECTORY = File.join("tmp", "model_check_cache").freeze

        module_function

        # The outcome kept for `argv`, or the block's outcome, kept for next time.
        #
        # @param argv [Array<String>] the words the check runs with; with no domain named (the
        #   corpus sweep) nothing is kept
        # @param root [String, nil] the checkout root, nil outside a checkout
        # @yield runs the check
        # @yieldreturn [ConsoleCapture::Outcome] what it printed and its status
        # @return [Hash{Symbol => Object}] `output:` and `status:`, and `cached:` true on a hit
        def fetch(argv, root:)
          return fresh(yield) if domains(argv).empty?

          path = entry(argv, root)
          read(path) || fresh(yield).tap { |outcome| write(path, outcome) }
        end

        # @return [Hash{Symbol => Object}] the outcome as this module answers it
        def fresh(outcome) = { output: outcome.output, status: outcome.status, cached: false }

        # The domain paths among the words: every word that is not a flag or the profile it names.
        def domains(argv)
          argv.each_with_index.reject { |word, at| word.start_with?("--") || (argv[at - 1] == "--profile" && at.positive?) }
              .map(&:first)
        end

        # @return [String] the file the outcome of `argv` is kept in
        def entry(argv, root)
          File.join(root || Dir.tmpdir, DIRECTORY, "#{key(argv, root)}.json")
        end

        # @return [String] the hex digest of everything the check of `argv` reads
        def key(argv, root)
          parts = [checker_version(root), argv.join("\0")]
          parts.concat(domains(argv).map { |domain| domain_digest(domain) })
          Digest::SHA256.hexdigest(parts.join("\n"))
        end

        # The digest of the declaration files a domain's check reads: under the domain's folder
        # (a single bluebook's folder when given a file) and the `vendor/` beside that folder.
        def domain_digest(domain)
          folder = File.directory?(domain) ? File.expand_path(domain) : File.dirname(File.expand_path(domain))
          files = [folder, File.join(File.dirname(folder), "vendor")].flat_map { |dir| declarations_under(dir) }
          digest_of(files)
        end

        # @return [Array<String>] every declaration file under `dir`, recursively, sorted
        def declarations_under(dir)
          Dir.glob(File.join(dir, "**", "*.{#{DECLARATIONS.join(",")}}"))
        end

        # The checker's version: its own files, then the Rust features table, read once a process.
        def checker_version(root)
          @checker_version ||= {}
          @checker_version[root] ||= begin
            files = Dir.glob(File.join(HECKS_DIR, CHECKER)).reject { |file| file.end_with?(LOCAL_OVERLAY) }.sort
            digest_of(files + [root && File.join(root, "rust", "Cargo.toml")].compact)
          end
        end

        # @return [String] the digest of each file's path and text, a missing file counting empty
        def digest_of(files)
          digest = Digest::SHA256.new
          files.each { |file| digest << file << "\0" << (File.file?(file) ? File.binread(file) : "") << "\0" }
          digest.hexdigest
        end

        # @return [Hash{Symbol => Object}, nil] the kept outcome, nil when none is kept or it
        #   cannot be read
        def read(path)
          kept = JSON.parse(File.read(path))
          { output: kept.fetch("output"), status: kept.fetch("status"), cached: true }
        rescue Errno::ENOENT, JSON::ParserError, KeyError
          nil
        end

        # Keeps an outcome, written whole or not at all, so a reader never meets half a file.
        def write(path, outcome)
          FileUtils.mkdir_p(File.dirname(path))
          partial = "#{path}.#{Process.pid}"
          File.write(partial, JSON.generate(output: outcome[:output], status: outcome[:status]))
          File.rename(partial, path)
        rescue SystemCallError
          nil
        end
      end
    end
  end
end
