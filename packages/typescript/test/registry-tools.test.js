import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { scaffoldHarness } from "../../../scripts/scaffold-harness.mjs";
import { summarizeHarnessChanges } from "../../../scripts/summarize-harness-changes.mjs";
import { parseDevinModels, syncModels } from "../../../scripts/sync-models.mjs";
import {
  registryPath,
  validateRegistry,
} from "../../../scripts/validate-registry.mjs";
import { runSmoke } from "../scripts/smoke-fixtures.js";
import { checkHarness, listHarnesses } from "../src/index.js";

const repoRoot = fileURLToPath(new URL("../../..", import.meta.url));
const registry = JSON.parse(fs.readFileSync(registryPath, "utf-8"));

const minimal = () => ({
  harnesses: [
    {
      ...structuredClone(registry.harnesses[0]),
      acp: { status: "unknown", sources: [], confidence: "unknown" },
    },
  ],
  version: 1,
});

const cli = (script, args = []) =>
  spawnSync("node", [path.join(repoRoot, "scripts", script), ...args], {
    cwd: repoRoot,
    encoding: "utf-8",
  });

test("schema validation rejects invalid structure and evidence claims", () => {
  const cases = [
    [
      "missing installation evidence",
      (h) => {
        delete h.installations[0].url;
      },
      /url/u,
    ],
    [
      "unknown property",
      (h) => {
        h.typo = true;
      },
      /additional properties/u,
    ],
    [
      "missing support category",
      (h) => {
        delete h.support.skills;
      },
      /skills/u,
    ],
    [
      "unsupported platform",
      (h) => {
        h.paths[0].platforms = ["plan9"];
      },
      /allowed values/u,
    ],
    [
      "non-boolean shared flag",
      (h) => {
        h.paths[0].shared = "yes";
      },
      /shared.*boolean/u,
    ],
    [
      "no detection signal",
      (h) => {
        h.paths = [];
        h.executables = [];
      },
      /fewer than 1/u,
    ],
    [
      "blank alias",
      (h) => {
        h.aliases = ["  "];
      },
      /pattern/u,
    ],
    [
      "support claim without evidence",
      (h) => {
        h.support.skills.global = {
          confidence: "unknown",
          paths: [],
          sources: [],
          status: "supported",
        };
      },
      /sources|confidence/u,
    ],
    [
      "unsupported claim without evidence",
      (h) => {
        h.support.skills.global = {
          confidence: "unknown",
          paths: [],
          sources: [],
          status: "unsupported",
        };
      },
      /sources|confidence/u,
    ],
    [
      "supported models without a first-party list",
      (h) => {
        delete h.models.firstParty;
      },
      /firstParty/u,
    ],
    [
      "first-party models on an unknown record",
      (h) => {
        h.models = {
          confidence: "unknown",
          firstParty: ["example"],
          sources: [],
          status: "unknown",
        };
      },
      /must NOT be valid/u,
    ],
  ];

  for (const [name, mutate, pattern] of cases) {
    const candidate = minimal();
    mutate(candidate.harnesses[0]);
    assert.match(validateRegistry(candidate).join("\n"), pattern, name);
  }
});

test("semantic validation rejects ambiguous lookup and repeated path/root IDs", () => {
  const candidate = minimal();
  const [first] = candidate.harnesses;
  first.aliases.push(` ${first.key.toUpperCase()} `);
  assert.deepEqual(
    validateRegistry(candidate),
    [],
    "self aliases remain valid"
  );
  const second = structuredClone(first);
  second.key = "new-harness";
  candidate.harnesses.push(second);
  assert.match(validateRegistry(candidate).join("\n"), /collides/u);
  candidate.harnesses.pop();
  first.paths.push(structuredClone(first.paths[0]));
  first.roots.push(structuredClone(first.roots[0]));
  first.support.config.global.paths.push(
    structuredClone(first.support.config.global.paths[0])
  );
  const errors = validateRegistry(candidate).join("\n");
  assert.match(errors, /\.paths: duplicate id/u);
  assert.match(errors, /\.roots: duplicate name/u);
  assert.match(errors, /support.config.global.paths: duplicate id/u);
});

