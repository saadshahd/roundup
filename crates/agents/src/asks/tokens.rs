use crate::placement::{self, Destination, EarlierAsk, Request};
use contracts::agent::{NodeKind, RailNode};
use std::collections::HashSet;

pub type Tree = (Option<String>, Vec<RailNode>);
type Found = Vec<(Option<String>, String)>;

pub type Scope = Vec<(String, Vec<RailNode>)>;

fn words<'a>(text: &'a str, sigil: char, names: &[&str]) -> Vec<&'a str> {
    spans(text, sigil, names)
        .into_iter()
        .map(|(from, to)| &text[from..to])
        .collect()
}

fn spans(text: &str, sigil: char, names: &[&str]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find(sigil) {
        let start = at + found;
        let rest = &text[start + sigil.len_utf8()..];
        at = start + sigil.len_utf8();
        if text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace())
        {
            continue;
        }
        let closes = |len: usize| rest[len..].chars().next().is_none_or(char::is_whitespace);
        let longest = names
            .iter()
            .filter(|name| {
                rest.get(..name.len()).is_some_and(|head| {
                    head.to_lowercase() == name.to_lowercase() && closes(name.len())
                })
            })
            .map(|name| name.len())
            .max();
        let len = longest.unwrap_or_else(|| rest.find(char::is_whitespace).unwrap_or(rest.len()));
        if len > 0 {
            out.push((at, at + len));
            at += len;
        }
    }
    out
}

pub struct ModeAsk {
    pub mode: String,
    pub text: String,
    pub item: Option<String>,
}

pub fn read_mode(
    text: &str,
    rail: &[RailNode],
    scope: Option<&Scope>,
    modes: &[(String, String)],
) -> Option<ModeAsk> {
    let workstreams = rail
        .iter()
        .chain(scope.into_iter().flatten().flat_map(|(_, tree)| tree))
        .filter(|node| node.kind() == NodeKind::Workstream)
        .map(|node| node.name.as_str());
    let names: Vec<&str> = workstreams
        .clone()
        .chain(modes.iter().map(|(_, name)| name.as_str()))
        .collect();
    let found = spans(text, '@', &names);
    let [(from, to)] = found.as_slice() else {
        return None;
    };
    let word = text[*from..*to].to_lowercase();
    if workstreams.clone().any(|name| name.to_lowercase() == word) {
        return None;
    }
    let mut named = modes.iter().filter(|(_, name)| name.to_lowercase() == word);
    let (mode, _) = named.next().filter(|_| named.next().is_none())?;
    let after = &text[*to..];
    let item = after
        .strip_prefix(' ')
        .and_then(|rest| rest.strip_prefix('#'))
        .map(|rest| &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())])
        .filter(|item| !item.is_empty());
    let end = item.map_or(*to, |item| *to + " #".len() + item.len());
    let (mut cut_from, mut cut_to) = (from - 1, end);
    if text[..cut_from].ends_with(' ') {
        cut_from -= 1;
    } else if text[cut_to..].starts_with(' ') {
        cut_to += 1;
    }
    Some(ModeAsk {
        mode: mode.clone(),
        text: format!("{}{}", &text[..cut_from], &text[cut_to..])
            .trim()
            .to_owned(),
        item: item.map(str::to_owned),
    })
}

pub struct Route {
    destination: Destination,
    project: Option<String>,
}

pub struct Read {
    pub fixed: Option<String>,
    hashes: Vec<String>,
    pub route: Option<Route>,
    only: Option<HashSet<String>>,
    pub modes: Vec<(String, String)>,
}

impl Route {
    pub fn into_part(self, text: &str) -> placement::AskPart {
        placement::AskPart {
            project: self.project,
            text: text.into(),
            destination: self.destination,
        }
    }
}

impl Read {
    pub fn assign_projects(&self, parts: &mut [placement::AskPart]) {
        if self.hashes.len() < 2 {
            return;
        }
        for part in parts {
            if part.project.is_none() && matches!(part.destination, Destination::New { .. }) {
                let own = words(
                    &part.text,
                    '#',
                    &self.hashes.iter().map(String::as_str).collect::<Vec<_>>(),
                )
                .into_iter()
                .find_map(|word| {
                    self.hashes
                        .iter()
                        .find(|name| name.to_lowercase() == word.to_lowercase())
                });
                part.project = own.or(self.hashes.first()).cloned();
            }
        }
    }
}

