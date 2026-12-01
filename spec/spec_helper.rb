$LOAD_PATH.unshift File.expand_path("../lib", __dir__)

# A spec reads text as UTF-8 whatever locale started it, as the launcher does: a run under launchd
# has no `LANG` or `LC_ALL`, and Ruby would otherwise read files and pipes as `US-ASCII`.
Encoding.default_external = Encoding::UTF_8

# Every run gets its own home, temporary directory and caches. It loads before `hecks`, so a
# constant that expands `~` at load lands inside it.
require_relative "support/run_sandbox"

if ENV["COVERAGE"]
  require "simplecov"
  SimpleCov.start do
    enable_coverage :branch
    add_filter "/spec/"
  end
end

require "hecks"
require "tmpdir"

# The suite runs with the verdict cache on but never reads or writes the
# user's real one: a stale file there could hide a judging regression, and a
# run should not leave a megabyte behind. Each run gets a private directory.
VERDICT_CACHE_SPEC_DIR = RunSandbox.path("verdict-cache")
Hecks::Bluebook::MetaValidator::VerdictCache.define_singleton_method(:dir) { VERDICT_CACHE_SPEC_DIR }

# The launcher's remembered help is likewise private to the run, children included.
USAGE_CACHE_SPEC_DIR = RunSandbox.path("cache")

# A launcher a spec starts boots on its own: it neither asks a resident to run its line nor
# leaves one standing after the run. The resident's own specs unset the variable for the
# processes they start.
ENV["HECKS_NO_RESIDENT"] = "1"

# A spec writes to its own Memory domain: a write run from a worktree is never forwarded to the
# main checkout's launcher, which would put the spec's stand-in runs into the owner's live ledgers.
ENV["HECKS_WRITES_LOCAL"] = "1"

# The model check specs hold the Ruby check to what it reports, whether or not a `hecks-parse`
# is built; spec/model_check_native_parity_spec.rb holds the Rust check to the same reports.
ENV["HECKS_MODEL_CHECK"] ||= "ruby"

# libpq probes macOS Kerberos on a first connection and a child that forked without exec can crash
# there; a spec's subprocesses never need that service, so none of them takes that path.
ENV["PGGSSENCMODE"] = "disable"

# The runtime's event tap is private to the run as well, children included: a child that boots
# the Hecks domain in its real world writes its lines here, never to the owner's log, which the
# pipeline board reads. In this process the Memory overlay switches the tap off altogether.
EVENT_TAP_SPEC_DIR = RunSandbox.path("event-tap")
require_relative "support/ci_skip_backstop"
require_relative "support/hecks_memory_environment"
require_relative "support/repo_tool"
require_relative "support/stand_in_github"
require_relative "support/facade_constant_isolation"
require_relative "support/declaration_cache"
require_relative "support/prism_source_memo"
require_relative "support/memory_ports"
require_relative "support/scratch_directory"
require_relative "support/real_home_guard"
require_relative "support/live_ledger_guard"
require_relative "support/live_state_guard"
require_relative "support/live_session_guard"
require_relative "support/git_identity_free"
require_relative "support/working_directory_guard"
require_relative "support/ambient_registry_guard"
require_relative "support/child_process_guard"
require_relative "support/live_services"
require_relative "support/spec_progress"
require_relative "support/wall_clock"
require_relative "support/wall_clock_examples"

# A push runs the pre-push hook with GIT_DIR and friends exported, and every
# `git` the suite starts inherits them. Specs build scratch repositories and
# commit into them; with those variables set the commits land in the pushing
# repository instead. Start each suite process without them.
Hecks::Vendoring::GitEnvironment.scrub!

