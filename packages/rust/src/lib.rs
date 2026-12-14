//! Detect installed LLM harnesses and resolve their config/state paths from an
//! embedded JSON registry.
//!
//! This is a Rust port of the `@auron-labs/harness-detect` TypeScript package and
//! the Go package at `github.com/auron-labs/harness-detect/packages/golang/harnessdetect`.
//! It shares
//! the same harness registry (`data/harnesses.json`) and exposes the same
//! public API surface, adapted to idiomatic Rust naming.
//!
//! Detection is data-driven: a harness counts as **installed** when a matching
//! executable is found on `PATH` **or** one or more of its known
//! config/state/cache/install/project paths exist on disk. All harness-specific
//! behavior lives in the registry JSON; this crate contains no harness-specific
//! code paths.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// The raw embedded registry JSON, compiled into the binary via `include_str!`.
/// Kept as a private constant so the sync test can compare it against the
/// canonical `packages/data/harnesses.json`.
static MATRIX_JSON: &str = include_str!("../data/harnesses.json");

static MATRIX: OnceLock<HarnessMatrix> = OnceLock::new();

fn matrix() -> &'static HarnessMatrix {
    MATRIX.get_or_init(|| {
        serde_json::from_str(MATRIX_JSON).expect("harnessdetect: failed to parse embedded matrix")
    })
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// A harness-relevant environment variable (documentation only — not read by
/// the detection logic).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessEnvVar {
    pub name: String,
    pub description: String,
}

/// One path template to check for a harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessPathSpec {
    pub id: String,
    pub category: String,
    pub kind: String,
    pub template: String,
    /// True when this location is read or discovered but not owned by the harness.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shared: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One support-related path template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSupportPath {
    pub id: String,
    pub kind: String,
    pub template: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// One support capability leaf for one scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSupportScope {
    pub status: String,
    pub paths: Vec<HarnessSupportPath>,
    pub sources: Vec<String>,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// One support capability area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSupportArea {
    pub global: HarnessSupportScope,
    pub local: HarnessSupportScope,
}

/// Support metadata for a harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSupport {
    pub config: HarnessSupportArea,
    pub skills: HarnessSupportArea,
    pub commands: HarnessSupportArea,
    pub agents: HarnessSupportArea,
    /// Discovery of Agent Skills from the shared `.agents/skills` directory.
    #[serde(rename = "agentsSkills")]
    pub agents_skills: HarnessSupportArea,
}

/// A local stdio command with discrete argv values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessAcpLaunch {
    pub command: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
}

/// ACP metadata, independently of file-location support.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessAcp {
    pub status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launches: Vec<HarnessAcpLaunch>,
    /// Launches that start the agent from a binary already on `PATH`; never a
    /// package runner.
    /// `None` means absent (fall back to `launches`); `Some(vec![])` means the
    /// agent is never reported as installed.
    #[serde(
        default,
        rename = "installedLaunches",
        skip_serializing_if = "Option::is_none"
    )]
    pub installed_launches: Option<Vec<HarnessAcpLaunch>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub adapter: String,
    pub sources: Vec<String>,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

impl Default for HarnessAcp {
    fn default() -> Self {
        Self {
            status: "unknown".into(),
            launches: vec![],
            installed_launches: None,
            adapter: String::new(),
            sources: vec![],
            confidence: "unknown".into(),
            notes: String::new(),
        }
    }
}

/// One harness ACP entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessAcpRecord {
    pub key: String,
    pub name: String,
    pub acp: HarnessAcp,
}

/// A runnable ACP launch for an installed harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledAcpLaunch {
    pub key: String,
    pub name: String,
    /// Absolute path of the resolved executable.
    pub command: String,
    pub args: Vec<String>,
}

/// Where a harness stores MCP servers for one scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessMcpScope {
    pub status: String,
    /// Config files (or directories of config files) holding MCP servers.
    pub paths: Vec<HarnessSupportPath>,
    /// `json`, `jsonc`, `toml`, or `yaml`; set when `status` is supported and
    /// `paths` is non-empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub format: String,
    /// Key segments under which servers are stored, outermost first.
    #[serde(rename = "keyPath", default, skip_serializing_if = "Vec::is_empty")]
    pub key_path: Vec<String>,
    pub sources: Vec<String>,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// Native field names of a stdio MCP server entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessMcpStdioFormat {
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_: String,
    pub command: String,
    /// Encodes the executable and arguments as one string for POSIX shlex.
    #[serde(
        rename = "commandFormat",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub command_format: String,
    /// Names the argument list field (an empty list for shlex).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// Empty when the harness cannot set server environment variables.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub env: String,
}

/// Native field names of a remote MCP server entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessMcpRemoteFormat {
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_: String,
    pub url: String,
    /// Empty when the harness cannot set HTTP headers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub headers: String,
}