pub struct Assigning<'a> {
    pub inner: &'a dyn placement::Placement,
    pub read: &'a Read,
}

#[async_trait::async_trait]
impl placement::Placement for Assigning<'_> {
    async fn call(
        &self,
        id: &str,
        request: &placement::Request,
    ) -> Result<Vec<placement::AskPart>, String> {
        let mut parts = self.inner.call(id, request).await?;
        self.read.assign_projects(&mut parts);
        Ok(parts)
    }
}

pub fn read(
    text: &str,
    rail: &[RailNode],
    scope: Option<&Scope>,
    fixed: Option<&str>,
    modes: &[(String, String)],
) -> Option<Read> {
    let mut hashes: Vec<String> = Vec::new();
    let projects: Vec<&str> = scope
        .into_iter()
        .flatten()
        .map(|(name, _)| name.as_str())
        .collect();
    for word in words(text, '#', &projects) {
        let named = scope
            .into_iter()
            .flatten()
            .find(|(name, _)| name.to_lowercase() == word.to_lowercase());
        if let Some((name, _)) = named
            && !hashes.contains(name)
        {
            hashes.push(name.clone());
        }
    }
    let fixed = fixed
        .map(str::to_owned)
        .or_else(|| match hashes.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        });
    let pool: Vec<(Option<String>, &[RailNode])> = match scope {
        Some(scope) => scope
            .iter()
            .filter(|(name, _)| fixed.as_ref().is_none_or(|fixed| fixed == name))
            .map(|(name, tree)| (Some(name.clone()), tree.as_slice()))
            .collect(),
        None => vec![(fixed.clone(), rail)],
    };
    let mut asked: Vec<&str> = Vec::new();
    let workstreams: Vec<&str> = pool
        .iter()
        .flat_map(|(_, tree)| tree.iter())
        .filter(|node| node.kind() == NodeKind::Workstream)
        .map(|node| node.name.as_str())
        .collect();
    let names: Vec<&str> = workstreams
        .iter()
        .copied()
        .chain(modes.iter().map(|(_, name)| name.as_str()))
        .collect();
    for word in words(text, '@', &names) {
        if !asked
            .iter()
            .any(|each| each.to_lowercase() == word.to_lowercase())
        {
            asked.push(word);
        }
    }
    let matching = |word: &str| -> Found {
        pool.iter()
            .flat_map(|(project, tree)| {
                tree.iter()
                    .filter(|node| {
                        node.kind() == NodeKind::Workstream
                            && node.name.to_lowercase() == word.to_lowercase()
                    })
                    .map(|node| (project.clone(), node.id.clone()))
            })
            .collect()
    };
    let mode_of = |word: &str| -> Option<&(String, String)> {
        let mut found = modes
            .iter()
            .filter(|(_, name)| name.to_lowercase() == word.to_lowercase());
        found.next().filter(|_| found.next().is_none())
    };
    let named_modes: Vec<(String, String)> = asked
        .iter()
        .filter(|word| matching(word).is_empty())
        .filter_map(|word| mode_of(word).cloned())
        .collect();
    let named: Vec<(&str, Found)> = asked
        .iter()
        .map(|word| (*word, matching(word)))
        .filter(|(_, found)| !found.is_empty())
        .collect();
    let unmatched = asked
        .iter()
        .find(|word| matching(word).is_empty() && mode_of(word).is_none());
    let places_on_mode = asked.len() >= 2 && !named_modes.is_empty() && unmatched.is_none();
    let (route, only) = match (asked.as_slice(), named.as_slice()) {
        ([], _) => (None, None),
        _ if places_on_mode => (
            None,
            Some(
                named
                    .iter()
                    .flat_map(|(_, found)| found.iter().map(|(_, id)| id.clone()))
                    .collect(),
            ),
        ),
        _ if unmatched.is_some() => (
            Some(Route {
                destination: Destination::Unclear {
                    question: format!("No Workstream is named {}", unmatched.unwrap_or(&"")),
                    candidates: Vec::new(),
                },
                project: None,
            }),
            None,
        ),
        (_, [(_, found)]) if found.len() == 1 => {
            let (project, id) = found.first().cloned().unwrap_or_default();
            (
                Some(Route {
                    destination: Destination::Routed { workstream: id },
                    project,
                }),
                None,
            )
        }
        (_, []) | (_, [_]) => {
            let (word, found) = match (named.first(), asked.first()) {
                (Some((word, found)), _) => (*word, found.clone()),
                (None, Some(word)) => (*word, Vec::new()),
                (None, None) => ("", Vec::new()),
            };
            let question = if found.is_empty() {
                format!("No Workstream is named {word}")
            } else {
                format!("{} Workstreams are named {word}", found.len())
            };
            (
                Some(Route {
                    destination: Destination::Unclear {
                        question,
                        candidates: found.into_iter().map(|(_, id)| id).collect(),
                    },
                    project: None,
                }),
                None,
            )
        }
        _ => (
            None,
            Some(
                named
                    .iter()
                    .flat_map(|(_, found)| found.iter().map(|(_, id)| id.clone()))
                    .collect(),
            ),
        ),
    };
    if fixed.is_none() && hashes.is_empty() && route.is_none() && only.is_none() {
        return None;
    }
    Some(Read {
        fixed,
        hashes,
        route,
        only,
        modes: if places_on_mode {
            named_modes
        } else {
            Vec::new()
        },
    })
}

