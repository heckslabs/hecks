# frozen_string_literal: true

require_relative "area_names"

module Hecks
  module Adapters
    # Why a planned or rescoped work item's area cannot be taken, read at filing. It decides only
    # the words of the refusal; the `WorkAreas` port's `CheckNames` refuses with them, and the
    # Tickets bluebook holds the item.
    #
    # The area is refused when it names nothing in the checkout ({AreaNames}), when a word is a
    # protected path the Tickets world lists (`area_names ..., protected: [...]`, read as a crew
    # reads it: the word with a trailing slash contains the entry), or, when the world says
    # `required: true`, when it is empty. A refusal names the nearest takeable area: the closest
    # directory above the first refused word that exists and is not protected.
    module AreaFiling
      module_function

      # @param key [String] the work item's key
      # @param words [Array<String>] its area words, blanks removed
      # @param registry [Runtime::Registry, nil] the booted registry whose Tickets world is read
      # @param root [String] the checkout the paths are relative to
      # @return [String, nil] the refusal, nil when the area can be taken
      def refusal(key, words, registry:, root:)
        listed = protected_entries(registry)
        return "#{key} has no area: name a directory in the landing repo" if words.empty? && required?(registry)

        unnamed = AreaNames.unnamed(words, root: root)
        guarded = words.select { |word| protected?(word, listed) }
        return if unnamed.empty? && guarded.empty?

        "#{reason(key, unnamed, guarded)}; #{nearest_line((unnamed + guarded).first, root, listed)}"
      end

      # @param registry [Runtime::Registry, nil] the booted registry
      # @return [Boolean] whether the Tickets world refuses an empty area
      def required?(registry) = [true, "true"].include?(declared(registry)[:required])

      # @param registry [Runtime::Registry, nil] the booted registry
      # @return [Array<String>] the protected paths the Tickets world lists
      def protected_entries(registry) = Array(declared(registry)[:protected]).map(&:to_s)

      # @param word [String] an area word
      # @param listed [Array<String>] the protected paths
      # @return [Boolean] whether the word is a protected path
      def protected?(word, listed) = listed.any? { |entry| "#{word.to_s.chomp("/")}/".include?(entry) }

      # @param word [String] a refused area word
      # @param root [String] the checkout the paths are relative to
      # @param listed [Array<String>] the protected paths
      # @return [String, nil] the closest takeable directory above the word, nil when none is
      def nearest(word, root, listed)
        path = File.dirname(Landing::SectionArea.path(word.to_s))
        until [".", "/"].include?(path)
          return path if File.directory?(File.join(root, path)) && !protected?(path, listed)

          path = File.dirname(path)
        end
      end

      def declared(registry) = registry&.world("Tickets")&.for_verb(AreaNames::VERB) || {}

      def reason(key, unnamed, guarded)
        return "#{key} area names nothing in the checkout: #{unnamed.join(", ")}" if guarded.empty?

        "#{key} has the protected path #{guarded.join(", ")} in its area: left for the owner"
      end

      def nearest_line(word, root, listed)
        found = nearest(word, root, listed)
        found ? "nearest takeable area: #{found}" : "no takeable area above #{word}"
      end

      private_class_method :declared, :reason, :nearest_line
    end
  end
end