/// Describes one native MCP server entry so `.mcp.json` servers can be
/// translated without harness-specific code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessMcpServerFormat {
    /// `map` (object keyed by name) or `array`.
    pub container: String,
    #[serde(
        rename = "nameField",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub name_field: String,
    #[serde(
        rename = "typeField",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub type_field: String,
    pub stdio: HarnessMcpStdioFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<HarnessMcpRemoteFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sse: Option<HarnessMcpRemoteFormat>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub defaults: serde_json::Map<String, serde_json::Value>,
}

/// MCP client metadata for a harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessMcp {
    /// Whether the harness can use MCP servers.
    pub status: String,
    /// Whether the harness natively reads the project-root `.mcp.json`.
    #[serde(rename = "mcpJson")]
    pub mcp_json: String,
    pub global: HarnessMcpScope,
    pub local: HarnessMcpScope,
    #[serde(
        rename = "serverFormat",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub server_format: Option<HarnessMcpServerFormat>,
    pub sources: Vec<String>,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// One harness MCP entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessMcpRecord {
    pub key: String,
    pub name: String,
    pub mcp: HarnessMcp,
}

/// Models hosted by the company behind a harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessModels {
    pub status: String,
    /// models.dev provider ids that `first_party` is generated from.
    #[serde(rename = "modelsDev", default, skip_serializing_if = "Vec::is_empty")]
    pub models_dev: Vec<String>,
    /// Present only when `status` is `supported`.
    #[serde(rename = "firstParty", default, skip_serializing_if = "Vec::is_empty")]
    pub first_party: Vec<String>,
    pub sources: Vec<String>,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// One harness first-party model entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessModelsRecord {
    pub key: String,
    pub name: String,
    pub models: HarnessModels,
}

/// Options for [`translate_mcp_json`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpTranslateOptions {
    /// `"global"` or `"local"`; `None` means `"local"`.
    pub scope: Option<String>,
}

/// A `.mcp.json` server the native format cannot represent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSkippedServer {
    pub name: String,
    pub reason: String,
}

/// A `.mcp.json` document translated into a harness's native MCP config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTranslation {
    pub key: String,
    pub name: String,
    pub scope: String,
    pub format: String,
    #[serde(rename = "keyPath")]
    pub key_path: Vec<String>,
    /// An object keyed by server name, or an array for array containers.
    pub servers: serde_json::Value,
    /// `servers` nested under `key_path`, ready to merge into the config file.
    pub config: serde_json::Value,
    pub skipped: Vec<McpSkippedServer>,
}

/// A derived template variable declared by a harness.
///
/// Roots are resolved in declaration order before path templates, allowing
/// later roots to reference earlier ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessRootDef {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub env: String,
    #[serde(rename = "use", default, skip_serializing_if = "String::is_empty")]
    pub use_: String,
    #[serde(
        rename = "fallbackEnv",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub fallback_env: String,
    #[serde(
        rename = "overrideWhen",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub override_when: String,
    pub fallback: String,
}

/// One documented installation method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessInstallation {
    pub method: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub marketplace: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// A single LLM harness definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessDefinition {
    pub key: String,
    pub name: String,
    /// Upstream version the entry was last verified against, or `"unknown"`.
    pub version: String,
    pub aliases: Vec<String>,
    pub executables: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub installations: Vec<HarnessInstallation>,
    pub paths: Vec<HarnessPathSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roots: Vec<HarnessRootDef>,
    pub support: HarnessSupport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp: Option<HarnessAcp>,
    pub mcp: HarnessMcp,
    pub models: HarnessModels,
    pub env: Vec<HarnessEnvVar>,
    pub sources: Vec<String>,
}

/// One harness support entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSupportRecord {
    pub key: String,
    pub name: String,
    pub support: HarnessSupport,
}

/// The top-level registry document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessMatrix {
    pub version: u32,
    pub harnesses: Vec<HarnessDefinition>,
}

/// A resolved path entry: the original spec plus the resolved path and whether
/// it exists on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedHarnessPath {
    pub id: String,
    pub category: String,
    pub kind: String,
    pub template: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub shared: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
    /// `None` when a template placeholder was unresolved (the path is skipped).
    pub path: Option<String>,
    pub exists: bool,
}

/// Options passed to [`check_harness`] and [`detect_harnesses`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckOptions {
    /// When `Some`, replaces the process environment entirely (defaults are
    /// still filled in for `HOME`, `XDG_*`, `TMPDIR`, `CWD`).
    pub env: Option<HashMap<String, String>>,
    /// When `Some`, overrides the working directory (`${CWD}`).
    pub cwd: Option<String>,
}

/// The result of checking a single harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessCheckResult {
    pub key: String,
    pub name: String,
    pub installed: bool,
    pub executable_path: Option<String>,
    pub harness: HarnessDefinition,
    pub paths: Vec<ResolvedHarnessPath>,
    pub matched_paths: Vec<ResolvedHarnessPath>,
    pub reasons: Vec<String>,
}

/// Error returned by [`check_harness`] / [`detect_harnesses`] when a harness
/// key or alias is not found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessError(pub String);

impl std::fmt::Display for HarnessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HarnessError {}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Returns a clone of the full registry.
pub fn get_raw_harness_data() -> HarnessMatrix {
    matrix().clone()
}

