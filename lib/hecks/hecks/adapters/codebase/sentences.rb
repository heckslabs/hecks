# frozen_string_literal: true

require "fileutils"
require "hecks/sentence_form"

module Hecks
  module Adapters
    module Codebase
      # What Codebase's `LanguageRun` asks of a bluebook's two forms: the Ruby form a sentence file
      # declares, the sentences a bluebook of either form reads back from, and the check that both
      # come back to the same IR. The Rust parser does the reading and the writing (`hecks-parse
      # render`, `format` and `roundtrip`); this only names the file and places the text.
      module Sentences
        # The parser subcommand each operation runs.
        SUBCOMMANDS = { "project_bluebook"          => "render",
                        "project_sentences"         => "format",
                        "check_sentence_round_trip" => "roundtrip" }.freeze

        # Every operation this family carries out.
        OPERATIONS = SUBCOMMANDS.keys.freeze

        # The file name each projection writes into an output folder, from the source's stem.
        WRITTEN = { "project_bluebook" => "%s.rb.bluebook", "project_sentences" => "%s.sentences.bluebook" }.freeze

        module_function

        # Carries out one operation.
        #
        # @param operation [String] one of `OPERATIONS`
        # @param held [Hash] the `LanguageRun` record's fields: `path`, and `out` for a projection
        # @param _tree [Tree] the checkout; the file is read where the caller names it
        # @param shell [#capture] runs the parser
        # @return [String] the projected text, where it was written, or the round trip's report
        # @raise [ConsoleCapture::Failure] when the file names no bluebook or the parser refuses
        def call(operation, held, _tree, shell:)
          path = File.expand_path(plain(held[:path]).to_s)
          out = plain(held[:out]).to_s
          text = parsed(shell, SUBCOMMANDS.fetch(operation), path)
          return text if out.empty? || !WRITTEN.key?(operation)

          written(operation, path, File.expand_path(out), text)
        end

        # @return [Object] a record field's plain value
        def plain(argument) = argument.is_a?(Hash) ? argument[:value] : argument

        # @return [String] what the parser printed for the bluebook at `path`
        # @raise [ConsoleCapture::Failure] when the parser refuses, with its report or diagnostic
        def parsed(shell, subcommand, path)
          raise ConsoleCapture::Failure, "#{path}: no such file" unless File.file?(path)

          name = SentenceForm.declaration_name(path) or
            raise ConsoleCapture::Failure, "#{path}: no `Hecks.bluebook` or `Domain:` line names the bluebook"
          result = shell.capture(SentenceForm.binary, subcommand, "--bluebook", name, path)
          raise ConsoleCapture::Failure, [result.out, result.err].join.strip unless result.ok?

          result.out
        rescue SentenceForm::ParserMissing => e
          raise ConsoleCapture::Failure, e.message
        end

        # Writes `text` into `folder`, named from the source file's stem.
        #
        # @return [String] the path written
        def written(operation, path, folder, text)
          FileUtils.mkdir_p(folder)
          target = File.join(folder, format(WRITTEN.fetch(operation), File.basename(path, ".bluebook")))
          File.write(target, text)
          "wrote #{target}"
        end
      end
    end
  end
end
