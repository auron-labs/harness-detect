import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

import { registryPath } from "./validate-registry.mjs";

const modelsDevUrl = "https://models.dev/api.json";
const devinModelsUrl = "https://docs.devin.ai/desktop/models";

// Windsurf is now Devin Desktop and shares the Devin CLI's model catalog.
const devinHarnesses = ["devin-for-terminal", "windsurf"];

// Devin's List Models API needs a service-user key, but its models docs page
// embeds the same catalog (one row per plan tier) in the page source.
export const parseDevinModels = (html) => {
  const ids = new Set(
    Array.from(
      html.matchAll(/model_uid\\":`(?<id>[^`]+)`/gu),
      (match) => match.groups.id
    )
  );

  if (!ids.size) {
    throw new Error(
      `No model ids found in ${devinModelsUrl}; the page changed`
    );
  }

  return [...ids];
};

// Regenerates models.firstParty for every harness that names models.dev
// providers or has an entry in catalogs ({harnessKey: modelIds}). Other
// entries are maintained by hand.
export const syncModels = (registry, providers, catalogs = {}) => {
  const missing = [];

  for (const { key, models } of registry.harnesses) {
    if (!models.modelsDev && !catalogs[key]) {
      continue;
    }

    const ids = new Set(catalogs[key]);

    for (const providerId of models.modelsDev ?? []) {
      const provider = providers[providerId];

      if (!provider) {
        missing.push(`${key}: ${providerId}`);
        continue;
      }

      for (const modelId of Object.keys(provider.models)) {
        ids.add(modelId);
      }
    }

    models.firstParty = [...ids].toSorted();
  }

  if (missing.length) {
    throw new Error(`Unknown models.dev provider(s): ${missing.join(", ")}`);
  }

  return registry;
};

const fetchText = async (url) => {
  const response = await fetch(url);

  if (!response.ok) {
    throw new Error(`GET ${url} failed: ${response.status}`);
  }

  return response.text();
};

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) {
  try {
    const providers = JSON.parse(await fetchText(modelsDevUrl));
    const devinModels = parseDevinModels(await fetchText(devinModelsUrl));

    const catalogs = Object.fromEntries(
      devinHarnesses.map((key) => [key, devinModels])
    );

    const registry = syncModels(
      JSON.parse(readFileSync(registryPath, "utf-8")),
      providers,
      catalogs
    );

    writeFileSync(registryPath, `${JSON.stringify(registry, null, 2)}\n`);
    console.log(
      `Synced first-party models from ${modelsDevUrl} and ${devinModelsUrl}`
    );
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