/// Returns a clone of the full registry.
pub fn get_harness_matrix() -> HarnessMatrix {
    get_raw_harness_data()
}

/// Returns a clone of the harness definitions slice.
pub fn list_harnesses() -> Vec<HarnessDefinition> {
    matrix().harnesses.clone()
}

/// Returns support metadata for one harness by key or alias.
pub fn get_harness_support(input: &str) -> Result<HarnessSupportRecord, HarnessError> {
    let harness = find_harness_definition(input)
        .ok_or_else(|| HarnessError(format!("Unknown harness: {}", input)))?;
    Ok(clone_harness_support_record(&harness))
}

/// Returns support metadata for all harnesses.
pub fn list_harness_support() -> Vec<HarnessSupportRecord> {
    matrix()
        .harnesses
        .iter()
        .map(clone_harness_support_record)
        .collect()
}

/// Returns MCP metadata for one harness by key or alias.
pub fn get_harness_mcp(input: &str) -> Result<HarnessMcpRecord, HarnessError> {
    let harness = find_harness_definition(input)
        .ok_or_else(|| HarnessError(format!("Unknown harness: {}", input)))?;
    Ok(HarnessMcpRecord {
        key: harness.key.clone(),
        name: harness.name.clone(),
        mcp: harness.mcp.clone(),
    })
}

/// Returns MCP metadata for all harnesses.
pub fn list_harness_mcp() -> Vec<HarnessMcpRecord> {
    matrix()
        .harnesses
        .iter()
        .map(|harness| HarnessMcpRecord {
            key: harness.key.clone(),
            name: harness.name.clone(),
            mcp: harness.mcp.clone(),
        })
        .collect()
}

/// Returns first-party model metadata for one harness by key or alias.
pub fn get_harness_models(input: &str) -> Result<HarnessModelsRecord, HarnessError> {
    let harness = find_harness_definition(input)
        .ok_or_else(|| HarnessError(format!("Unknown harness: {}", input)))?;
    Ok(HarnessModelsRecord {
        key: harness.key.clone(),
        name: harness.name.clone(),
        models: harness.models.clone(),
    })
}

/// Returns first-party model metadata for all harnesses.
pub fn list_harness_models() -> Vec<HarnessModelsRecord> {
    matrix()
        .harnesses
        .iter()
        .map(|harness| HarnessModelsRecord {
            key: harness.key.clone(),
            name: harness.name.clone(),
            models: harness.models.clone(),
        })
        .collect()
}

/// Translates a project `.mcp.json` document (`{"mcpServers": {...}}`) into
/// the native MCP config of a harness for one scope. Pure: nothing is read or
/// written. Servers the native format cannot represent are listed in
/// `skipped`.
pub fn translate_mcp_json(
    input: &str,
    mcp_json: &serde_json::Value,
    options: &McpTranslateOptions,
) -> Result<McpTranslation, HarnessError> {
    use serde_json::{Map, Value};

    let harness = find_harness_definition(input)
        .ok_or_else(|| HarnessError(format!("Unknown harness: {}", input)))?;
    let scope = options.scope.as_deref().unwrap_or("local");
    let leaf = match scope {
        "global" => &harness.mcp.global,
        "local" => &harness.mcp.local,
        _ => return Err(HarnessError(format!("Unknown MCP scope: {}", scope))),
    };
    let format = match &harness.mcp.server_format {
        Some(format)
            if harness.mcp.status == "supported"
                && leaf.status == "supported"
                && !leaf.format.is_empty() =>
        {
            format
        }
        _ => {
            return Err(HarnessError(format!(
                "Harness {} has no file-based MCP config for scope {}",
                harness.key, scope
            )))
        }
    };

    let servers = mcp_json
        .as_object()
        .and_then(|document| document.get("mcpServers"))
        .and_then(Value::as_object)
        .ok_or_else(|| {
            HarnessError(".mcp.json must be an object with an mcpServers object".into())
        })?;

    let mut names: Vec<&String> = servers.keys().collect();
    names.sort();

    let mut mapped = Map::new();
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for name in names {
        match translate_mcp_server(name, &servers[name.as_str()], format) {
            Err(reason) => skipped.push(McpSkippedServer {
                name: name.clone(),
                reason,
            }),
            Ok(entry) if format.container == "array" => entries.push(Value::Object(entry)),
            Ok(entry) => {
                mapped.insert(name.clone(), Value::Object(entry));
            }
        }
    }

    let native = if format.container == "array" {
        Value::Array(entries)
    } else {
        Value::Object(mapped)
    };
    let config = leaf
        .key_path
        .iter()
        .rev()
        .fold(native.clone(), |value, segment| {
            let mut wrapper = Map::new();
            wrapper.insert(segment.clone(), value);
            Value::Object(wrapper)
        });

    Ok(McpTranslation {
        key: harness.key.clone(),
        name: harness.name.clone(),
        scope: scope.to_string(),
        format: leaf.format.clone(),
        key_path: leaf.key_path.clone(),
        servers: native,
        config,
        skipped,
    })
}