# Shared paths and boot helpers for specs that boot a real, in-memory registry
# rather than loading a fixture domain from disk piecemeal.
module InMemoryDomain
  ROOT             = File.expand_path("..", __dir__)
  PIZZAS_BLUEBOOK  = File.join(ROOT, "examples/pizzas/bluebook/pizzas.bluebook")
  BANKING_BLUEBOOK_DIR = File.join(ROOT, "examples/banking/bluebook").freeze
  PERSISTENCE_PORT = File.join(ROOT, "lib/hecks/ports/persistence.port")
  EXTRACTION_PORT  = File.join(ROOT, "lib/hecks/ports/extraction.port")
  MEMORY_ADAPTER   = File.join(ROOT, "lib/hecks/adapters/driven/memory.adapter")
  LOCAL_STORAGE_ADAPTER = File.join(ROOT, "lib/hecks/adapters/driven/local_storage.adapter")
  PRISM_ADAPTER    = File.join(ROOT, "lib/hecks/adapters/driven/prism.adapter")
  POSTGRES_ADAPTER = File.join(ROOT, "lib/hecks/adapters/driven/postgres.adapter")
  # ADR 0033 — the era/lineage plugin is not core-required; a spec that binds
  # Postgres with `revisions true` must `require "hecks/ports/persistence/plugins/era"`
  # itself, same as any other consumer would.
  ERA_PLUGIN = "hecks/ports/persistence/plugins/era".freeze

  # Loads one or more bluebook files as a single bluebook, judging the
  # completed bluebook once rather than treating each file as a domain.
  #
  # @param path [String, Array<String>] a single file, or every file making up one bluebook
  # @return [Object] the judged bluebook (when `path` is an Array), or the folder
  #   adapter's own load result (single file or directory)
  def load_bluebook_files(path)
    if path.is_a?(Array)
      folder = Hecks::Adapters::Folder.new
      Hecks::Bluebook::MetaValidator.defer { path.each { |file| folder.load_file(file) } }
      return Hecks::Bluebook::MetaValidator.judge_deferred!(Hecks.current_registry)
    end

    folder = Hecks::Adapters::Folder.new
    return folder.load_bluebooks(folder.bluebook_directory(path)) unless File.file?(path)

    folder.load_bluebooks(File.dirname(path), [File.basename(path)])
  end
  module_function :load_bluebook_files

  # Sibling ACL hecksagon `attaches "Governance"` needs — attaching a
  # BC without `Hecks.hecksagon "Governance"` refuses boot. Same Memory
  # binds every in-process spec already used.
  GOVERNANCE_MEMORY_HECKSAGON = <<~HECKSAGON.freeze
    Hecks.hecksagon "Governance" do
      Governance::RoleAssignment.persisted_by("Memory")
      Governance::RoleTransition.persisted_by("Memory")
    end
  HECKSAGON

  GOVERNANCE_POSTGRES_ERA_HECKSAGON = <<~HECKSAGON.freeze
    Hecks.hecksagon "Governance" do
      Governance::RoleAssignment.persisted_by("Postgres")
      Governance::RoleTransition.persisted_by("Postgres")
      revisions true
    end
  HECKSAGON

  # Sibling world PostgresEra needs once the hecksagon above binds it —
  # RevisionCheck looks up registry.world("Governance"), not QualityControl's.
  # @param database_url [String] the same URL the consuming domain's world uses
  # @return [String] a `Hecks.world "Governance"` file body
  def self.governance_postgres_era_world(database_url)
    <<~RUBY
      Hecks.world "Governance" do
        persisted_by("Postgres") { database "#{database_url}" }
      end
    RUBY
  end

  # @param adapter [String] persistence adapter name (default Memory)
  # @return [void]
  def sibling_governance!(adapter: "Memory")
    Hecks.hecksagon("Governance") do
      ::Governance::RoleAssignment.persisted_by(adapter)
      ::Governance::RoleTransition.persisted_by(adapter)
    end
  end
  module_function :sibling_governance!

  # Boots a fresh, real registry with the Pizzas and Governance bluebooks wired
  # to the Memory adapter — a minimal real domain, not a stub.
  #
  # @return [Hecks::Runtime::Registry] the booted, bound registry
  def boot_in_memory
    registry = Hecks::Runtime::Registry.new

    Hecks.with_registry(registry) do
      [PERSISTENCE_PORT, EXTRACTION_PORT, MEMORY_ADAPTER, PRISM_ADAPTER, PIZZAS_BLUEBOOK].each { |file| Kernel.load(file) }
      attach_pizzas_to_governance
      sibling_governance!
    end

    registry.verify!
    Hecks::Runtime::Loader.bind_runtime(Hecks::Runtime::Dispatcher.new(registry))
  end

  # Boots the Hecks domain (`lib/hecks/hecks`) in Memory whatever the checkout's local files say.
  # The `memory` environment overlay cannot undo an aggregate a gitignored `hecks.local.hecksagon`
  # binds to a database, so a spec that wrote through it would fill the developer's real ledger
  # (and read its rows back). For the boot, the loader sees no local overlay: no `*.local.*` file
  # beside the domain or in the working directory, and no `environments/local.*`.
  #
  # @param path [String] the domain directory
  # @param options [Hash] `install_driving:` (false unless given)
  # @return [Hecks::Runtime::Dispatcher] the booted dispatcher
  def boot_hecks_in_memory(path = File.join(ROOT, "lib/hecks/hecks"), **options)
    without_local_overlay do
      Hecks.boot(path, install_driving: options.fetch(:install_driving, false), environment: HecksMemoryEnvironment::NAME)
    end
  end
  module_function :boot_hecks_in_memory

  # Runs the block with the folder loader's local overlay files and `local` environment pointing
  # at nothing, then puts both back.
  #
  # @return [Object] the block's value
  def without_local_overlay
    overlay = Hecks::Adapters::FolderOverlay
    saved = { LOCAL_FILES: overlay::LOCAL_FILES, LOCAL_OVERLAY: overlay::LOCAL_OVERLAY }
    swap_overlay_constants(overlay, LOCAL_FILES: [].freeze, LOCAL_OVERLAY: "no-local-overlay")
    yield
  ensure
    swap_overlay_constants(overlay, **saved) if saved
  end
  module_function :without_local_overlay

  # rubocop:disable RSpec/RemoveConst -- the loader reads these constants lexically, so a spec
  # helper outside an example swaps them in place; `stub_const` needs an example.
  def swap_overlay_constants(overlay, **values)
    values.each do |name, value|
      overlay.send(:remove_const, name)
      overlay.const_set(name, value)
    end
  end
  # rubocop:enable RSpec/RemoveConst
  module_function :swap_overlay_constants

  # Wires Pizzas' only aggregate to the Memory adapter, attaching the Governance bluebook.
  #
  # `::` on purpose — a real .hecksagon file loads at top level, where an
  # unresolved constant reaches Object's const_missing. This block lives
  # inside a module, so a bare `Pizzas` would resolve here first instead.
  #
  # @return [void]
  def attach_pizzas_to_governance
    Hecks.hecksagon("Pizzas") do
      attaches "Governance"
      ::Pizzas::Order.persisted_by("Memory")
    end
  end
