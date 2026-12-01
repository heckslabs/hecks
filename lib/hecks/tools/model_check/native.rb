require "open3"
require_relative "../../sentence_form"

module Hecks
  module Tools
    module ModelCheck
      # The model check of named domains, run by the Rust parser (`hecks-parse check`) over the IR
      # it reads, with nothing booted. It prints the report `ModelCheck` prints, finding for
      # finding. When the Rust check cannot answer (no `hecks-parse` with a `check` subcommand, or
      # a domain whose files the Rust parser does not read yet) the Ruby check answers instead;
      # `HECKS_MODEL_CHECK=ruby` asks for the Ruby check, the oracle the two are compared against.
      module Native
        # The environment variable that picks the checker; `ruby` runs the Ruby check.
        CHOICE = "HECKS_MODEL_CHECK".freeze

        module_function

        # Runs the Rust check and prints what it said.
        #
        # @param argv [Array<String>] `--strict`, `--profile client` and the domain paths
        # @param root [String, nil] the checkout, whose `rust/Cargo.toml` names the Rust targets
        # @return [Boolean, nil] true when clean, false with findings, nil when the Rust check
        #   could not answer and the Ruby check should
        def check(argv, root:)
          return if ENV[CHOICE] == "ruby"

          out, err, status = Open3.capture3(SentenceForm.binary, "check", *place(root), *argv)
          return if out.empty?

          print(out)
          $stderr.print(err)
          status.success?
        rescue SentenceForm::ParserMissing, SystemCallError
          nil
        end

        # The words telling the Rust check where the gem's bluebooks and the checkout are.
        def place(root) = ["--lib", HECKS_DIR, *(["--root", root] if root)]
      end
    end
  end
end