/// Translates one server. The check order matches every package.
fn translate_mcp_server(
    name: &str,
    raw: &serde_json::Value,
    format: &HarnessMcpServerFormat,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    use serde_json::Value;

    let server = raw.as_object().ok_or("invalid server entry")?;
    let transport = match server.get("type") {
        Some(Value::String(kind)) if ["stdio", "http", "sse"].contains(&kind.as_str()) => {
            kind.as_str()
        }
        Some(Value::String(kind)) => return Err(format!("unsupported transport: {}", kind)),
        Some(_) => return Err("invalid server entry".into()),
        None if server.contains_key("command") => "stdio",
        None if server.contains_key("url") => "http",
        None => return Err("missing command or url".into()),
    };

    let remote = match transport {
        "http" => format.http.as_ref(),
        "sse" => format.sse.as_ref(),
        _ => None,
    };
    if transport != "stdio" && remote.is_none() {
        return Err(format!("unsupported transport: {}", transport));
    }

    let mut entry = format.defaults.clone();
    if !format.name_field.is_empty() {
        entry.insert(format.name_field.clone(), Value::String(name.to_string()));
    }

    let Some(remote) = remote else {
        let target = &format.stdio;
        if !target.type_.is_empty() {
            entry.insert(
                format.type_field.clone(),
                Value::String(target.type_.clone()),
            );
        }
        let command = match server.get("command") {
            Some(Value::String(command)) if !command.is_empty() => command.clone(),
            _ => return Err("missing command".into()),
        };
        let args = optional_strings(server.get("args")).ok_or("invalid args")?;
        let env = optional_string_map(server.get("env")).ok_or("invalid env")?;
        if target.command_format == "shlex" {
            let quoted = std::iter::once(command.as_str())
                .chain(args.iter().map(|arg| arg.as_str().unwrap()))
                .map(|word| format!("'{}'", word.replace('\'', "'\"'\"'")))
                .collect::<Vec<_>>()
                .join(" ");
            entry.insert(target.command.clone(), Value::String(quoted));
            if !target.args.is_empty() {
                entry.insert(target.args.clone(), Value::Array(Vec::new()));
            }
        } else if target.args.is_empty() {
            let mut argv = vec![Value::String(command)];
            argv.extend(args);
            entry.insert(target.command.clone(), Value::Array(argv));
        } else {
            entry.insert(target.command.clone(), Value::String(command));
            entry.insert(target.args.clone(), Value::Array(args));
        }
        if !env.is_empty() {
            if target.env.is_empty() {
                return Err("env not supported".into());
            }
            entry.insert(target.env.clone(), Value::Object(env));
        }
        return Ok(entry);
    };

    if !remote.type_.is_empty() {
        entry.insert(
            format.type_field.clone(),
            Value::String(remote.type_.clone()),
        );
    }
    let url = match server.get("url") {
        Some(Value::String(url)) if !url.is_empty() => url.clone(),
        _ => return Err("missing url".into()),
    };
    let headers = optional_string_map(server.get("headers")).ok_or("invalid headers")?;
    entry.insert(remote.url.clone(), Value::String(url));
    if !headers.is_empty() {
        if remote.headers.is_empty() {
            return Err("headers not supported".into());
        }
        entry.insert(remote.headers.clone(), Value::Object(headers));
    }
    Ok(entry)
}

/// Accepts a missing/null value or an array of strings.
fn optional_strings(value: Option<&serde_json::Value>) -> Option<Vec<serde_json::Value>> {
    match value {
        None | Some(serde_json::Value::Null) => Some(Vec::new()),
        Some(serde_json::Value::Array(items)) if items.iter().all(|item| item.is_string()) => {
            Some(items.clone())
        }
        _ => None,
    }
}

/// Accepts a missing/null value or an object of strings.
fn optional_string_map(
    value: Option<&serde_json::Value>,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    match value {
        None | Some(serde_json::Value::Null) => Some(serde_json::Map::new()),
        Some(serde_json::Value::Object(object)) if object.values().all(|item| item.is_string()) => {
            Some(object.clone())
        }
        _ => None,
    }
}

/// Returns ACP metadata for one harness by key or alias; missing metadata is unknown.
pub fn get_harness_acp(input: &str) -> Result<HarnessAcpRecord, HarnessError> {
    let harness = find_harness_definition(input)
        .ok_or_else(|| HarnessError(format!("Unknown harness: {}", input)))?;
    Ok(clone_harness_acp_record(&harness))
}

/// Returns ACP metadata for all harnesses.
pub fn list_harness_acp() -> Vec<HarnessAcpRecord> {
    matrix()
        .harnesses
        .iter()
        .map(clone_harness_acp_record)
        .collect()
}

fn clone_harness_acp_record(harness: &HarnessDefinition) -> HarnessAcpRecord {
    HarnessAcpRecord {
        key: harness.key.clone(),
        name: harness.name.clone(),
        acp: harness.acp.clone().unwrap_or_default(),
    }
}