test("semantic validation requires one owner for duplicated detection templates", () => {
  const template = `\${HOME}/duplicated-skills`;

  const pathFor = (id, shared) => {
    const pathSpec = {
      id,
      category: "config",
      kind: "dir",
      template,
    };

    if (shared) {
      pathSpec.shared = true;
    }

    return pathSpec;
  };

  const errorsFor = (firstShared, secondShared) => {
    const candidate = minimal();
    const [first] = candidate.harnesses;
    first.paths = [pathFor("first-use", firstShared)];

    const second = structuredClone(first);
    second.key = "second-harness";
    second.aliases = [];
    second.paths = [pathFor("second-use", secondShared)];
    candidate.harnesses.push(second);

    return validateRegistry(candidate).filter((error) =>
      error.includes("duplicated-skills")
    );
  };

  assert.match(
    errorsFor(false, false).join("\n"),
    /unshared detection evidence in multiple harnesses/u
  );
  assert.deepEqual(
    errorsFor(true, true),
    [],
    "shared-only readers may use the same template"
  );
  assert.deepEqual(
    errorsFor(false, true),
    [],
    "one unshared owner may coexist with shared readers"
  );
  assert.deepEqual(
    errorsFor(true, false),
    [],
    "the unshared entry may belong to either single owner"
  );
});

test("global shared skills accept a derived home with the standard default", () => {
  const candidate = minimal();
  const [harness] = candidate.harnesses;

  const root = {
    env: "TEST_HOME_OVERRIDE",
    fallback: `\${HOME}`,
    name: "SHARED_SKILLS_HOME",
    use: `\${TEST_HOME_OVERRIDE}/external`,
  };

  harness.roots.push(root);
  harness.support.agentsSkills.global = {
    confidence: "source",
    paths: [
      {
        id: "global-agents-skills",
        kind: "dir",
        template: `\${SHARED_SKILLS_HOME}/.agents/skills`,
      },
    ],
    sources: ["https://example.com/skills"],
    status: "supported",
  };

  assert.deepEqual(validateRegistry(candidate), []);
  root.fallback = `\${HOME}/.vendor`;
  assert.match(
    validateRegistry(candidate).join("\n"),
    /support\.agentsSkills\.global/u
  );
});

