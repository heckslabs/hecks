# frozen_string_literal: true

module Hecks
  module Harness
    # The pump's liveness record: when each session last said something while a turn of its own ran.
    # Whether a run has stalled is a wait on the supervisor's pipe, so it is kept here, in the
    # adapter, and not in the Harness bluebook; the bluebook's Session records the turns themselves.
    # A tick is the supervisor's clock and never a session's word.
    class Working
      # The tells that begin or continue a session's turn.
      BEGINS = %w[opened started delivered interrupted sent allowed].freeze

      # The tells that end it.
      ENDS = %w[turn_ended stopped refused].freeze

      # @param clock [#call] the monotonic time, in seconds
      def initialize(clock: -> { Process.clock_gettime(Process::CLOCK_MONOTONIC) })
        @clock = clock
        @last = {}
      end

      # Notes one tell: a session's word keeps it working, the end of its turn stops it.
      #
      # @param tell [Hash] one tell, as the supervisor wrote it
      # @return [void]
      def note(tell)
        name = tell["session"]
        return unless name

        @last[name] = @clock.call if BEGINS.include?(tell["tell"])
        @last.delete(name) if ENDS.include?(tell["tell"])
      end

      # @return [Boolean] whether any session is mid-turn
      def any? = !@last.empty?

      # Stops waiting on a session the run has reported stalled, so the run can still be closed.
      #
      # @return [void]
      def forget(name) = @last.delete(name)

      # @param seconds [Numeric] how long a working session may say nothing
      # @return [String, nil] the working session silent the longest past `seconds`, or nil
      def silent_past(seconds)
        name, at = @last.min_by { |_, last| last }
        name if at && @clock.call - at > seconds
      end
    end
  end
end
