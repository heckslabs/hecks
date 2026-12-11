# Hecksagon

<!-- generated:begin id=page -->
Words available inside `hecksagon do ... end`.

*The tables on this page are generated from the language's own
aggregate-local syntax tables (`lib/hecks/language/**/*.bluebook`)
by `hecks language_run.project_reference!` — do not edit inside the markers. The prose
between them is hand-written and survives regeneration.*
<!-- generated:end -->

`port`, `subscribe`, and `attaches` are wiring, so they run against
`examples/banking` with a hecksagon written here rather than the one the
example ships. `translates` and `bounded` get their own small boot further
down — they need two cooperating domains, which this page's own Banking
boot never declares two of:

```ruby boot
Hecks::Adapters::Folder.new.load_bluebooks(File.join(InMemoryDomain::ROOT, "examples/banking/bluebook"))

Hecks.hecksagon("Banking") do
  attaches "Governance"
  subscribe "Compliance.ReviewOpened"

  Banking::Customer.persisted_by("Memory")
  Banking::Account.persisted_by("Memory")

  # A DRIVING PORT declared against one aggregate's own box — the
  # spelling `examples/pizzas` uses. See the note under `port` below on
  # the bare, bluebook-level form.
  Banking::Account.port "RiskFeed" do
    operation "Flag" do
      attribute :number, Hecks::Bluebook::Reference.new("Account")
      attribute :narrative, Narrative
      emits "RiskFlagReceived"
    end
  end
end

# A FRAMEWORK MEMBER BRINGS ITS OWN SHAPE, NOT ITS OWN PERSISTENCE —
# whoever attaches it decides where its aggregates live.
Hecks.hecksagon("Governance") do
  Governance::RoleAssignment.persisted_by("Memory")
  Governance::RoleTransition.persisted_by("Memory")
end
```

## subscribe

<!-- generated:begin word=subscribe -->
`subscribe subscriptions` — fills `subscriptions`

| argument | kind | required | fills |
|---|---|---|---|
| positional 1 | text | true | subscriptions |
<!-- generated:end -->

Names an event this hecksagon takes in from outside its own bluebook. It is declarative only, today — recorded on the registry (`runtime.registry.hecksagon(domain).subscriptions`) and readable back after boot, but nothing routes a subscribed event anywhere by itself. If a feature needs one to actually trigger a reaction, that reaction is still a `policy`, wired the ordinary way.

Declared and readable back:

```ruby
runtime.registry.hecksagon("Banking").subscriptions  # => ["Compliance.ReviewOpened"]
```

"Declarative only" is the part to take literally. Nothing routes it —
there is no handler to find, and asking the registry for one turns up
nothing at all:

```ruby
runtime.registry.bluebook("Banking").policies.map(&:event_name).include?("ReviewOpened")  # => false
```

**Checked, not routed.** `subscribe` still dispatches nothing at
runtime — the example just above proves that, and it stays true. What
changed is that it is now checked at model-check time: a cross-domain
`policy ... across: "X"` with nothing acknowledging `X` (neither
`subscribe "X.*"` nor `attaches "X"`) is a real, static finding
(`:unacknowledged_relationship`, `Hecks::Bluebook::ModelCheck`). Banking's
own `subscribe "Compliance.ReviewOpened"` line, above, is
exactly what makes its `across "Compliance"` policy clean:

```ruby
require "hecks/bluebook/model_check"
banking      = runtime.registry.bluebook("Banking")
hecksagon    = runtime.registry.hecksagon("Banking")
compliance_policy = banking.policies.find { |p| p.target_domain == "Compliance" }
Hecks::Bluebook::ModelCheck.call(banking, hecksagon: hecksagon).map(&:subject).include?(compliance_policy.name)  # => false
```

Remove the acknowledgment and the SAME policy is flagged — this is what
finally gives `subscribe` real teeth, without giving it real dispatch
behavior:

```ruby
# A PLAIN Hecksagon, built directly rather than through Hecks.hecksagon
# (which only runs inside a boot) — no subscribe, no attaches, so
# Compliance goes unacknowledged.
unacknowledging = Hecks::Bluebook::Hecksagon.new(domain: "Banking")
findings = Hecks::Bluebook::ModelCheck.call(banking, hecksagon: unacknowledging)
findings.find { |f| f.subject == compliance_policy.name }.kind  # => :unacknowledged_relationship
```

