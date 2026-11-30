import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const require = createRequire(
  new URL("../packages/typescript/package.json", import.meta.url)
);

const Ajv2020 = require("ajv/dist/2020");

export const registryPath = fileURLToPath(
  new URL("../packages/data/harnesses.json", import.meta.url)
);

export const registrySchema = JSON.parse(
  readFileSync(
    new URL("../packages/data/harnesses.schema.json", import.meta.url),
    "utf-8"
  )
);

const ajv = new Ajv2020({ allErrors: true });
const validate = ajv.compile(registrySchema);

export const identifierErrors = (harnesses) => {
  const owners = new Map();
  const errors = [];

  for (const harness of harnesses) {
    for (const identifier of [harness.key, ...harness.aliases]) {
      const normalized = identifier.trim().toLowerCase();
      const owner = owners.get(normalized);

      if (owner && owner !== harness) {
        errors.push(
          `Identifier ${JSON.stringify(identifier)} collides between ${owner.key} and ${harness.key}`
        );
      }

      owners.set(normalized, harness);
    }
  }

  return errors;
};

const isPackageRunner = ({ command, args }) =>
  ["npx", "bunx", "uvx"].includes(command) ||
  (command === "pnpm" && args[0] === "dlx");

const acpErrors = (harness, byKey) => {
  const errors = [];

  if (harness.acp?.adapter !== undefined) {
    const target = byKey.get(harness.acp.adapter);

    if (
      target === harness ||
      target?.acp?.status !== "supported" ||
      !target.acp.launches
    ) {
      errors.push(
        `${harness.key}.acp.adapter must reference a different registry key with a supported direct ACP launch`
      );
    }
  }

  for (const field of ["launches", "installedLaunches"]) {
    const launches = harness.acp?.[field] ?? [];
    const platforms = new Set();

    for (const launch of launches) {
      if (launches.length > 1 && !launch.platforms) {
        errors.push(
          `${harness.key}.acp.${field} must specify platforms when there is more than one launch`
        );
      }

      for (const platform of launch.platforms ?? []) {
        if (platforms.has(platform)) {
          errors.push(
            `${harness.key}.acp.${field} has overlapping platform ${platform}`
          );
        }

        platforms.add(platform);
      }

      if (field === "installedLaunches" && isPackageRunner(launch)) {
        errors.push(
          `${harness.key}.acp.installedLaunches must not use a package runner (${launch.command})`
        );
      }
    }
  }

  return errors;
};

// Detection evidence must have at most one owner for an exact template. Other
// harnesses may keep the same read/discovery location only as shared.
const sharedOwnershipErrors = (harnesses) => {
  const errors = [];
  const byTemplate = new Map();

  for (const harness of harnesses) {
    for (const entry of harness.paths) {
      if (!byTemplate.has(entry.template)) {
        byTemplate.set(entry.template, []);
      }

      byTemplate.get(entry.template).push({ entry, harness });
    }
  }

  for (const [template, uses] of byTemplate) {
    const harnessKeys = [...new Set(uses.map((use) => use.harness.key))];

    if (harnessKeys.length <= 1) {
      continue;
    }

    const unsharedOwners = [
      ...new Set(
        uses
          .filter((use) => use.entry.shared !== true)
          .map((use) => use.harness.key)
      ),
    ];

    if (unsharedOwners.length > 1) {
      errors.push(
        `Template ${JSON.stringify(template)} is unshared detection evidence in multiple harnesses (${unsharedOwners.join(", ")}); mark it shared on all but at most one owner`
      );
    }
  }

  return errors;
};