pub fn offered(
    rail: Vec<RailNode>,
    scope: Option<&Scope>,
    fixed: Option<&str>,
    read: Option<&Read>,
) -> (Vec<Tree>, bool) {
    let mut trees: Vec<_> = match scope {
        Some(scope) => scope
            .iter()
            .map(|(name, tree)| (Some(name.clone()), tree.clone()))
            .collect(),
        None => vec![(fixed.map(str::to_owned), rail)],
    };
    if let Some(only) = read.and_then(|read| read.only.as_ref()) {
        for (_, tree) in &mut trees {
            tree.retain(|node| node.kind() != NodeKind::Workstream || only.contains(&node.id));
        }
    }
    (trees, scope.is_some())
}

pub fn request(
    text: String,
    earlier: Vec<EarlierAsk>,
    rail: Vec<RailNode>,
    scope: Option<&Scope>,
    fixed: Option<&str>,
    read: Option<&Read>,
) -> Request {
    let (trees, spans) = offered(rail, scope, fixed, read);
    let modes = read.map_or(&[][..], |read| read.modes.as_slice());

    match (fixed, spans) {
        (Some(project), _) => Request::across(text, earlier, trees, Some(project)),
        (None, true) => Request::across(text, earlier, trees, None),
        (None, false) => Request::new(
            text,
            earlier,
            trees.into_iter().flat_map(|(_, rail)| rail).collect(),
        ),
    }
    .with_modes(modes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workstream(name: &str) -> RailNode {
        RailNode {
            base: contracts::agent::NodeBase {
                id: "w1".into(),
                name: name.into(),
                ..Default::default()
            },
            role: contracts::agent::Role::Workstream(Default::default()),
        }
    }

    fn modes() -> Vec<(String, String)> {
        vec![("ext:echo".into(), "echo".into())]
    }

    #[test]
    fn ep19_a_workstream_name_wins_over_a_mode_and_the_token_is_cut_where_it_stands() {
        let text = "@echo #140 tighten the plan";
        assert!(read_mode(text, &[workstream("Echo")], None, &modes()).is_none());
        let found = read_mode(text, &[], None, &modes()).unwrap();
        assert_eq!(
            (found.text.as_str(), found.item.as_deref()),
            ("tighten the plan", Some("140"))
        );
        let found = read_mode("tighten the plan @echo #140", &[], None, &modes()).unwrap();
        assert_eq!(
            (found.text.as_str(), found.item.as_deref()),
            ("tighten the plan", Some("140"))
        );
        let found = read_mode("a @echo b", &[], None, &modes()).unwrap();
        assert_eq!((found.text.as_str(), found.item), ("a b", None));
    }

    #[test]
    fn hu7_the_item_after_the_mode_is_never_a_project() {
        let scope: Scope = vec![("7".into(), vec![])];
        let found = read_mode("@echo #7 pick two", &[], Some(&scope), &modes()).unwrap();
        assert_eq!(
            (found.text.as_str(), found.item.as_deref()),
            ("pick two", Some("7"))
        );
    }
}
