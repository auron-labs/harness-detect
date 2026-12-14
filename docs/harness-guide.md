# Harness registry guide

Agent-facing instructions for adding or editing harnesses in `harness-detect`. For the user-facing documentation map, start at `docs/index.md`. Keep `docs/configuration.md`, `docs/testing.md`, `docs/troubleshooting.md`, and `docs/maintainers.md` aligned when a registry change affects documented counts, commands, schema behavior, validation, or troubleshooting guidance.

## Triage a harness request

1. **Check for overlap.** Search the registry by key, aliases, and upstream URL, then check open PRs. Extend an existing entry rather than adding a duplicate. Confirm which product, distribution, and version the issue refers to.
2. **Rank the request.** Favor actively maintained, runnable local harnesses that matter to downstream users. Use releases, install channels, and adoption as signals, not as substitutes for evidence. A library, legacy project, or wrapper with no distinguishable local footprint needs more research before it is ready.
3. **Prove the detection signal.** Verify the published release and link to exact upstream evidence for each executable, path, override, and platform. Look for executable-name collisions and paths shared with other tools. A product-owned config file can be a better signal than a bare executable; if the registry cannot distinguish the products, defer rather than guessing.
4. **Implement and verify.** Follow the registry workflow below. Use the existing hermetic smoke coverage for ordinary signals and add shared parity cases for new overrides, platform restrictions, project paths, or plausible false positives. Do not run the detected binary or read credential contents to establish installation.
5. **Hand off a focused PR.** Link each issue, name the verified release and platforms, explain what is deliberately not detected, and include the refresh, check, and fixture results. Keep unsupported or unverified surfaces explicit. For a batch, parallelize upstream evidence gathering and let one integrator update the shared registry, fixtures, and generated outputs.

## 1. Canonical file first

The canonical registry is:

- `packages/data/harnesses.json`

The package copies are derived outputs that must stay byte-for-byte aligned with the canonical registry:

- `packages/typescript/data/harnesses.json`
- `packages/golang/harnessdetect/data/harnesses.json`
- `packages/rust/data/harnesses.json`
- `packages/python/src/harness_detect/data/harnesses.json`

**Edit only `packages/data/harnesses.json`.** Do not make semantic changes in a package copy. Use the documented sync/copy workflow to refresh derived copies; CI runs the read-only drift check before pack.

## 2. Required edit flow

From the repo root:

1. For a new harness, optionally print a draft:

   ```sh
   mise run harness:new -- example-harness "Example Harness" --alias example-alias
   ```

   This does not edit the registry. It rejects existing keys/aliases and fills all support leaves with `unknown`. Add verified detection, sources, and installations before inserting the draft into `packages/data/harnesses.json`. For updates, edit the existing entry and preserve its key.

2. Edit only `packages/data/harnesses.json`, then validate, sync, and generate:

   ```sh
   mise run harness:refresh
   ```

3. Run the required checks and review the printed registry summary:

   ```sh
   mise run harness:check
   ```