test("validation CLI rejects malformed and invalid files without changing them", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "registry-cli-"));

  try {
    const filename = path.join(dir, "registry.json");

    for (const text of ["{", JSON.stringify({ harnesses: [], version: 1 })]) {
      fs.writeFileSync(filename, text);
      const result = cli("validate-registry.mjs", [filename]);
      assert.equal(result.status, 1);
      assert.ok(result.stderr.length);
      assert.equal(result.stdout, "");
      assert.equal(fs.readFileSync(filename, "utf-8"), text);
    }
  } finally {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

test("models sync regenerates first-party lists from models.dev providers", () => {
  const candidate = {
    harnesses: [
      {
        key: "a",
        models: {
          firstParty: ["stale"],
          modelsDev: ["p1", "p2"],
          status: "supported",
        },
      },
      { key: "b", models: { firstParty: ["manual"], status: "supported" } },
    ],
  };

  const providers = {
    p1: { models: { "z-model": {}, shared: {} } },
    p2: { models: { "a-model": {}, shared: {} } },
  };

  syncModels(candidate, providers);
  assert.deepEqual(candidate.harnesses[0].models.firstParty, [
    "a-model",
    "shared",
    "z-model",
  ]);
  assert.deepEqual(candidate.harnesses[1].models.firstParty, ["manual"]);
  syncModels(candidate, providers, { b: ["z-page", "a-page"] });
  assert.deepEqual(candidate.harnesses[1].models.firstParty, [
    "a-page",
    "z-page",
  ]);
  candidate.harnesses[0].models.modelsDev.push("gone");
  assert.throws(() => syncModels(candidate, providers), /a: gone/u);
});

test("Devin catalog parsing reads embedded model ids and rejects a changed page", () => {
  // Mirrors the page source: escaped JSON keys with template-literal values.
  const html =
    '[{\\"tier\\":`PRO`,\\"model_uid\\":`swe-2-1`,\\"label\\":`SWE-2.1`},' +
    '{\\"tier\\":`ENT`,\\"model_uid\\":`swe-2-1`},{\\"model_uid\\":`adaptive`}]';

  assert.deepEqual(parseDevinModels(html), ["swe-2-1", "adaptive"]);
  assert.throws(() => parseDevinModels("<html></html>"), /page changed/u);
});

test("scaffold emits an incomplete independent draft and rejects existing identifiers", () => {
  const draft = scaffoldHarness(
    registry,
    "example-harness",
    "Example Harness",
    ["example-alias"]
  );

  assert.deepEqual(draft.executables, []);
  assert.deepEqual(draft.sources, []);
  assert.deepEqual(draft.installations, []);
  assert.equal(Object.values(draft.support).flatMap(Object.values).length, 10);
  draft.support.config.global.paths.push({ id: "example" });
  assert.deepEqual(draft.support.skills.global.paths, []);
  assert.deepEqual(draft.support.config.local.paths, []);
  assert.throws(
    () => scaffoldHarness(registry, "codex", "Duplicate"),
    /collides/u
  );
  assert.throws(
    () => scaffoldHarness(registry, "new-harness", "Duplicate", [" CLAUDE "]),
    /collides/u
  );
  assert.throws(
    () => scaffoldHarness(registry, "CLAUDE", "Invalid"),
    /Key must/u
  );
  assert.throws(
    () => scaffoldHarness(registry, "new-harness", "  "),
    /non-empty/u
  );
  assert.throws(
    () => scaffoldHarness(registry, "new-harness", "Duplicate", ["x", " X "]),
    /unique/u
  );
  const before = fs.readFileSync(registryPath, "utf-8");

  const result = cli("scaffold-harness.mjs", [
    "example-harness",
    "Example Harness",
    "--alias",
    "example-alias",
  ]);

  assert.equal(result.status, 0, result.stderr);
  assert.equal(JSON.parse(result.stdout).key, "example-harness");
  assert.match(result.stderr, /Draft only/u);
  assert.equal(fs.readFileSync(registryPath, "utf-8"), before);
  assert.notEqual(
    cli("scaffold-harness.mjs", ["codex", "Duplicate"]).status,
    0
  );
});

test("change summary includes additions, removals, detection rules and support changes", () => {
  const before = minimal();
  const after = structuredClone(before);
  const [h] = after.harnesses;
  h.aliases.push("new-alias");
  h.executables.push("new-executable");
  h.paths[0].template = `\${HOME}/changed`;
  h.roots[0].fallback = `\${HOME}/changed-root`;
  h.support.config.global.status = "unknown";
  const summary = summarizeHarnessChanges(before, after);

  for (const field of [
    "aliases",
    "executables",
    "paths",
    "roots",
    "support.config.global",
  ]) {
    assert.ok(summary.includes(`- ${field}:`), field);
  }

  assert.ok(!summary.includes("- support.skills.global:"));
  assert.match(
    summarizeHarnessChanges({ harnesses: [], version: 1 }, after),
    /\(added\)/u
  );
  assert.match(
    summarizeHarnessChanges(before, { harnesses: [], version: 1 }),
    /\(removed\)/u
  );
  assert.match(
    summarizeHarnessChanges(before, before),
    /No harness registry changes/u
  );
  assert.equal(
    cli("summarize-harness-changes.mjs", ["--base", "HEAD"]).status,
    0
  );
  assert.notEqual(
    cli("summarize-harness-changes.mjs", [
      "--base",
      "missing-registry-test-ref",
    ]).status,
    0
  );
});

test("tool CLIs provide help and reject unknown flags", () => {
  for (const script of [
    "validate-registry.mjs",
    "scaffold-harness.mjs",
    "summarize-harness-changes.mjs",
  ]) {
    const result = cli(script, ["--help"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /Usage:/u);
    assert.equal(result.stderr, "");
    assert.notEqual(cli(script, ["--invalid-option"]).status, 0);
  }
});

test("smoke isolates every signal and catches a broken path-only resolver", () => {
  const codex = listHarnesses().find((h) => h.key === "codex");
  const report = runSmoke([codex, codex]);
  assert.equal(
    report.exercisedCount,
    2,
    "the repeated harness must start in a fresh tree"
  );
  assert.ok(
    report.scenarios.some((scenario) => scenario.executable === "codex")
  );
  assert.ok(report.scenarios.some((scenario) => scenario.pathId === "config"));
  assert.throws(
    () =>
      runSmoke([codex], (key, options) => {
        const result = checkHarness(key, options);

        return { ...result, installed: Boolean(result.executablePath) };
      }),
    /path-only detection must work/u
  );
  assert.throws(
    () =>
      runSmoke([codex], (key, options) => {
        const result = checkHarness(key, options);

        return { ...result, installed: result.matchedPaths.length > 0 };
      }),
    /executable-only detection must work/u
  );
});

test("stats checker rejects stale content without writing files or consulting Git", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "doc-stats-check-"));

  try {
    fs.mkdirSync(path.join(dir, "scripts"));
    fs.mkdirSync(path.join(dir, "packages", "typescript"), { recursive: true });
    fs.symlinkSync(
      path.join(repoRoot, "packages/typescript/node_modules"),
      path.join(dir, "packages/typescript/node_modules"),
      "junction"
    );
    fs.copyFileSync(
      path.join(repoRoot, "scripts/check-doc-stats.mjs"),
      path.join(dir, "scripts/check-doc-stats.mjs")
    );
    fs.writeFileSync(
      path.join(dir, "automd.config.mjs"),
      'export default { input: ["README.md"], generators: { example: { name: "example", generate: () => ({ contents: "fresh" }) } } };'
    );
    const filename = path.join(dir, "README.md");

    for (const content of ["fresh", "stale"]) {
      const text = `Uncommitted prose\n<!-- automd:example -->\n\n${content}\n\n<!-- /automd -->\n`;
      fs.writeFileSync(filename, text);

      const result = spawnSync(
        "node",
        [path.join(dir, "scripts/check-doc-stats.mjs")],
        { cwd: dir, encoding: "utf-8" }
      );

      assert.equal(result.status, content === "fresh" ? 0 : 1, result.stderr);
      assert.equal(fs.readFileSync(filename, "utf-8"), text);
    }
  } finally {
    fs.rmSync(dir, { force: true, recursive: true });
  }
});