export const validateRegistry = (registry) => {
  if (!validate(registry)) {
    return validate.errors.map(
      (error) =>
        `${error.instancePath || "/"} ${ajv.errorsText([error], { dataVar: "registry" })}`
    );
  }

  const errors = identifierErrors(registry.harnesses);

  errors.push(...sharedOwnershipErrors(registry.harnesses));

  const checkIds = (entries, label, field = "id") => {
    const seen = new Set();

    for (const entry of entries) {
      if (seen.has(entry[field])) {
        errors.push(
          `${label}: duplicate ${field} ${JSON.stringify(entry[field])}`
        );
      }

      seen.add(entry[field]);
    }
  };

  const byKey = new Map(
    registry.harnesses.map((harness) => [harness.key, harness])
  );

  for (const harness of registry.harnesses) {
    errors.push(...acpErrors(harness, byKey));

    checkIds(harness.paths, `${harness.key}.paths`);
    checkIds(harness.roots || [], `${harness.key}.roots`, "name");

    for (const [area, scopes] of Object.entries(harness.support)) {
      for (const [scope, leaf] of Object.entries(scopes)) {
        checkIds(leaf.paths, `${harness.key}.support.${area}.${scope}.paths`);
      }
    }

    errors.push(
      ...agentsSkillsErrors(harness),
      ...mcpErrors(harness, checkIds)
    );
  }

  return errors;
};

const agentsSkillsTemplates = {
  // oxlint-disable-next-line no-template-curly-in-string -- registry path templates use literal ${VAR} placeholders
  global: "${HOME}/.agents/skills",
  // oxlint-disable-next-line no-template-curly-in-string -- registry path templates use literal ${VAR} placeholders
  local: "${CWD}/.agents/skills",
};

// A global skills path may use a derived home when it defaults to HOME.
const agentsSkillsErrors = (harness) => {
  const errors = [];

  for (const [scope, template] of Object.entries(agentsSkillsTemplates)) {
    const leaf = harness.support.agentsSkills[scope];
    const templates = new Set([template]);

    if (scope === "global") {
      for (const root of harness.roots ?? []) {
        if (root.env && !root.fallbackEnv && root.fallback === `\${HOME}`) {
          templates.add(`\${${root.name}}/.agents/skills`);
        }
      }
    }

    if (
      leaf.status === "supported" &&
      !leaf.paths.some((entry) => templates.has(entry.template))
    ) {
      errors.push(
        `${harness.key}.support.agentsSkills.${scope} is supported but does not list ${template}`
      );
    }
  }

  return errors;
};

const isLocalTemplate = (template) =>
  // oxlint-disable-next-line no-template-curly-in-string -- registry path templates use literal ${VAR} placeholders
  template === "${CWD}" || template.startsWith("${CWD}/");

const mcpErrors = (harness, checkIds) => {
  const { mcp, key } = harness;
  const errors = [];

  for (const scope of ["global", "local"]) {
    checkIds(mcp[scope].paths, `${key}.mcp.${scope}.paths`);
  }

  for (const scope of ["global", "local"]) {
    const leaf = mcp[scope];

    for (const entry of leaf.paths) {
      if (isLocalTemplate(entry.template) !== (scope === "local")) {
        errors.push(
          `${key}.mcp.${scope}.paths ${entry.id} must ${scope === "local" ? "" : "not "}be anchored at \${CWD}`
        );
      }
    }

    if (leaf.format !== undefined && mcp.serverFormat === undefined) {
      errors.push(
        `${key}.mcp.serverFormat is required when mcp.${scope} has a config file format`
      );
    }
  }

  const format = mcp.serverFormat;

  if (format !== undefined) {
    for (const transport of ["stdio", "http", "sse"]) {
      if (
        format[transport]?.type !== undefined &&
        format.typeField === undefined
      ) {
        errors.push(
          `${key}.mcp.serverFormat.${transport}.type requires serverFormat.typeField`
        );
      }
    }
  }

  return errors;
};

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) {
  try {
    const { values, positionals } = parseArgs({
      allowPositionals: true,
      options: { help: { type: "boolean" } },
    });

    if (values.help) {
      console.log(
        "Usage: node scripts/validate-registry.mjs [registry.json]\nValidate JSON Schema and registry identifier/path invariants. Defaults to the canonical registry."
      );
    } else {
      if (positionals.length > 1) {
        throw new Error(
          "Expected at most one registry JSON file. Use --help for usage."
        );
      }

      const filename = positionals[0] || registryPath;

      const errors = validateRegistry(
        JSON.parse(readFileSync(filename, "utf-8"))
      );

      if (errors.length) {
        throw new Error(errors.join("\n"));
      }

      console.log(`Registry valid: ${filename}`);
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