See `docs/implemented/reference/policy.md`'s own `## across` section for
the other half. An `attaches` acknowledges an `across` to the SAME target as
well: the attaching context depends on the one it attaches, so calling the
commands of that context from its own events keeps one direction, which is how two
contexts stop depending on each other (ADR 0207). The model-checker's own file
says why this needs no new keyword at all.

## attaches

<!-- generated:begin word=attaches -->
`attaches attachments, from:, acts_as:` — fills `attachments`

| argument | kind | required | fills |
|---|---|---|---|
| positional 1 | text | true | attachments |
| `from:` | symbol | false | source |
| `acts_as:` | text | false | acts_as |
<!-- generated:end -->

Attaches a bluebook to this domain by name, from one of two places. It marks the bluebook a bounded context, so the attaching hecksagon also declares a `Hecks.hecksagon` block for that bluebook, and persistence is bound there as for any other bluebook. It records the name and its source on the hecksagon that asked for it. Persistence is never part of what it loads: a bluebook's aggregates need their own `Hecks.hecksagon "Governance" do ... end` block, declared by whoever attaches it, the same as any other binding decision.

Without `from:`, the name is a bluebook the gem carries, found in one table: a `lib/hecks/framework/bluebook/` member such as `Governance` or `Identity`, or a bluebook of the language itself (`Bluebook`, `Hecksagon`, `World`, `Adapter`, `Port`, `Translation`, `Paging`, `Sentence`, `ContextMap`), `Expression`, `Tenancy`, `Deploy`, `Site`, `Tickets`, `Bulk` or `RailsApp`. A gem bluebook loads from its real location, never a copy, so it keeps working when the domain is copied somewhere else first (a fuzz run's isolated tmp boot, for instance); one that spans several files loads whole. A bluebook that ships `<declaration_name>.ports.hecksagon` (the ports it declares, a `Hecks.hecksagon` block that merges into the attaching one) and `adapters/*.adapter` (the adapters that bind them) brings those too. A name the gem does not carry refuses with a `WiringError` that lists the names it does and says how to attach a vendored package:

```ruby
Hecks::FrameworkBluebooks.table.keys.sort  # => ["Adapter", "Bluebook", "Bulk", "Change", "Compliance", "ConsoleSettings", "ContextMap", "Deploy", "EventDelivery", "Expression", "Governance", "Hecksagon", "Identity", "Messaging", "Paging", "Port", "Privacy", "RailsApp", "Refusal", "Sentence", "Site", "Tenancy", "Tickets", "Translation", "World"]
```

With `from: :vendor`, the name is a separate, independently-versioned package (`embryonaut_bluebooks`) vendored into the *consuming project's own checkout*: `<registry.root>/vendor/embryonaut_bluebooks/<name>/bluebook/`, resolved from the real registry's own root rather than a fixed constant, since there is no fixed answer until a real project (and its root) exists. It loads every `.bluebook` file the package declares, sorted, so a package spanning several files that reopen the same bluebook loads in a stable order. `from: :vendor` is never a fallback: a vendored name written without it is not found among the bluebooks the gem carries and refuses, so a typo cannot silently pick a vendored package over a gem bluebook.

With `acts_as:`, every policy of the attached bluebook that declares no `acts_as` of its own runs its reaction as that role (ADR 0216); a policy that declares one keeps it. It is for a bluebook whose files the attaching domain does not edit, such as a vendored package pinned by its lock: the Hecks domain says `attaches "delivery", from: :vendor, acts_as: "System"`. Both runtimes apply it: the Ruby builder as the bluebook is attached, and the Rust build to the IR of the attached bluebook before it is generated.

The attachment is recorded on the hecksagon that asked for it, with its source:

```ruby
runtime.registry.hecksagon("Banking").attachments.map { |a| [a.name, a.source] }  # => [["Governance", :gem]]
```

And its bluebook is really loaded: `Governance` is a domain in this registry now, dispatchable like any other, though nothing in `banking.bluebook` mentions it:

```ruby
runtime.registry.bluebook("Governance").aggregates.map(&:hecks_name).sort  # => ["RoleAssignment", "RoleTransition"]
```

Outside a real, rooted project (the doctest registry above, say) there is nowhere to vendor from, and `from: :vendor` refuses rather than silently finding nothing:

```ruby
Hecks.hecksagon("Widgets") { attaches "payments", from: :vendor }  # ~> WiringError: needs a registry with a root to vendor from
```

The Hecks domain (ADR 0080) is the main user of the gem form, attaching the language, Tenancy, Deploy, Site and Tickets so one `hecks` launcher reaches all of their verbs. A ledger directory that holds only wiring (the QA ledger, which moved to Switchyard with the pipeline, ADR 0205) opens its `Hecks.hecksagon` block with `bluebook_from :gem`, which loads the bluebook the gem carries under the hecksagon's own name, and binds it to its own database in the revision layout of Postgres (`persisted_by("Postgres")` with `revisions true`). Unlike `attaches`, `bluebook_from` records its source on the hecksagon, attaches nothing and marks nothing bounded; it comes first in the block so the binds after it can name the bluebook's aggregates, and `:gem` is the only source it takes.

### Vendoring a package

One command puts a package in that directory, pinned to a release or a commit of the registry repository (`embryonaut_bluebooks`), which the command reads from a local checkout. In this repository it is `hecks package.vendor!`; the gem ships `lib/` only, so a consuming project runs the same command through its own bundle:

```sh
bundle exec ruby -rhecks -e 'exit Hecks::EmbryonautBluebook::VendorCli.run(ARGV)' payments@1.2.0 --from ../embryonaut_bluebooks
```

The argument is `<package>[@<ref>]`. Without a ref it takes the newest `<package>-v*` release tag; with `1.2.0` (or the tag name `payments-v1.2.0`) it takes that release; any other ref is a bare commit-ish. `--from` defaults to `$EMBRYONAUT_BLUEBOOKS_SRC` and `--root` (the consuming project) to the current directory. From Ruby, `Hecks::EmbryonautBluebook.vendor!(name, from:, root:, ref:)` does the same and returns what changed; the command line is a thin wrapper over it, and the exit status is 0 when the package was vendored, 1 when it was refused and 2 for a usage error.

What lands is the top-level `bluebook/*.bluebook` files of the package and nothing else: a `.hecksagon`, `.port` or `.adapter` is a wiring decision for whoever deploys, never part of the package. The whole package directory is replaced, so a file the registry dropped does not linger, and nothing on disk changes when a pin is refused or its files do not load.

```text
vendor/embryonaut_bluebooks/payments/
  VENDORED_COMMIT     the full 40-character commit id and a newline
  bluebook.lock       release pins only: package, version, tag, commit, digest, shape
  bluebook/
    payments.bluebook
```

`VENDORED_COMMIT` is written for every pin, so `git -C <registry> show <commit>:payments/bluebook` reproduces the vendored files. `bluebook.lock` is written only for a release pin, as `key: value` lines: `package`, `version`, `tag`, `commit`, `digest` (the sha256 over the `<sha256>  <name>` line of every `*.bluebook` file, sorted by name, which `bin/bluebook_digest` in the registry prints for the same release), then one `shape: <Domain> <label>` line per domain. The label is the one `hecks introspection.shape` prints, the first characters of the hash PostgresEra names an era with.

A release pin also carries two refusals, because a production project binds Postgres with `revisions true`:

- a version lower than the vendored one is refused unless `ALLOW_DOWNGRADE=1` is in the environment;
- a change to the storage shape that raises the version by less than a minor is refused, so a new era shows in the version number and not only in a hash. The message names the shape before and after.

A release must also be a real one: the `<package>/bluebook.yml` at the tag has to say the version the tag names. A bare commit-ish pins that commit and writes only the marker, with no lock and neither check. The last line of the command reports the shape either way: unchanged (no new era on the next deploy), changed (the next deploy mints one, so write its translation edge first), or nothing earlier to compare with.

A domain that binds Postgres with `revisions true` needs no `require "hecks/ports/persistence/plugins/era"` of its own: `Hecks.boot` resolves every adapter a hecksagon binds before it collects the boot gates, which loads the era plugin and registers its gates. Requiring the plugin by hand is only for a program that wants translation support without binding the revision layout of Postgres.

### Checking what is vendored

`hecks package.verify [root=<project>]` checks every package under `vendor/embryonaut_bluebooks/` against its `bluebook.lock` and prints the project's bluebook manifest as JSON. It reads files and writes none, so it keeps no record and runs as often as you like. The digest it compares is `Hecks::EmbryonautBluebook::Lock.digest_of`, the function that wrote the lock.

A package is refused, with exit status 1 and one `FAIL <package>: <reason>` line each, when it has no `bluebook.lock`, the lock lacks `package`, `version`, `tag`, `commit`, `digest` or a `shape`, the lock names another package, its `tag` is not `<package>-v<version>`, or the digest of the vendored `*.bluebook` files is not the lock's.

```json
{
  "bluebooks": {
    "payments": {
      "commit": "<registry commit>", "digest": "<sha256>", "shape": ["Payments d33c23"],
      "tag": "payments-v1.0.0", "version": "1.0.0"
    }
  },
  "built_from": { "commit": "<project commit>", "dirty": false }
}
```

`built_from` is the project's own commit and whether its working tree has uncommitted changes (`unknown` outside a repository). Keys are sorted and there is no timestamp, so the same inputs give the same text; an image build writes it to a file or a label, and a deploy compares two of them.

### Releasing from a registry

Run in the registry repository itself (packages at `<name>/bluebook.yml`, `<name>/bluebook/*.bluebook` and `<name>/CHANGELOG.md`; a release is the annotated tag `<name>-vX.Y.Z`), two commands keep a package's version honest. `root=` names the repository and defaults to the current directory.

`hecks package.check` is the rule that a package's bluebook files may not change without a version bump. For each package it finds the latest release tag and compares the digest of its `*.bluebook` files (`Lock.digest_of`) with the digest of that tag's. It fails, with exit status 1 and a `FAIL <package>: <why>` line, when:

- `bluebook.yml` has no `X.Y.Z` version, or its `name` is not the directory;
- a release tag points at a commit whose `bluebook.yml` says another version;
- the files changed since the latest release and the version is not newer, or `CHANGELOG.md` has no `## <version>` entry.

A package with no release tag yet is a `note`, not a failure. A passing check ends with `versions ok`.

`hecks package.release! <package>` tags the version in `bluebook.yml` as `<package>-vX.Y.Z`, with the package's changelog section as the tag message, in the local repository. It never pushes: the report ends in the command that does. It refuses, with exit status 1 and the reason, when the version is not `X.Y.Z`, the tag exists, the version is not newer than the latest release, the changelog has no entry, the package has uncommitted changes, or its bluebook files are identical to the latest release's. The run is kept as a record (`registry.releasing`, `registry.refused`); the report is the `state.report.value` of the answer.

`hecks package.digest <package> [root=<dir>]` prints the content digest a consumer records in its lock file, and the package's shape label, without a Ruby one-liner:

```
digest: <sha256>
shape: Payments d33c23
```

The digest is `Lock.digest_of` over the package's `bluebook/*.bluebook` files only, sorted by name: `bluebook.yml`, `CHANGELOG.md` and any other file in the package do not count, so a changelog edit leaves it unchanged. `root` is the registry, read at `<root>/<package>/bluebook`, or a project that vendors the package, read at `<root>/vendor/embryonaut_bluebooks/<package>/bluebook`; it defaults to the current directory. It is a read of the files and keeps no record. It refuses, with exit status 1, naming both places it looked, when the package is in neither.

Both verbs are spelled `registry.check` and `registry.release!` too, after the `Registry` aggregate that answers them, as is `package.digest` (`registry.digest`).

## driven_by

<!-- generated:begin word=driven_by -->
`driven_by driving` — fills `driving`

| argument | kind | required | fills |
|---|---|---|---|
| positional 1 | text | true | driving |
<!-- generated:end -->

Admits one driving adapter to reach this domain: `Ruby` (the module surface a boot installs), `Cli` (the launcher and `hecks Operation.run!`), `Json` (the forms and storehouse reader) or `Mcp` (`hecks mcp!`). A domain that declares none is open to every adapter. Once it declares any, it is reached through those and each adapter it left out refuses it: `Hecks.boot` refuses to install the Ruby module surface, the launcher answers the sentence with status 1, and the MCP server answers the call with an error. Boot refuses a name no adapter answers to.

```ruby excerpt
Hecks.hecksagon "Lending" do
  driven_by "Mcp"
  driven_by "Cli"
end
```

The hecksagon answers which adapters may reach its domain:

```ruby
wiring = Hecks::Bluebook::Hecksagon.new(domain: "Lending", driving: %w[Mcp Cli])
[wiring.driven_by?("Mcp"), wiring.driven_by?("Json")]  # => [true, false]
```

## revisions

<!-- generated:begin word=revisions -->
`revisions` — fills `revisions`
<!-- generated:end -->

Keeps schema revisions. It is for Postgres and Heki: a hecksagon whose domain binds a Postgres
adapter keeps every schema revision in its database, and one that binds Heki keeps them in an
era ledger (`<domain>.eras.json`) beside its `.heki` files. A changed shape mints a new era only
through a translation edge in `translations/`, records written in an older shape read through
the edge, and a checkout of an older era reads but cannot write. Any other adapter refuses the
word at boot and names the adapters that can hold revisions (ADR 0182).

```ruby
wiring = Hecks::Bluebook::Hecksagon.new(domain: "Lending", revisions: true)
wiring.revisions?  # => true
```

## inline_reactions

<!-- generated:begin word=inline_reactions -->
`inline_reactions` — fills `inline_reactions`
<!-- generated:end -->

Lets reactions run on an adapter that keeps no outbox. A reaction is a policy or a process
manager that fires on an event. An adapter with no outbox cannot guarantee the reaction runs
after a crash, so boot refuses a hecksagon that declares reactions on one, unless it says
`inline_reactions true` to accept reactions that run inline (ADR 0182).

```ruby
wiring = Hecks::Bluebook::Hecksagon.new(domain: "Lending", inline_reactions: true)
wiring.inline_reactions?  # => true
```

## port

<!-- generated:begin word=port -->
`port name do ... end` — opens a `DomainPort` body

| argument | kind | required | fills |
|---|---|---|---|
| positional 1 | text | true | name |
<!-- generated:end -->

A driving port: a second entry point for a fact that didn't originate inside the domain (a payment webhook, a card terminal). Called bare, as documented here, it belongs to the bluebook as a whole rather than one aggregate. The more common shape in practice is the aggregate-scoped sibling — `Pizzas::Order.port "PaymentGateway" do ... end`, the same receiver `persisted_by` already reaches (see `examples/pizzas/bluebook/pizzas.hecksagon`) — which attaches to one record's own box instead. Either way the body only admits `operation`; see the DomainPort reference page.

The aggregate-scoped form is what the boot above uses, and the port
lands on the bluebook either way:

```ruby
account = runtime.registry.bluebook("Banking").aggregate("Account")
account.ports.map(&:name)  # => ["RiskFeed"]
account.ports.first.operations.map(&:hecks_name)  # => ["Flag"]
```

## clock

<!-- generated:begin word=clock -->
`clock name do ... end` — opens a `Clock` body

| argument | kind | required | fills |
|---|---|---|---|
| positional 1 | text | true | name |
<!-- generated:end -->

A clock: a driving adapter that dispatches one command on a schedule (ADR 0184). The block names
exactly one trigger (`cron`, `every` or `at`) and the command with `dispatch`; see the Clock
reference page. The hecksagon admits it with `driven_by "Clock"`, or boot refuses it, naming the
clock. Each clock runs in a process of its own, `hecks Clock.run! domain.value=<dir>
clock.value=<name>`, and `hecks Clock.next domain.value=<dir>` says when each fires next.

```ruby
morning = Hecks::Bluebook::Clock.new(name: "Morning", trigger: :cron, expression: "30 6 * * *",
                                     zone: "America/Phoenix", command: "Loan.OpenLoan")
morning.command_name  # => "OpenLoan"
```

## translates

<!-- generated:begin word=translates -->
`translates name do ... end` — opens a `Policy` body

| argument | kind | required | fills |
|---|---|---|---|
| positional 1 | text | true | name |
<!-- generated:end -->

A translation boundary between two domains, not a business rule — the exact same `Policy` shape a `policy` block inside a `.bluebook` builds (same `on`/`trigger`, same `PolicyInterpreter` at runtime), just declared here instead, because reacting to a FOREIGN domain's event is a wiring/context-mapping decision (this bluebook conforming to another bluebook's published fact), the same kind of decision `port`/`attaches` already are — not something this domain's own model states about itself.

