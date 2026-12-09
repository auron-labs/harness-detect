# @auron-labs/harness-detect

Detect installed LLM harnesses and resolve their config/state paths from a curated JSON registry. The package is dependency-free and targets Node.js 18+.

This is the TypeScript package in a multi-language monorepo that also includes Go, Rust, and Python ports.

## Installation

```sh
bun add @auron-labs/harness-detect
```

Supported distribution targets are npm (`@auron-labs/harness-detect`), Go modules (`github.com/auron-labs/harness-detect/packages/golang/harnessdetect`, released by `packages/golang/vX.Y.Z` tags), crates.io (`harness-detect`), and PyPI (`harness-detect`). Before the first public release for an ecosystem, these install commands are the intended consumer coordinates and may not resolve yet.

## Quick usage

```js
import { checkHarness, detectHarnesses } from "@auron-labs/harness-detect";

const installed = detectHarnesses().filter((result) => result.installed);
const claude = checkHarness("claude-code");

console.log(installed.map((result) => result.key));
console.log(claude.installed, claude.reasons, claude.matchedPaths);
```

## Detection semantics

A harness counts as installed when either of these is true:

- a matching executable is found on `PATH`
- one or more owned config, state, cache, install, or project paths exist

Paths marked `shared: true` are read/discovery locations owned by another tool or shared by convention. They remain in the resolved `paths` result with accurate `exists` values, but they are excluded from `matchedPaths` and `reasons` and are not installation evidence.

## Exported APIs

- `getRawHarnessData()` returns the full registry object and is the preferred raw-registry API.
- `getHarnessMatrix()` is a backwards-compatible alias for `getRawHarnessData()`.
- `listHarnesses()` returns the registry's `harnesses` array.
- `getHarnessAcp` returns ACP metadata for one harness key or alias.
- `listHarnessAcp` returns ACP metadata for every harness; absent metadata is `unknown`.
- `getHarnessMcp(input)` returns MCP metadata for one harness key or alias: whether it supports MCP, whether it reads the project-root `.mcp.json`, and its global/local config files, file format, and server key path.
- `listHarnessMcp()` returns MCP metadata for every harness.
- `getHarnessModels(input)` returns the first-party models the company behind the harness hosts (`status`, `firstParty` ids, and the `modelsDev` provider ids the list is generated from) for one harness key or alias; `listHarnessModels()` returns them for every harness.
- `translateMcpJson(input, mcpJson, { scope? })` translates a `.mcp.json` document (object or JSON text) into the harness's native server entries for `scope` (`"local"` by default). It returns `format`, `keyPath`, `servers`, `config` (servers nested under `keyPath`), and `skipped` servers the native format cannot represent. Nothing is read or written.
- `detectInstalledAcpLaunches(options?)` lists ACP agents launchable from installed binaries, as absolute `command` paths with `args`.
- `getHarnessSupport` returns support metadata for one harness key or alias.
- `listHarnessSupport()` returns support metadata for every harness.
- `resolveHarnessTemplate(input, template, options?)` resolves a registry path template, such as a support or MCP path like `${CLAUDE_ROOT}/skills`, to a concrete path using the harness's roots and the same `{ env, cwd }` options as `checkHarness`. It returns `null` when a placeholder cannot be resolved and does not check the disk.
- `checkHarness(input, options?)` checks one harness key or alias and returns resolved paths, matches, and reasons.
- `detectHarnesses(options?)` checks every registry entry and returns all results.
- `detectInstalledHarnesses(options?)` returns only installed results.

Both `checkHarness()`, `detectHarnesses()`, and `detectInstalledHarnesses()` accept optional `{ env, cwd }` overrides for path resolution.

## Exported data registry

The preferred programmatic raw-registry API is `getRawHarnessData()`. The package also keeps the `@auron-labs/harness-detect/data` JSON export for direct registry access.

```js
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const harnesses = require("@auron-labs/harness-detect/data");

console.log(harnesses.version);
console.log(harnesses.harnesses.length);
```

The package exports its local copy at `data/harnesses.json`, and the canonical monorepo source of truth lives at `packages/data/harnesses.json`. Each entry includes executables, path templates, environment variable notes, and source URLs used to curate the metadata.

## Development commands

See [../../docs/maintainers.md](../../docs/maintainers.md) for the full command reference, smoke test details, and the registry editing procedure.

Related guides:

- Harness registry workflow: [../../docs/harness-guide.md](../../docs/harness-guide.md)
- Package parity/API contract: [../../docs/package-guide.md](../../docs/package-guide.md)

When editing registry data, update `packages/data/harnesses.json`, run `mise run registry:sync`, then `mise run registry:check`. CI uses the read-only `registry:check` step; the `./data` export remains supported for existing consumers.

## Support and contribution docs

- Security reporting: [../../SECURITY.md](../../SECURITY.md)
- Support expectations: [../../SUPPORT.md](../../SUPPORT.md)
- Contribution and registry evidence requirements: [../../CONTRIBUTING.md](../../CONTRIBUTING.md)

ACP metadata describes local stdio launches and optional adapter registry keys, independently of file-location support. Read `acp.status`, follow `acp.adapter` when present, and select a platform-matching recipe from `acp.launches`. Read the owner's installation requirements and notes before launching. See the [ACP contract](../../docs/configuration.md#acp-metadata-acp) for the optional stored shape and adapter lookup rules.