/// Checks a single harness by key or alias (case-insensitive, trimmed).
///
/// Returns [`HarnessError`] with the message `"Unknown harness: <input>"` if
/// the key/alias is not found.
pub fn check_harness(
    input: &str,
    options: CheckOptions,
) -> Result<HarnessCheckResult, HarnessError> {
    let harness = find_harness_definition(input)
        .ok_or_else(|| HarnessError(format!("Unknown harness: {}", input)))?;

    let base_env = with_defaults(options.env.as_ref(), options.cwd.as_deref());
    let env = resolve_harness_roots(&harness, &base_env);
    let executable_path = find_executable(&harness.executables, &env, false);
    let paths = resolve_paths(&harness, &env);
    let matched_paths: Vec<ResolvedHarnessPath> = paths
        .iter()
        .filter(|p| p.exists && !p.shared)
        .cloned()
        .collect();
    let mut reasons: Vec<String> = Vec::new();

    if let Some(ref exe) = executable_path {
        let basename = Path::new(exe)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        reasons.push(format!("executable:{}", basename));
    }

    for entry in &matched_paths {
        reasons.push(format!("{}:{}", entry.category, entry.id));
    }

    Ok(HarnessCheckResult {
        key: harness.key.clone(),
        name: harness.name.clone(),
        installed: executable_path.is_some() || !matched_paths.is_empty(),
        executable_path,
        harness,
        paths,
        matched_paths,
        reasons,
    })
}

/// Resolves a registry path template, such as a support or MCP path, for one
/// harness, using the same base variables and harness roots as
/// [`check_harness`]. Returns `None` when a placeholder cannot be resolved.
/// Nothing is checked on disk.
///
/// Returns [`HarnessError`] with the message `"Unknown harness: <input>"` if
/// the key/alias is not found.
pub fn resolve_harness_template(
    input: &str,
    template: &str,
    options: CheckOptions,
) -> Result<Option<String>, HarnessError> {
    let harness = find_harness_definition(input)
        .ok_or_else(|| HarnessError(format!("Unknown harness: {}", input)))?;
    let base_env = with_defaults(options.env.as_ref(), options.cwd.as_deref());
    let env = resolve_harness_roots(&harness, &base_env);
    Ok(resolve_template(template, &env))
}

/// Checks every harness in the registry, returning one result per entry.
pub fn detect_harnesses(options: CheckOptions) -> Result<Vec<HarnessCheckResult>, HarnessError> {
    let keys: Vec<String> = matrix().harnesses.iter().map(|h| h.key.clone()).collect();
    keys.into_iter()
        .map(|k| check_harness(&k, options.clone()))
        .collect()
}

/// Returns the subset of [`detect_harnesses`] results whose `installed` field
/// is `true`.
pub fn detect_installed_harnesses(
    options: CheckOptions,
) -> Result<Vec<HarnessCheckResult>, HarnessError> {
    let all = detect_harnesses(options)?;
    Ok(all.into_iter().filter(|r| r.installed).collect())
}

// ---------------------------------------------------------------------------
// Internal: lookup
// ---------------------------------------------------------------------------

/// Lists the ACP agents that can be started from binaries already installed.
///
/// An entry is returned when its ACP status is `supported`, it does not
/// delegate to an `adapter`, and the command of its launch for the current
/// platform resolves to an absolute executable path. Uses `installed_launches`
/// when present (an empty list means never installed), otherwise `launches` that do not use a package runner. Nothing
/// is executed.
pub fn detect_installed_acp_launches(options: CheckOptions) -> Vec<InstalledAcpLaunch> {
    let env = with_defaults(options.env.as_ref(), options.cwd.as_deref());
    let mut results = Vec::new();

    for harness in &matrix().harnesses {
        let Some(acp) = harness.acp.as_ref() else {
            continue;
        };
        if acp.status != "supported" || !acp.adapter.is_empty() {
            continue;
        }

        let launches: Vec<&HarnessAcpLaunch> = match &acp.installed_launches {
            Some(installed) => installed.iter().collect(),
            None => acp
                .launches
                .iter()
                .filter(|l| !is_package_runner(l))
                .collect(),
        };
        let Some(launch) = launches
            .into_iter()
            .find(|l| platform_matches(&l.platforms))
        else {
            continue;
        };
        if let Some(command) = find_executable(std::slice::from_ref(&launch.command), &env, true) {
            results.push(InstalledAcpLaunch {
                key: harness.key.clone(),
                name: harness.name.clone(),
                command,
                args: launch.args.clone(),
            });
        }
    }

    results
}

fn is_package_runner(launch: &HarnessAcpLaunch) -> bool {
    matches!(launch.command.as_str(), "npx" | "bunx" | "uvx")
        || (launch.command == "pnpm" && launch.args.first().is_some_and(|a| a == "dlx"))
}

fn find_harness_definition(input: &str) -> Option<HarnessDefinition> {
    let key = input.trim().to_lowercase();
    for harness in &matrix().harnesses {
        if harness.key.to_lowercase() == key {
            return Some(harness.clone());
        }
        if harness.aliases.iter().any(|a| a.to_lowercase() == key) {
            return Some(harness.clone());
        }
    }
    None
}