end

# Included into the example group base class, not the configuration: RSpec.reset, which the
# launcher's runner calls between runs in one process, clears configuration but not the base
# class, and spec_helper is required only once, so a later run still finds the boot helpers.
RSpec::Core::ExampleGroup.include InMemoryDomain

RSpec.configure do |config|
  config.expect_with(:rspec) { |expectations| expectations.syntax = :expect }
  config.disable_monkey_patching!
  config.order = :random

  # Enables `--only-failures` (re-run just what was red last time) and
  # `--next-failure` (the tightest red/fix/re-run loop, one example at a
  # time) — RSpec needs a persistence file to remember status across
  # runs for either to work. `tmp/` is already gitignored; this is
  # local, per-checkout state, never meant to be shared or committed.
  config.example_status_persistence_file_path = "tmp/rspec_examples.txt"

  # `io: true` marks an example that does real, uncontrolled I/O (subprocess
  # spawn, live Postgres/D1, `cargo build`) so a plain local run stays fast.
  # CI always sets `CI` and runs these unfiltered; locally use
  # `CI=true bundle exec rspec` or `bundle exec rspec --tag io`.
  config.filter_run_excluding io: true unless ENV["CI"]

  # `process: true` marks an example whose subject is a process of its own: it starts a child (a
  # Ruby, `node`, an MCP server, a launcher) and reads its pipes, exit status or environment. Each
  # one pays for an interpreter and a cold load of the library, which together were about half the
  # time of a plain run, so a plain local run leaves them out. CI sets `CI` and runs them with the
  # rest, and so does the pre-push gate (`HECKS_PROCESS_SPECS=1`); locally use `CI=true bundle exec
  # rspec`, `HECKS_PROCESS_SPECS=1 bundle exec rspec` or `bundle exec rspec --tag process`.
  config.filter_run_excluding process: true unless ENV.key?("CI") || ENV.key?("HECKS_PROCESS_SPECS")

  # A tag that reaches a live service (`cloudfront: true`, which creates a throwaway function in a
  # real AWS account) runs only when the run opts in by `HECKS_LIVE_SERVICES`, under any filter,
  # `--example` included; see spec/support/live_services.rb. It is left out rather than skipped,
  # so CI's skip backstop has nothing to account for.
  LiveServices.install(config)

  # Each example writes where it is to `HECKS_SPEC_PROGRESS`, when that is set, so a run ended by
  # its bound names the file and example it was in (spec/support/spec_progress.rb).
  SpecProgress.install(config)

  # `fuzzing: true` tags every example under spec/fuzzing/ by path
  # (`define_derived_metadata`) rather than by hand per file. Slow for a
  # different reason than `io: true`: a live-generated-history replay run
  # several seeds deep. Excluded locally, run by the pre-push gate
  # and unfiltered in CI; run on demand with
  # `bundle exec rspec spec/fuzzing --tag fuzzing`.
  config.define_derived_metadata(file_path: %r{/spec/fuzzing/}) { |metadata| metadata[:fuzzing] = true }
  config.filter_run_excluding fuzzing: true unless ENV["CI"]

  # `generated_all: true` marks a group that reads the whole generated Rust tree (every domain), not
  # the few a job holds. Nothing excludes it here: the rspec shards pass `--tag ~generated_all`, and
  # the drift job, which holds every domain, runs `--tag generated_all`.

  # Under CI, an example that ends skipped fails the run unless
  # spec/support/ci_skip_backstop.rb accounts for its reason — see that
  # file. Locally (no CI) skips stay skips.
  CiSkipBackstop.install(config)
end