const acpFixture = () =>
  JSON.parse(
    fs.readFileSync(
      new URL("../../../testdata/acp-registry.json", import.meta.url),
      "utf-8"
    )
  );

test("ACP schema accepts staged omission, direct argv launches and adapters", () => {
  assert.deepEqual(validateRegistry(acpFixture()), []);
  const sourceOnly = acpFixture();
  sourceOnly.harnesses[0].executables = [];
  sourceOnly.harnesses[0].paths = [];
  sourceOnly.harnesses[0].acp.notes = "Run from the built adapter checkout.";
  assert.deepEqual(validateRegistry(sourceOnly), []);
  delete sourceOnly.harnesses[0].acp.notes;
  assert.ok(
    validateRegistry(sourceOnly).length,
    "source-only records need setup notes"
  );
  const draft = scaffoldHarness(registry, "example-acp", "Example ACP");
  assert.deepEqual(draft.acp, {
    status: "unknown",
    sources: [],
    confidence: "unknown",
  });
  const before = acpFixture();
  const after = acpFixture();
  after.harnesses[0].acp.launches[0].args.push("--new");
  assert.match(summarizeHarnessChanges(before, after), /- acp:.*--new/u);
});

test("ACP installedLaunches require launches and reject package runners", () => {
  const withInstalled = (installedLaunches) => {
    const candidate = acpFixture();
    candidate.harnesses[0].acp.installedLaunches = installedLaunches;

    return candidate;
  };

  assert.deepEqual(
    validateRegistry(
      withInstalled([{ command: "example-agent", args: ["--acp"] }])
    ),
    []
  );

  for (const launch of [
    { command: "npx", args: ["-y", "example"] },
    { command: "bunx", args: ["example"] },
    { command: "uvx", args: ["example"] },
    { command: "pnpm", args: ["dlx", "example"] },
  ]) {
    assert.match(
      validateRegistry(withInstalled([launch])).join("\n"),
      /installedLaunches must not use a package runner/u,
      launch.command
    );
  }

  assert.deepEqual(
    validateRegistry(
      withInstalled([{ command: "pnpm", args: ["run", "acp"] }])
    ),
    []
  );
  assert.deepEqual(
    validateRegistry(withInstalled([])),
    [],
    "empty list opts out of installed detection"
  );
  const adapter = acpFixture();
  adapter.harnesses[2].acp.installedLaunches = [
    { command: "example-agent", args: [] },
  ];
  assert.ok(
    validateRegistry(adapter).length,
    "adapter records cannot declare installedLaunches"
  );
});

