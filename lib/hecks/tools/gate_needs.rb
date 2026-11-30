# frozen_string_literal: true

module Hecks
  module Tools
    # What a gate check needs from the repository it checks. A check's `needs` names the file a
    # repository has when the check applies to it (its config, its spec or its doc), so a
    # repository the gate also checks, such as Switchyard, skips a check it has no file for, and
    # says so, instead of failing it.
    module GateNeeds
      module_function

      # @param check [Hash] one check, as `Gate.check` built it
      # @param root [String] the checkout the gate checks
      # @return [String, nil] the file the check needs and the checkout lacks; nil when none
      def missing(check, root)
        need = check.fetch("needs", "").to_s
        need unless need.empty? || File.exist?(File.join(root, need))
      end
    end
  end
end