fn clone_harness_support_record(harness: &HarnessDefinition) -> HarnessSupportRecord {
    HarnessSupportRecord {
        key: harness.key.clone(),
        name: harness.name.clone(),
        support: harness.support.clone(),
    }
}

// ---------------------------------------------------------------------------
// Internal: environment defaults
// ---------------------------------------------------------------------------

fn lookup_env<'a>(
    env: &'a HashMap<String, String>,
    key: &str,
    case_insensitive: bool,
) -> Option<&'a String> {
    env.get(key).or_else(|| {
        if case_insensitive {
            env.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case(key))
                .min_by_key(|(name, _)| *name)
                .map(|(_, value)| value)
        } else {
            None
        }
    })
}

/// Computes the universal base-variable map (`HOME`, `XDG_*`, `TMPDIR`, `CWD`)
/// plus any caller-supplied env vars. Harness-specific derived roots are
/// resolved separately by [`resolve_harness_roots`].
fn with_defaults(
    env: Option<&HashMap<String, String>>,
    cwd: Option<&str>,
) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = match env {
        Some(e) => e.clone(),
        None => std::env::vars().collect(),
    };

    let userprofile = lookup_env(&out, "USERPROFILE", cfg!(windows)).filter(|s| !s.is_empty());
    let home = lookup_env(&out, "HOME", cfg!(windows))
        .filter(|s| !s.is_empty())
        .or(userprofile.filter(|_| cfg!(windows)))
        .cloned()
        .or_else(|| std::env::home_dir().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "/".to_string());

    let userprofile = userprofile.cloned().unwrap_or_else(|| home.clone());

    let xdg_config_home = out
        .get("XDG_CONFIG_HOME")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{}/.config", home));
    let xdg_data_home = out
        .get("XDG_DATA_HOME")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{}/.local/share", home));
    let xdg_state_home = out
        .get("XDG_STATE_HOME")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{}/.local/state", home));
    let xdg_cache_home = out
        .get("XDG_CACHE_HOME")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{}/.cache", home));

    let cwd_val = match cwd {
        Some(c) if !c.is_empty() => c.to_string(),
        _ => std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_string()),
    };

    let tmpdir = out
        .get("TMPDIR")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().to_string_lossy().into_owned());

    out.insert("HOME".to_string(), home);
    out.insert("USERPROFILE".to_string(), userprofile);
    out.insert("XDG_CONFIG_HOME".to_string(), xdg_config_home);
    out.insert("XDG_DATA_HOME".to_string(), xdg_data_home);
    out.insert("XDG_STATE_HOME".to_string(), xdg_state_home);
    out.insert("XDG_CACHE_HOME".to_string(), xdg_cache_home);
    out.insert("TMPDIR".to_string(), tmpdir);
    out.insert("CWD".to_string(), cwd_val);

    out
}

// ---------------------------------------------------------------------------
// Internal: harness root resolution
// ---------------------------------------------------------------------------

/// Resolves the harness-specific derived template variables declared in
/// `harness.roots`. Resolution order follows declaration order so that later
/// roots can reference earlier roots in their `fallback` and `use` templates.
fn resolve_harness_roots(
    harness: &HarnessDefinition,
    base_env: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut out = base_env.clone();

    for root in &harness.roots {
        let overrides_enabled = root.override_when.is_empty()
            || lookup_env(base_env, &root.override_when, cfg!(windows)).is_some();
        let env_val = if !overrides_enabled || root.env.is_empty() {
            None
        } else {
            lookup_env(base_env, &root.env, cfg!(windows)).map(String::as_str)
        };
        let env_val_nonempty = env_val.filter(|s| !s.is_empty());
        let fallback_env_val = if !overrides_enabled || root.fallback_env.is_empty() {
            None
        } else {
            lookup_env(base_env, &root.fallback_env, cfg!(windows)).filter(|s| !s.is_empty())
        };

        let value: Option<String> = if !root.env.is_empty() {
            if let Some(val) = env_val_nonempty {
                if !root.use_.is_empty() {
                    // Resolve "use" against base env + resolved roots + the env var itself.
                    let mut tmp = out.clone();
                    tmp.insert(root.env.clone(), val.to_string());
                    resolve_template(&root.use_, &tmp)
                } else {
                    Some(val.to_string())
                }
            } else if let Some(val) = fallback_env_val {
                // Use the documented legacy override before the static fallback.
                Some(val.to_string())
            } else {
                resolve_template(&root.fallback, &out)
            }
        } else {
            resolve_template(&root.fallback, &out)
        };

        if let Some(v) = value {
            if !v.is_empty() {
                out.insert(
                    root.name.clone(),
                    normalize_path(&expand_leading_tilde(
                        &v,
                        base_env.get("HOME").map(String::as_str).unwrap_or(""),
                    )),
                );
            }
        }
    }

    out
}