test("ACP validation rejects invalid claims, launch shapes and adapter targets", () => {
  const cases = [
    [
      "empty launches",
      (h) => {
        h.acp.launches = [];
      },
    ],
    [
      "ambiguous default",
      (h) => {
        delete h.acp.launches[0].platforms;
      },
    ],
    [
      "overlapping platforms",
      (h) => {
        h.acp.launches[1].platforms = ["linux"];
      },
    ],
    [
      "missing supported launch",
      (h) => {
        delete h.acp.launches;
      },
    ],
    [
      "both launch and adapter",
      (h) => {
        h.acp.adapter = "bridge";
      },
    ],
    [
      "unsupported launch",
      (h) => {
        h.acp.status = "unsupported";
      },
    ],
    [
      "unknown launch",
      (h) => {
        h.acp.status = "unknown";
      },
    ],
    [
      "missing evidence",
      (h) => {
        h.acp.sources = [];
      },
    ],
    [
      "unknown confidence",
      (h) => {
        h.acp.confidence = "unknown";
      },
    ],
    [
      "non-HTTPS evidence",
      (h) => {
        h.acp.sources = ["http://example.com"];
      },
    ],
    [
      "blank command",
      (h) => {
        h.acp.launches[0].command = " ";
      },
    ],
    [
      "missing argv",
      (h) => {
        delete h.acp.launches[0].args;
      },
    ],
    [
      "shell string argv",
      (h) => {
        h.acp.launches[0].args = "--acp";
      },
    ],
    [
      "nonstring argv",
      (h) => {
        h.acp.launches[0].args = [1];
      },
    ],
    [
      "empty platforms",
      (h) => {
        h.acp.launches[0].platforms = [];
      },
    ],
    [
      "duplicate platforms",
      (h) => {
        h.acp.launches[0].platforms = ["linux", "linux"];
      },
    ],
    [
      "invalid platform",
      (h) => {
        h.acp.launches[0].platforms = ["plan9"];
      },
    ],
    [
      "unknown property",
      (h) => {
        h.acp.transport = "stdio";
      },
    ],
  ];

  for (const [label, mutate] of cases) {
    const candidate = acpFixture();
    mutate(candidate.harnesses[0]);
    assert.ok(validateRegistry(candidate).length, label);
  }

  for (const adapter of [
    "absent",
    "bridge-alias",
    "host",
    "unknown",
    "unsupported",
    "missing",
  ]) {
    const candidate = acpFixture();
    candidate.harnesses[2].acp.adapter = adapter;
    assert.match(
      validateRegistry(candidate).join("\n"),
      /acp.adapter/u,
      adapter
    );
  }

  const chain = acpFixture();
  chain.harnesses[1].acp = { ...chain.harnesses[2].acp, adapter: "native" };
  assert.match(validateRegistry(chain).join("\n"), /host.acp.adapter/u);
  chain.harnesses[1].acp.adapter = "host";
  assert.match(validateRegistry(chain).join("\n"), /acp.adapter/u);

  for (const status of ["unsupported", "unknown"]) {
    const candidate = acpFixture();
    candidate.harnesses[2].acp.status = status;
    assert.ok(validateRegistry(candidate).length, `${status} adapter`);
  }

  const unsupported = acpFixture();
  unsupported.harnesses[3].acp.sources = [];
  assert.ok(validateRegistry(unsupported).length, "unsupported needs evidence");
});