Only `on`/`trigger` are meaningful inside the block; `where`/`for_each`/`across` all still work exactly as they do inside an ordinary `policy`, since it's the identical builder underneath.

Two things to get right that are easy to get wrong: command and event references use `::` throughout (`Tenant::Register`, never `Tenant.Register`), and `on` should name the FOREIGN aggregate and event WITHOUT the domain prefix (`on Tenant::TenantProvisioned`, not `on Deploy::Tenant::TenantProvisioned`) — matching happens on event name plus the aggregate's own demodulised name only, never the domain, so a domain-qualified reference silently never matches.

```ruby boot
Hecks.bluebook "Provisioning" do
  aggregate "Tenant" do
    identified_by :id
    attribute :id, Id

    value_object "Id" do
      attribute :value, String
      invariant("an id is present") { !value.to_s.empty? }
    end

    command "Provision" do
      goal "provision a tenant, for real, elsewhere"
      attribute :id, Id
      sets :id
      emits "TenantProvisioned"
    end
  end
end

Hecks.bluebook "Tenancy" do
  aggregate "Tenant" do
    identified_by :id
    attribute :id, Id

    value_object "Id" do
      attribute :value, String
      invariant("an id is present") { !value.to_s.empty? }
    end

    command "Register" do
      goal "record that a tenant now exists"
      attribute :id, Id
      sets :id
      emits "TenantRegistered"
    end
  end
end

Hecks.hecksagon "Provisioning" do
  Provisioning::Tenant.persisted_by("Memory")
end

Hecks.hecksagon "Tenancy" do
  Tenancy::Tenant.persisted_by("Memory")

  translates "RegisterProvisionedTenant" do
    on Tenant::TenantProvisioned
    trigger Tenant::Register
  end
end
```

