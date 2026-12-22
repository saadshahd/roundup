#[cfg(feature = "export")]
pub use crate::declarations::METHODS;
#[cfg(not(feature = "export"))]
pub const METHODS: &[Method<'static>] =
    include!("../../../packages/contracts/generated/methodTypes.rs");
pub use crate::declarations::{metadata, owner_namespace};
use specta::{Format, Type};
use std::collections::BTreeSet;

use crate::Error;

#[derive(Clone)]
pub struct Method<'a> {
    pub name: &'a str,
    pub params: &'a str,
    pub result: &'a str,
}

pub(crate) struct ExportedMethod {
    pub name: &'static str,
    pub params: String,
    pub result: String,
    imports: BTreeSet<(String, String)>,
}

impl ExportedMethod {
    pub(crate) fn method(&self) -> Method<'_> {
        Method {
            name: self.name,
            params: &self.params,
            result: &self.result,
        }
    }
}

pub type ExportError = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn typed<P: Type, R: Type>(name: &'static str) -> Result<ExportedMethod, ExportError> {
    let mut types = specta::Types::default();
    let params = P::definition(&mut types);
    let result = R::definition(&mut types);
    types.iter_mut(|ty| {
        ty.module_path = ty
            .module_path
            .split("::")
            .nth(1)
            .unwrap_or("")
            .to_string()
            .into();
        if let Some(dt) = &mut ty.ty {
            crate::export::defaults(dt);
        }
    });
    let types = specta_serde::Format.map_types(&types)?.into_owned();
    let exporter = specta_typescript::Typescript::default()
        .layout(specta_typescript::Layout::ModulePrefixedName);
    let render = |dt| specta_typescript::primitives::reference(&exporter, &types, dt);
    let ((params, result), references) =
        specta_typescript::collect_references(|| (render(&params), render(&result)));
    let imports = references
        .into_iter()
        .map(|reference| {
            let ty = types
                .get(&reference)
                .ok_or("method names an unregistered type")?;
            Ok((ty.module_path.to_string(), ty.name.to_string()))
        })
        .collect::<Result<_, ExportError>>()?;
    Ok(ExportedMethod {
        name,
        params: params?,
        result: result?,
        imports,
    })
}

#[cfg(test)]
fn m<'a>(name: &'a str, params: &'a str, result: &'a str) -> Method<'a> {
    Method {
        name,
        params,
        result,
    }
}

pub fn method_names() -> Vec<&'static str> {
    let mut names: Vec<_> = METHODS.iter().map(|m| m.name).collect();
    names.sort_unstable();
    names
}

fn fnv1a<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain([0]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

pub fn method_hash(method: &Method) -> String {
    fnv1a([method.name, method.params, method.result])
}

pub fn fingerprint_of_hashes(entries: &[(&str, &str)]) -> String {
    let mut sorted = entries.to_vec();
    sorted.sort_unstable_by_key(|(name, _)| *name);
    fnv1a(sorted.into_iter().flat_map(|(name, hash)| [name, hash]))
}

pub fn fingerprint_of(methods: &[Method]) -> String {
    let hashes: Vec<String> = methods.iter().map(method_hash).collect();
    let entries: Vec<(&str, &str)> = methods
        .iter()
        .zip(&hashes)
        .map(|(method, hash)| (method.name, hash.as_str()))
        .collect();
    fingerprint_of_hashes(&entries)
}

pub fn fingerprint() -> String {
    static FINGERPRINT: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| fingerprint_of(METHODS));
    FINGERPRINT.clone()
}

pub fn render_contract_typescript_of(methods: &[Method]) -> String {
    let mut sorted: Vec<&Method> = methods.iter().collect();
    sorted.sort_unstable_by_key(|m| m.name);
    let mut out = String::from("// Generated from crates/contracts/src/methods.rs. Do not edit.\n");
    out.push_str("export const CONTRACT = {\n  methods: {\n");
    for method in sorted {
        out.push_str(&format!(
            "    \"{}\": \"{}\",\n",
            method.name,
            method_hash(method)
        ));
    }
    out.push_str("  },\n} as const;\n");
    out
}

#[cfg(test)]
fn render_contract_typescript() -> String {
    render_contract_typescript_of(METHODS)
}

pub(crate) fn render_typescript(methods: &[ExportedMethod]) -> String {
    let aliases: BTreeSet<_> = methods
        .iter()
        .flat_map(|method| method.imports.iter().cloned())
        .collect();
    let mut out = String::from("// Generated from crates/contracts/src/methods.rs. Do not edit.\n");
    for (module, ty) in &aliases {
        let path = if module == "common" {
            ty.to_string()
        } else {
            format!("{module}/{ty}")
        };
        out.push_str(&format!(
            "import type {{ {ty} as {module}_{ty} }} from \"./{path}\";\n"
        ));
    }
    out.push_str("\nexport type RpcMethods = {\n");
    for method in methods {
        out.push_str(&format!(
            "  \"{}\": {{ params: {}; result: {} }};\n",
            method.name, method.params, method.result
        ));
    }
    out.push_str("};\n\nexport type RpcMethodName = keyof RpcMethods;\n");
    out
}