fn expand_leading_tilde(value: &str, home: &str) -> String {
    if value == "~" {
        return home.to_string();
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return format!("{}/{}", home.trim_end_matches('/'), rest);
    }
    if cfg!(windows) {
        if let Some(rest) = value.strip_prefix(r"~\") {
            return format!(r"{}\{}", home.trim_end_matches(['/', '\\']), rest);
        }
    }
    value.to_string()
}

// ---------------------------------------------------------------------------
// Internal: template resolution
// ---------------------------------------------------------------------------

/// Replaces all `${VAR}` placeholders with values from `env`.
///
/// If any placeholder value is missing or empty, the **entire template
/// resolves to `None`** (matching the TypeScript `null` / Go empty-string
/// semantics). The resolved string is normalized via [`normalize_path`].
fn resolve_template(template: &str, env: &HashMap<String, String>) -> Option<String> {
    if template.is_empty() {
        return None;
    }

    let mut result = String::with_capacity(template.len());
    let mut unresolved = false;
    let mut rest = template;

    while !rest.is_empty() {
        if let Some(start) = rest.find("${") {
            result.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            if let Some(end) = after.find('}') {
                let name = &after[..end];
                match env.get(name) {
                    Some(v) if !v.is_empty() => result.push_str(v),
                    _ => unresolved = true,
                }
                rest = &after[end + 1..];
            } else {
                // Unclosed ${ — push literally.
                result.push_str("${");
                rest = after;
            }
        } else {
            result.push_str(rest);
            rest = "";
        }
    }

    if unresolved {
        return None;
    }

    Some(normalize_path(&result))
}

/// Normalizes a path string, mirroring Go's `filepath.Clean` / Node's
/// `path.normalize`: collapses repeated separators, removes `.` segments, and
/// resolves inner `..` segments where possible.
fn normalize_path(path: &str) -> String {
    let is_absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();

    for component in path.split('/') {
        match component {
            "" | "." => continue,
            ".." => {
                if let Some(last) = parts.last() {
                    if *last != ".." {
                        parts.pop();
                        continue;
                    }
                }
                if !is_absolute {
                    parts.push("..");
                }
                // For absolute paths, leading ".." is dropped (matches filepath.Clean).
            }
            _ => parts.push(component),
        }
    }

    let joined = parts.join("/");
    if is_absolute {
        if joined.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", joined)
        }
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

// ---------------------------------------------------------------------------
// Internal: platform + filesystem checks
// ---------------------------------------------------------------------------

/// Returns the current platform identifier using the Node.js convention
/// (`darwin`, `linux`, `win32`, …) so it matches the registry's `platforms[]`
/// values.
fn current_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "freebsd") {
        "freebsd"
    } else if cfg!(target_os = "openbsd") {
        "openbsd"
    } else {
        "unknown"
    }
}

fn platform_matches(platforms: &[String]) -> bool {
    if platforms.is_empty() {
        return true;
    }
    let plat = current_platform();
    platforms.iter().any(|p| p == plat)
}

fn path_type_matches(kind: &str, candidate_path: &str) -> bool {
    match fs::metadata(candidate_path) {
        Ok(meta) => {
            if kind == "dir" {
                meta.is_dir()
            } else {
                meta.is_file()
            }
        }
        Err(_) => false,
    }
}

