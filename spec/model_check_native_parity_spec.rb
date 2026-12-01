require "spec_helper"
require "hecks/tools/model_check"
require "hecks/hecks/adapters/console_capture"
require_relative "support/hecks_parse_binary"

# The Rust model check (`hecks-parse check`) must print what the Ruby one prints, finding for
# finding, over real domains and the fixtures under spec/fixtures/model_check_parity, which reach
# the findings the corpus seldom does. Until every domain agrees the Ruby check is kept, as this
# oracle and as the fallback for a domain the Rust parser cannot read.
RSpec.describe "Rust model check parity (hecks-parse check)", :io do
  include_context "with the hecks-parse binary"

  NATIVE_PARITY_ROOT = File.expand_path("..", __dir__)
  NATIVE_PARITY_DOMAINS = %w[
    examples/banking examples/pizzas examples/roster examples/chess lib/hecks/tickets lib/hecks/hecks
    lib/hecks/tenancy spec/fixtures/model_check spec/fixtures/model_check_parity/plant
    spec/fixtures/model_check_parity/shop spec/fixtures/model_check_parity/farm
    spec/fixtures/model_check_parity/tally
  ].freeze

  # What `hecks model_check <domain>` prints with the checker `choice` names, boot notices left out.
  def report(domain, choice)
    previous = ENV.fetch(Hecks::Tools::ModelCheck::Native::CHOICE, nil)
    ENV[Hecks::Tools::ModelCheck::Native::CHOICE] = choice
    run = -> { Hecks::Tools::ModelCheck.call([domain], program: "hecks model_check", root: NATIVE_PARITY_ROOT) }
    Hecks::Adapters::ConsoleCapture.capture(&run).output.lines.grep_v(/\A\[hecks\]|\A\s*\z/).join
  ensure
    ENV[Hecks::Tools::ModelCheck::Native::CHOICE] = previous
  end

  NATIVE_PARITY_DOMAINS.each do |domain|
    it "prints what the Ruby check prints for #{domain}" do
      path = File.join(NATIVE_PARITY_ROOT, domain)
      expect(report(path, "rust")).to eq(report(path, "ruby"))
    end
  end
end