```ruby
runtime.dispatch("Provisioning::Tenant.Provision", to: "acme", with: { id: "acme" })
runtime.registry.repository("Tenancy", runtime.registry.bluebook("Tenancy").aggregate("Tenant")).find("acme").nil?
# => false
```

Once `Deploy::Tenant.Provision` emits `TenantProvisioned`, this reaction dispatches `Tenancy::Tenant.Register` — the two domains stay separately modeled; this is the one explicit seam where a fact from one becomes a fact in the other.

## bounded

<!-- generated:begin word=bounded -->
`bounded`
<!-- generated:end -->

A consumer-owned bounded-context mark. Framework and vendored packages
never write this word in their own files — `attaches` marks those
bluebooks bounded automatically.
A bounded bluebook wraps in its own module (`Domain::Aggregate`) and does
not install Object shortcuts, so two BCs can both declare `Person`.

Writing `bounded` on a consumer bluebook always requires a `translates`
ACL or boot refuses. Mapping lives on the hecksagon, not in rust/host.

The boot above already declared two bluebooks; this one reuses that
shape and marks Tenancy bounded, with the same `translates` ACL the
section above already needs:

```ruby
hexagon = runtime.registry.hecksagon("Tenancy")
hexagon.bounded?     # => false
hexagon.translates   # => ["RegisterProvisionedTenant"]
```