#[cfg(unix)]
fn executable_file_matches(candidate_path: &str) -> bool {
    if !path_type_matches("file", candidate_path) {
        return false;
    }
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(candidate_path) {
        Ok(meta) => meta.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

#[cfg(windows)]
fn executable_file_matches(candidate_path: &str) -> bool {
    path_type_matches("file", candidate_path)
}

fn resolve_paths(
    harness: &HarnessDefinition,
    env: &HashMap<String, String>,
) -> Vec<ResolvedHarnessPath> {
    harness
        .paths
        .iter()
        .filter(|entry| platform_matches(&entry.platforms))
        .map(|entry| {
            let resolved = resolve_template(&entry.template, env);
            let exists = resolved
                .as_ref()
                .map(|p| path_type_matches(&entry.kind, p))
                .unwrap_or(false);
            ResolvedHarnessPath {
                id: entry.id.clone(),
                category: entry.category.clone(),
                kind: entry.kind.clone(),
                template: entry.template.clone(),
                shared: entry.shared,
                platforms: entry.platforms.clone(),
                path: resolved,
                exists,
            }
        })
        .collect()
}

/// Searches `PATH` for the first matching executable. With `absolute_only`,
/// relative `PATH` entries are ignored.
fn find_executable(
    executables: &[String],
    env: &HashMap<String, String>,
    absolute_only: bool,
) -> Option<String> {
    if executables.is_empty() {
        return None;
    }

    let path_value = env.get("PATH").map(|s| s.as_str()).unwrap_or("");
    let delimiter = if cfg!(windows) { ';' } else { ':' };
    let path_parts: Vec<&str> = path_value
        .split(delimiter)
        .filter(|s| !s.is_empty() && (!absolute_only || Path::new(s).is_absolute()))
        .collect();

    let exts: Vec<String> = if cfg!(windows) {
        let pathext = env
            .get("PATHEXT")
            .map(|s| s.as_str())
            .unwrap_or(".EXE;.CMD;.BAT;.COM");
        pathext.split(';').map(|s| s.to_string()).collect()
    } else {
        vec![String::new()]
    };

    for executable in executables {
        for dir in &path_parts {
            for ext in &exts {
                let candidate = if cfg!(windows) {
                    Path::new(dir).join(format!("{}{}", executable, ext))
                } else {
                    Path::new(dir).join(executable)
                };
                let candidate_str = candidate.to_string_lossy().into_owned();
                if executable_file_matches(&candidate_str) {
                    return Some(candidate_str);
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_env_prefers_exact_case_and_only_folds_on_windows() {
        let mut env = HashMap::from([("aiwg_artifacts_path".to_string(), "/corpus".to_string())]);
        assert!(lookup_env(&env, "AIWG_ARTIFACTS_PATH", false).is_none());
        assert_eq!(
            lookup_env(&env, "AIWG_ARTIFACTS_PATH", true).map(String::as_str),
            Some("/corpus")
        );
        env.insert("AIWG_ARTIFACTS_PATH".to_string(), String::new());
        assert_eq!(
            lookup_env(&env, "AIWG_ARTIFACTS_PATH", true).map(String::as_str),
            Some("")
        );
    }

    #[test]
    fn normalize_path_basic() {
        assert_eq!(normalize_path("/a/b/c"), "/a/b/c");
        assert_eq!(normalize_path("/a//b/./c"), "/a/b/c");
        assert_eq!(normalize_path("/a/b/../c"), "/a/c");
        assert_eq!(normalize_path("a/b/../c"), "a/c");
        assert_eq!(normalize_path("/.."), "/");
        assert_eq!(normalize_path(""), ".");
    }

    #[test]
    fn resolve_template_unresolved_returns_none() {
        let mut env = HashMap::new();
        env.insert("HOME".to_string(), "/Users/test".to_string());
        // CODEX_ROOT is unset → whole template is None.
        assert_eq!(resolve_template("${CODEX_ROOT}/config.toml", &env), None);
        assert_eq!(
            resolve_template("${HOME}/.codex/config.toml", &env),
            Some("/Users/test/.codex/config.toml".to_string())
        );
    }

    #[test]
    fn acp_synthetic_public_flows() {
        // Unit tests have a separate binary from integration tests using the real registry.
        let fixture_json = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/acp-registry.json"),
        )
        .expect("read ACP fixture");
        let fixture: HarnessMatrix = serde_json::from_str(&fixture_json).unwrap();
        MATRIX
            .set(fixture.clone())
            .expect("unit-test matrix must be unused");
        assert_eq!(get_raw_harness_data(), fixture);
        assert_eq!(get_harness_acp(" NATIVE-ALIAS ").unwrap().key, "native");
        assert_eq!(
            get_harness_acp("absent").unwrap_err().0,
            "Unknown harness: absent"
        );
        let host = get_harness_acp("host").unwrap();
        let bridge = get_harness_acp(&host.acp.adapter).unwrap();
        assert_eq!(bridge.acp.launches[0].command, "example-bridge");
        assert_eq!(
            serde_json::to_value(&bridge).unwrap()["acp"]["launches"][0]["args"],
            serde_json::json!([])
        );
        for key in ["unknown", "missing"] {
            assert_eq!(get_harness_acp(key).unwrap().acp, HarnessAcp::default());
        }
        assert_eq!(
            get_harness_acp("unsupported").unwrap().acp.status,
            "unsupported"
        );
        let mut records = list_harness_acp();
        assert_eq!(records.len(), fixture.harnesses.len());
        records[0]
            .acp
            .sources
            .push("https://example.com/mutated".into());
        let launch = &mut records[0].acp.launches[0];
        launch.args.push("mutated".into());
        launch.platforms.push("win32".into());
        records[0].acp.launches[1].args.push("mutated".into());
        for mut harness in list_harnesses() {
            let options = CheckOptions {
                env: Some(HashMap::from([("PATH".into(), "".into())])),
                cwd: None,
            };
            let mut result = check_harness(&harness.key, options).unwrap();
            assert!(!result.installed, "ACP is not detection evidence");
            assert_eq!(result.harness, harness);
            if harness.key == "missing" {
                assert!(serde_json::to_value(&result).unwrap()["harness"]
                    .get("acp")
                    .is_none());
            }
            if let Some(acp) = harness.acp.as_mut() {
                acp.sources.push("mutated".into());
            }
            if let Some(acp) = result.harness.acp.as_mut() {
                acp.sources.push("mutated".into());
            }
        }
        let mut raw = get_raw_harness_data();
        raw.harnesses[0].acp.as_mut().unwrap().launches[0].command = "mutated".into();
        assert_eq!(get_raw_harness_data(), fixture);
        assert_eq!(
            get_harness_acp("native").unwrap().acp,
            fixture.harnesses[0].acp.clone().unwrap()
        );
        assert!(serde_json::to_value(get_harness_support("native").unwrap())
            .unwrap()
            .get("acp")
            .is_none());
    }
}
