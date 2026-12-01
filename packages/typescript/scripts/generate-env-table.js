import fs from "node:fs";

const REGISTRY_URL = new URL("../../data/harnesses.json", import.meta.url);

const formatFallback = (root) => {
  if (root.use && root.fallback) {
    return `\`${root.use}\` (use) or \`${root.fallback}\``;
  }

  if (root.fallback) {
    return `\`${root.fallback}\``;
  }

  return "(empty — path resolves to null)";
};

const generateEnvTable = () => {
  const registry = JSON.parse(fs.readFileSync(REGISTRY_URL, "utf-8"));

  const rows = [];

  for (const harness of registry.harnesses) {
    for (const root of harness.roots || []) {
      rows.push({
        key: harness.key,
        env: root.env ? `\`${root.env}\`` : "—",
        gate: root.overrideWhen ? `\`${root.overrideWhen}\` present` : "—",
        name: `\`${root.name}\``,
        fallback: formatFallback(root),
      });
    }
  }

  rows.sort((a, b) => a.key.localeCompare(b.key));

  const lines = [
    "| Harness key | Override env var | Override gate | Derived root | Default fallback |",
    "|---|---|---|---|---|",
  ];

  for (const row of rows) {
    lines.push(
      `| \`${row.key}\` | ${row.env} | ${row.gate} | ${row.name} | ${row.fallback} |`
    );
  }

  return lines.join("\n");
};

if (import.meta.url === `file://${process.argv[1]}`) {
  process.stdout.write(`${generateEnvTable()}\n`);
}

export { generateEnvTable };