A bluebook that *does* write it, and the ACL that lets it boot:

```ruby boot
Hecks.bluebook "BoundedThing" do
  aggregate "Thing" do
    identified_by :id
    attribute :id, Id

    value_object "Id" do
      attribute :value, String
      invariant("an id is present") { !value.to_s.empty? }
    end

    command "Fire" do
      goal "emit a fact another domain reacts to"
      attribute :id, Id
      sets :id
      emits "ThingFired"
    end
  end
end

Hecks.bluebook "BoundedEcho" do
  aggregate "Echo" do
    identified_by :id
    attribute :id, Id

    value_object "Id" do
      attribute :value, String
      invariant("an id is present") { !value.to_s.empty? }
    end

    command "Register" do
      goal "record the echo"
      attribute :id, Id
      sets :id
      emits "EchoRegistered"
    end
  end
end

Hecks.hecksagon "BoundedThing" do
  BoundedThing::Thing.persisted_by("Memory")
end

Hecks.hecksagon "BoundedEcho" do
  bounded
  BoundedEcho::Echo.persisted_by("Memory")
  translates "EchoOnThingFired" do
    on Thing::ThingFired
    trigger Echo::Register
  end
end
```

```ruby
runtime.registry.hecksagon("BoundedEcho").bounded?    # => true
runtime.registry.hecksagon("BoundedEcho").translates  # => ["EchoOnThingFired"]
runtime.registry.bounded?("BoundedEcho")              # => true
```

## bluebook_from

<!-- generated:begin word=bluebook_from -->
`bluebook_from bluebook_from` — fills `bluebook_from`

| argument | kind | required | fills |
|---|---|---|---|
| positional 1 | symbol | true | bluebook_from |
<!-- generated:end -->

A hecksagon for a directory that holds only wiring names where its bluebook comes from. `bluebook_from :gem` loads the bluebook the gem carries under the hecksagon's own name, so the QA ledger's `qa/bluebook/` keeps its hecksagon and world while `quality_control.bluebook` ships in the gem. It records that source on the hecksagon, attaches nothing and marks nothing bounded, and it comes first in the block so the binds after it can name the bluebook's aggregates. `:gem` is the only source it takes:

```ruby
Hecks.hecksagon("Widgets") { bluebook_from :vendor }  # ~> WiringError: bluebook_from :vendor — it takes only :gem
```