Install TypeScript dev dependencies first; the shared validator uses Ajv. See [the maintainer workflow](./maintainers.md#after-editing-the-registry) for setup, the full check scope, individual commands, and summary options. Use `mise run registry:validate` for a fast schema/semantic check and `mise run harness:summary -- --base <git-ref>` for a committed branch diff. Docs freshness checks are read-only and accept correctly regenerated, uncommitted content. Use `mise run verify` for broader release verification.

## 3. Evidence requirements

Every added or changed detection rule needs source evidence.

- Add at least one URL in `sources` for every executable, path, root override, or platform-specific rule you add or change.
- Prefer first-party docs, official repos, or vendor docs over blog posts.
- Prefer documented config/state/install paths over guesses.
- If a path cannot be verified, omit it.
- Keep evidence current enough that a reviewer can trace each rule back to a source.

For `support` metadata, gather evidence per surface and per scope:

- Check first-party docs for documented global config, local project files, skills/prompts, commands, agents, shared `.agents/skills` discovery, MCP configuration, and the current upstream version.
- Use registry `support.*.*` leaves as the scouting source of truth: after verifying official docs or upstream source, update that leaf's `status`, `paths`, `sources`, `confidence`, and optional `notes` directly in `packages/data/harnesses.json`.
- Land support scouting incrementally when needed: prioritize the highest-use harnesses first, improve evidence quality in place, and leave the remaining unknowns explicit instead of blocking on full-matrix completion.
- If docs are incomplete, use upstream repository/source evidence before using `observed` or `inferred` confidence.
- Record support paths separately for `global` and `local`; do not collapse a `${HOME}` path and a `${CWD}` path into one mixed leaf.
- Treat `local` as workspace/project support rooted at `${CWD}`.
- Regenerate [docs/support-matrix.md](./support-matrix.md) when the support story materially changes; it is generated from registry `support` data rather than maintained by hand.
- Track scouting progress from the generated matrix output itself: count the remaining `unknown` leaves from `node scripts/generate-support-matrix.mjs --summary` (or the totals printed at the top of `docs/support-matrix.md`) instead of maintaining a separate checklist.

## 4. Entry checklist

Each harness entry must keep the schema shape expected by every package implementation.

Required fields on every harness entry:

- `key`
- `name`
- `version` (upstream version the data was verified against, or `unknown`)
- `aliases`
- `executables`
- `paths`
- `env`
- `sources`
- `installations`
- `support`
- `mcp` (explicit even when every field is `unknown`)

Optional but supported when needed:

- `roots`
- `acp` (populate explicitly for new entries, even when status is `unknown`)

Checklist:

- `key` stays stable, lowercase, and hyphenated as needed. **Never rename an existing key.**
- `aliases`, `executables`, `paths`, and `env` must still exist even when empty.
- `installations` must still exist even when the metadata is minimal.
- Each `paths[]` item must include `id`, `category`, `kind`, and `template`; add `shared: true` when the entry is intentionally kept as detection data even though the harness only reads or discovers a location owned by another product or shared convention.
- Use `category` values that match the schema: `install`, `config`, `state`, `cache`, `project`.
- Use `kind` values that match the schema: `file` or `dir`.
- Add `platforms` only when the rule is truly platform-specific and you have evidence.
- `support` must include `config`, `skills`, `commands`, `agents`, and `agentsSkills`; each of those must include both `global` and `local`.
- Treat `local` support as project/workspace-scoped support rooted at `${CWD}`. In user-facing wording, call this local/project support.
- Every `support.*.*` leaf must include `status`, `paths`, `sources`, and `confidence`; `notes` is optional.
- Support `status` must be one of `supported`, `unsupported`, `unknown`.
- Support `confidence` must be one of `official`, `source`, `observed`, `inferred`, `unknown`.
- Support path entries reuse the existing path vocabulary where possible: `id`, `kind`, `template`, optional `platforms`, optional `description`.
- Support and MCP templates are resolved by consumers with `resolveHarnessTemplate` (`ResolveHarnessTemplate`, `resolve_harness_template`), which knows only built-in variables, the caller's environment, and the entry's own `roots`. Give a location with a default and an override a root with `env` and `fallback`, even when no detection path uses it.
- Unknown support data must be explicit: prefer `status: "unknown"`, `confidence: "unknown"`, and empty `paths` / `sources` arrays instead of partial or omitted leaves.
- Keep top-level registry `version` at `1`. The per-harness `version` string is different: set it to the upstream release you verified against (no leading `v`) and update it whenever you re-verify the entry.
- `support.agentsSkills` covers only the shared `.agents/skills` directory, read by default. Supported leaves list `${HOME}/.agents/skills` (global) or `${CWD}/.agents/skills` (local). A documented override can replace `${HOME}` in the global path with a derived root that defaults to `${HOME}`. Opt-in discovery is `unsupported` with a note.
- `mcp.mcpJson` covers only the project-root `.mcp.json`; vendor files such as `.cursor/mcp.json` belong in `mcp.local.paths`. Supported scopes with paths need `format` and `keyPath`, and the entry needs a `serverFormat` taken from the docs' own stdio and remote examples. See [MCP metadata](./configuration.md#mcp-metadata-mcp).
- Do not add shared paths (`.mcp.json`, `AGENTS.md`, `.agents/...`, `.claude/skills`) as unqualified detection evidence; they are read by many products and cause false positives. Prefer recording them in `support` or `mcp`. If a read-only discovery location is intentionally kept in detection `paths` for resolved-path consumers, mark it `shared: true` so it stays in `paths` with `exists` but cannot enter `matchedPaths`, `reasons`, or installed status.
- Keep contributor-facing support documentation aligned across `docs/api.md`, `docs/configuration.md`, and `docs/support-matrix.md`.
- After editing `support`, regenerate `docs/support-matrix.md` and run `mise run docs:check` so stale generated docs fail locally before CI.
- When upgrading a leaf from `unknown`, prefer the evidence order official docs first, then upstream source, then observed installs; leave the leaf `unknown` if none of those produce defensible evidence.

## 5. Env root guidance

When a harness documents an env var that relocates its config/data/state root, model that with `roots[]` first, then reference the derived root from `paths[]`.

Preferred pattern:

```json
{
  "roots": [
    {
      "name": "CODEX_ROOT",
      "env": "CODEX_HOME",
      "fallback": "${HOME}/.codex"
    }
  ],
  "paths": [
    {
      "id": "config",
      "category": "config",
      "kind": "file",
      "template": "${CODEX_ROOT}/config.toml"
    }
  ]
}
```

Rules:

- Prefer derived roots like `${CODEX_ROOT}` or `${GEMINI_ROOT}` over repeating raw `${HOME}/...` templates.
- Use `use` when the documented override needs transformation before becoming the effective root. Use `fallbackEnv` when an upstream primary override falls back to a legacy environment variable before the static fallback.
- Use `overrideWhen` when upstream honors overrides only under a feature-flag variable. The gate checks presence, not truthiness: an empty flag value still enables the override chain, while an absent flag makes the root resolve its static `fallback`.
- Keep `env[]` descriptions in sync with any root overrides and gates you model.
- Do not add env vars to `env[]` unless they are real, documented variables.

## 6. Source URL expectations

`sources[]` is not filler. It should explain why the rule exists.

- Include the exact doc or repo URL that supports the path, executable name, or env-root override.
- When one source does not cover everything, include multiple URLs.
- Keep the URLs stable and readable; prefer canonical docs over search results.
- Do not remove an existing source unless the rule it supports is removed or replaced with better evidence.

### Support sources and confidence

- `official` means first-party product/docs explicitly document the support surface.
- `source` means upstream source/repository evidence supports it even if docs do not.
- `observed` means the path/surface was reproduced from a real installation.
- `inferred` means the conclusion is reasoned from nearby evidence and should be used sparingly.
- `unknown` means the registry contract is being filled in but confidence is not established yet.
- When a support surface is still `unknown`, prefer empty `sources` over weak guesses; add a short `notes` caveat only when it helps explain what remains unverified.
- Every non-`unknown` support status requires evidence URLs and a non-`unknown` confidence. Keep unverified claims `unknown` when no defensible source exists.

## 7. Platform caveats

- Use `platforms` only for truly OS-specific paths or install locations.
- Avoid assuming macOS/Linux/Windows parity unless the source says so.
- Do not encode `.exe` or app-bundle-specific paths unless they are documented and intentionally platform-gated.
- Prefer project-relative paths like `${CWD}/...` only for documented per-project state/config.
- For `support.local`, `${CWD}` is the default workspace/project root anchor.
- The local smoke test is hermetic and may skip harnesses that are not fixtureable on the current platform; that is normal.

## 8. What not to change

Do **not**:

- edit `packages/typescript/data/harnesses.json` directly
- edit `packages/golang/harnessdetect/data/harnesses.json` directly
- rename an existing `key`
- replace a documented root override with a hardcoded `${HOME}/...` path
- add guessed paths with no evidence URL
- add package-specific behavior when a data-only registry edit is sufficient
- remove required fields because a harness does not use them

## 9. Quick example workflow

1. Pick one `support.*.*` leaf (or one harness's set of leaves) that is still `unknown` in `packages/data/harnesses.json` / `docs/support-matrix.md`.
2. Verify official docs first, then upstream source if needed.
3. Update the registry leaf with `status`, `paths`, `sources`, `confidence`, and any short `notes` that explain caveats.
4. If the harness has a documented root override, model it with `roots[]` and reference that root from `paths[]`.
5. Run:

   ```sh
   mise run harness:refresh
   node scripts/generate-support-matrix.mjs --summary
   mise run harness:check
   ```

6. Use the printed `supported` / `unsupported` / `unknown` totals as the live scouting progress report; do not maintain a parallel checklist.

This is the canonical-first workflow. If you follow it, you do not need to guess which registry file is authoritative.

## Finding and updating ACP records

ACP records describe the agent/server side of Agent Client Protocol. They live at `harness.acp` in the canonical registry, independently of file-location `support`. Use `getHarnessAcp` / `listHarnessAcp` in TypeScript, `GetHarnessACP` / `ListHarnessACP` in Go, or `get_harness_acp` / `list_harness_acp` in Rust and Python. Getters accept a harness key or alias and return `{key, name, acp}`; list APIs include adapters and entries with unknown support. A known harness with omitted metadata reads as `unknown`; an unknown harness key is a lookup error.

From the repository root, inspect Codex's adapter and the launch for this OS without installing or executing an agent:

```sh
node --input-type=module <<'JS'
import { getHarnessAcp, listHarnesses } from './packages/typescript/src/index.js';
const host = getHarnessAcp('codex');
const owner = host.acp.adapter ? getHarnessAcp(host.acp.adapter) : host;
const launch = owner.acp.launches?.find(
  item => !item.platforms || item.platforms.includes(process.platform)
);
const definition = listHarnesses().find(item => item.key === owner.key);
console.log({ host, owner, launch, installations: definition.installations, env: definition.env });
JS
```

To list the agents that can be launched on a machine without fetching packages, use `detectInstalledAcpLaunches` (TypeScript), `DetectInstalledACPLaunches` (Go), or `detect_installed_acp_launches` (Rust and Python). It returns absolute command paths and argv for supported, non-adapter entries whose launch for the current platform resolves on `PATH`. See [the API reference](api.md#detectinstalledacplaunchesoptions).

Interpret and maintain the records as follows:

- Check `status` before using a launch. `supported` has either a nonempty `launches` list or one `adapter` key. `unknown` and `unsupported` have neither. No matching platform means no recorded launch for that platform.
- Add `installedLaunches` when upstream documentation or the package manifest confirms that a binary already on `PATH` serves ACP. It uses the same shape and platform rules as `launches`, must not use a package runner, and requires `launches`. Without it, only `launches` that avoid package runners are returned by the installed-launch API. Use `installedLaunches: []` for a launch that pairs a generic interpreter with a relative path (`aider-acp`), so it is never reported as installed.
- Follow an adapter by its exact registry key once. Adapter chains are invalid. Examples are `codex` → `codex-acp` and `claude-code` → `claude-agent-acp`. The target owns launch commands and installation requirements; the host's detection result does not establish that its adapter is installed.
- Read `acp.notes` on both records and the launch owner's `installations` and `env`. These document separate or bundled CLIs, provider authentication, optional dependencies, and working directories. Preserve argv boundaries; these are literal arguments, not shell commands or expandable templates.
- Multiple launches must have explicit, non-overlapping `platforms` using `darwin`, `linux`, `win32`, or another schema-approved value. Antigravity's Linux, macOS, and Windows recipes differ. Do not reuse the first launch on every platform or treat an OS restriction as an architecture guarantee.
- Source-only adapters may lack an unambiguous detection signal. `aider-acp` records `node dist/index.js` with a required built-checkout working directory; callers can instead configure the absolute script path. Its empty `executables` and `paths`, plus `installedLaunches: []`, deliberately prevent false installation claims. Do not use `node`, `npx`, or a generic `dist/index.js` as detection evidence.
- Research the exact registered product using upstream documentation, source, and ACP distribution manifests. Client-only integration, an RFC, a similarly named product, or absence from the ACP registry does not establish agent-side support or explicit non-support. For example, `warp-acp` requires the separate Warp Agent CLI; the `warp` key detects Warp Terminal and remains unknown.
- Record HTTPS evidence in `acp.sources`, its `confidence`, and material caveats in `acp.notes`. Keep unresolved results explicitly `unknown`. Only use `unsupported` with evidence. Pinned runner versions are verified recipes, not inferred minimum supported versions.
- Add adapters as ordinary registry entries with verified detection signals where available, installation metadata, and explicit support leaves. A documented source-only adapter can have no detection signals if its notes explain the limitation. Never invent a portable install path.

Use the same canonical edit, `mise run harness:refresh`, and `mise run harness:check` workflow as other registry changes. The APIs only return metadata: they do not launch agents, install dependencies, authenticate, or verify an ACP handshake. See the [schema reference](configuration.md#acp-metadata-acp) and [API reference](api.md#getharnessacpinput-and-listharnessacp).

## Finding and updating MCP records

MCP records describe a harness as an MCP client. They live at `harness.mcp` in the canonical registry and never affect detection. Use `getHarnessMcp` / `listHarnessMcp` in TypeScript, `GetHarnessMCP` / `ListHarnessMCP` in Go, or `get_harness_mcp` / `list_harness_mcp` in Rust and Python. To write servers from a project `.mcp.json` into a harness's own config, call `translateMcpJson` (`TranslateMCPJSON`, `translate_mcp_json`) and merge the returned `config` into one of the scope's `paths` with your own JSON/TOML/YAML writer. Resolve that path's template with `resolveHarnessTemplate` (`ResolveHarnessTemplate`, `resolve_harness_template`):

```sh
node --input-type=module <<'JS'
import { getHarnessMcp, resolveHarnessTemplate, translateMcpJson } from './packages/typescript/src/index.js';
const { mcp } = getHarnessMcp('gemini-cli');
console.log(mcp.mcpJson, mcp.local.paths.map((entry) => resolveHarnessTemplate('gemini-cli', entry.template)), mcp.local.keyPath);
const doc = { mcpServers: { docs: { type: 'http', url: 'https://example.com/mcp' } } };
console.log(JSON.stringify(translateMcpJson('gemini-cli', doc).config));
// {"mcpServers":{"docs":{"httpUrl":"https://example.com/mcp"}}}
JS
```

When researching or updating a record:

- `status` is about MCP client support at all; `mcpJson` is only about the project-root `.mcp.json` read by default.
- Model the harness's native files in `global` / `local` with `format` and `keyPath`. Keep paths that need a different format or key path out of the scope and mention them in `notes`.
- Derive `serverFormat` from the docs' own stdio and remote examples: field names, transport `type` values, argv-array commands, and `map` versus `array` containers. Omit transports, `env`, or `headers` the harness cannot express; translation then skips such servers instead of silently dropping fields.
- ACP adapter records normally keep MCP `unknown`, because their MCP servers come from the ACP client per session.
- Any new `serverFormat` behavior must be added to every package and exercised by `testdata/package-parity-cases.json`; the `translate-probe-every-harness` case already runs a probe document through every harness and scope.

## Finding and updating first-party model records

`harness.models` lists the models the company behind the harness hosts: its own models plus any third-party models it serves through its own account or subscription. Bring-your-own-key providers do not count. Use `getHarnessModels` / `listHarnessModels` (`GetHarnessModels` / `ListHarnessModels`, `get_harness_models` / `list_harness_models`).

- If the vendor is a [models.dev](https://models.dev) provider (for example `anthropic`, `github-copilot`, `opencode`), set `modelsDev` to its provider ids and run `mise run models:sync` (it also syncs the package registry copies). Never hand-edit a synced `firstParty` list. Match providers by checking the provider's docs, not by name alone: many models.dev providers are third-party gateways.
- Devin for Terminal and Windsurf are generated from the catalog embedded in [Devin's models docs page](https://docs.devin.ai/desktop/models), because Devin's List Models API needs a service-user key. `parseDevinModels` in `scripts/sync-models.mjs` fails the sync if the page format changes.
- Otherwise maintain `firstParty` by hand from the vendor's docs, with `sources` and `confidence`. Prefer adding the provider upstream to models.dev, then switch the entry to `modelsDev`.
- Harnesses that only accept user-supplied keys are `unsupported` with a source. Leave an entry `unknown` when the evidence is unclear, and say why in `notes`.