#[derive(Clone, Copy, Debug)]
pub enum McpChoice {
    All,
    Door,
    None(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub enum PerfDisposition {
    Measured(&'static [&'static str]),
    OffPath(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct Metadata {
    pub name: &'static str,
    pub mcp: McpChoice,
    pub perf: PerfDisposition,
    pub description: &'static str,
}

impl Metadata {
    pub fn check(&self) -> Result<(), Error> {
        let missing = match (self.mcp, self.perf) {
            (McpChoice::None(reason), _) if reason.trim().is_empty() => Some("MCP no-tool reason"),
            (_, PerfDisposition::OffPath(reason)) if reason.trim().is_empty() => {
                Some("perf off-path reason")
            }
            _ if self.description.trim().is_empty() => Some("description"),
            _ => None,
        };
        match missing {
            Some(field) => Err(Error::IncompleteMetadata {
                name: self.name,
                field,
            }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_names_are_unique() {
        let mut names: Vec<_> = METHODS.iter().map(|m| m.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), METHODS.len());
    }

    fn copy<'a>(methods: &[Method<'a>]) -> Vec<Method<'a>> {
        methods.to_vec()
    }

    #[test]
    fn a38_fingerprint_follows_the_methods_and_types() {
        let base = fingerprint();
        let mut reordered = copy(METHODS);
        reordered.reverse();
        assert_eq!(fingerprint_of(&reordered), base);
        let mut added = copy(METHODS);
        added.push(m("extra.method", "null", "null"));
        assert_ne!(fingerprint_of(&added), base);
        let mut retyped = copy(METHODS);
        retyped[0] = m(retyped[0].name, "other_Params", retyped[0].result);
        assert_ne!(fingerprint_of(&retyped), base);
    }

    #[test]
    fn a38_fingerprint_is_pinned_for_the_app_to_derive() {
        let entries = [("b.two", "0123456789abcdef"), ("a.one", "fedcba9876543210")];
        assert_eq!(fingerprint_of_hashes(&entries), "0595958c4791a090");
    }

    #[test]
    fn a38_a_change_to_one_method_rewrites_only_its_line() {
        let base = render_contract_typescript();
        let lines = |text: &str| -> std::collections::BTreeSet<String> {
            text.lines().map(str::to_owned).collect()
        };
        let mut added = copy(METHODS);
        added.push(m("extra.method", "null", "null"));
        let mut retyped = copy(METHODS);
        retyped[0] = m(retyped[0].name, "other_Params", retyped[0].result);
        for changed in [added, retyped] {
            let after = render_contract_typescript_of(&changed);
            assert_eq!(lines(&after).difference(&lines(&base)).count(), 1);
            assert!(lines(&base).difference(&lines(&after)).count() <= 1);
        }
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    #[test]
    fn c5459c_base_methods_keep_their_metadata() {
        let before: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tools/contracts/fixtures/metadata-before.json"
        ))
        .unwrap();
        let current = metadata();
        let described = crate::describe::describe_all();
        for row in before["methods"].as_array().unwrap() {
            let name = row["name"].as_str().unwrap();
            let method = current.iter().find(|m| m.name == name).unwrap();
            let (choice, reason) = match method.mcp {
                McpChoice::All => ("all", None),
                McpChoice::Door => ("door", None),
                McpChoice::None(reason) => ("none", Some(reason)),
            };
            assert_eq!(row["mcp"], choice, "{name}");
            assert_eq!(row["no_tool_reason"], serde_json::json!(reason), "{name}");
            let perf = match method.perf {
                PerfDisposition::Measured(metrics) => serde_json::json!({"measured":metrics}),
                PerfDisposition::OffPath(reason) => serde_json::json!({"off_path":reason}),
            };
            assert_eq!(row["perf"], perf, "{name}");
            let described = described.iter().find(|d| d.name == name).unwrap();
            assert_eq!(row["summary"], described.summary, "{name}");
            assert_eq!(row["description"], described.description, "{name}");
        }
    }

    #[test]
    fn c5459b_missing_metadata_names_the_field() {
        let complete = Metadata {
            name: "fixture.call",
            mcp: McpChoice::None("User only"),
            perf: PerfDisposition::OffPath("Explicit action"),
            description: "Read a fixture.",
        };
        for (field, incomplete) in [
            (
                "description",
                Metadata {
                    description: "",
                    ..complete
                },
            ),
            (
                "description",
                Metadata {
                    description: "  ",
                    ..complete
                },
            ),
            (
                "MCP no-tool reason",
                Metadata {
                    mcp: McpChoice::None(""),
                    ..complete
                },
            ),
            (
                "MCP no-tool reason",
                Metadata {
                    mcp: McpChoice::None("  "),
                    ..complete
                },
            ),
            (
                "perf off-path reason",
                Metadata {
                    perf: PerfDisposition::OffPath(""),
                    ..complete
                },
            ),
            (
                "perf off-path reason",
                Metadata {
                    perf: PerfDisposition::OffPath("  "),
                    ..complete
                },
            ),
        ] {
            let error = incomplete.check().unwrap_err().to_string();
            assert!(
                error.contains("fixture.call") && error.contains(field),
                "{error}"
            );
            complete.check().unwrap();
        }
        let budgets: serde_json::Value =
            serde_json::from_str(include_str!("../../perf/budgets.json")).unwrap();
        for method in metadata() {
            method.check().unwrap();
            if let PerfDisposition::Measured(metrics) = method.perf {
                for metric in metrics {
                    assert!(
                        budgets.get(metric).is_some(),
                        "{}: fill perf measured metric {metric}",
                        method.name
                    );
                }
            }
        }
    }
}
