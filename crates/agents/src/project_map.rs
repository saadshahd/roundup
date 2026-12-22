use std::collections::{BTreeSet, HashSet};
use std::io::Read;
use std::path::Path;

use contracts::project::{MapDirectory, MapFile, ProjectMap};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

const HEAD: u64 = 8192;

pub(crate) fn build(project: &Path, tracked: Vec<(String, u64)>) -> ProjectMap {
    let paths: HashSet<&str> = tracked.iter().map(|(path, _)| path.as_str()).collect();
    let mut directories: BTreeSet<&str> = BTreeSet::from([""]);
    for (path, _) in &tracked {
        let mut folder = path.as_str();
        while let Some((parent, _)) = folder.rsplit_once('/') {
            directories.insert(parent);
            folder = parent;
        }
    }
    let directories = directories
        .into_iter()
        .map(|folder| MapDirectory {
            path: folder.to_owned(),
            description: describe(project, &paths, folder),
        })
        .collect();
    let files = tracked
        .into_iter()
        .map(|(path, lines)| MapFile { path, lines })
        .collect();
    ProjectMap { files, directories }
}

fn describe(project: &Path, tracked: &HashSet<&str>, folder: &str) -> Option<String> {
    let join = |name: &str| {
        if folder.is_empty() {
            name.to_owned()
        } else {
            format!("{folder}/{name}")
        }
    };
    let read = |name: &str| {
        let path = join(name);
        tracked
            .contains(path.as_str())
            .then(|| head(&project.join(path)))?
    };
    if let Some(text) = read("README.md")
        && let Some(line) = readme_line(&text)
    {
        return Some(sentence(&line));
    }
    let beside = (!folder.is_empty())
        .then(|| format!("{folder}.rs"))
        .filter(|path| tracked.contains(path.as_str()))
        .and_then(|path| head(&project.join(path)));
    let modules = ["mod.rs", "lib.rs", "main.rs"].map(&read);
    for text in modules.into_iter().chain([beside]).flatten() {
        let found = text
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("//!"))
            .map(str::trim)
            .find(|line| usable(line));
        if let Some(line) = found {
            return Some(sentence(line));
        }
    }
    let manifest = read("Cargo.toml")
        .and_then(|text| cargo_description(&text))
        .or_else(|| read("package.json").and_then(|text| package_description(&text)));
    if let Some(text) = manifest.filter(|text| usable(text)) {
        return Some(sentence(&text));
    }
    read("index.ts")
        .and_then(|text| opening_comment(&text))
        .map(|line| sentence(&line))
}

fn head(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn usable(line: &str) -> bool {
    let line = line.trim();
    !line.is_empty() && !line.to_ascii_lowercase().starts_with("owner:")
}

fn sentence(line: &str) -> String {
    let line = line.trim();
    let cut = line.split_once(". ").map_or(line, |(first, _)| first);
    cut.trim_end_matches('.').trim().to_owned()
}

fn readme_line(text: &str) -> Option<String> {
    let options = Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut in_paragraph = false;
    let mut link = false;
    let mut image = false;
    let mut line = String::new();
    let mut plain = false;
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(Tag::Paragraph) => in_paragraph = true,
            Event::Start(Tag::Link { .. }) => link = true,
            Event::Start(Tag::Image { .. }) => image = true,
            Event::End(TagEnd::Link) => link = false,
            Event::End(TagEnd::Image) => image = false,
            Event::Text(t) | Event::Code(t) if in_paragraph && !image => {
                plain |= !link && !t.trim().is_empty();
                line.push_str(&t);
            }
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph) if in_paragraph => {
                let said = std::mem::take(&mut line);
                let said = said.trim();
                if std::mem::take(&mut plain) && usable(said) && !bare_address(said) {
                    return Some(said.to_owned());
                }
                in_paragraph = !matches!(event, Event::End(TagEnd::Paragraph));
            }
            _ => {}
        }
    }
    None
}

fn bare_address(line: &str) -> bool {
    (line.starts_with("http://") || line.starts_with("https://")) && !line.contains(' ')
}

fn cargo_description(text: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package && let Some(value) = line.strip_prefix("description") {
            let value = value.trim_start().strip_prefix('=')?.trim();
            return serde_json::from_str::<String>(value)
                .ok()
                .or_else(|| Some(value.trim_matches('\'').to_owned()));
        }
    }
    None
}

fn package_description(text: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    json.get("description")?.as_str().map(str::to_owned)
}

fn opening_comment(text: &str) -> Option<String> {
    let text = text.trim_start();
    if text.starts_with("//") {
        text.lines()
            .map(str::trim)
            .take_while(|line| line.starts_with("//"))
            .map(|line| line.trim_start_matches('/').trim())
            .find(|line| usable(line))
            .map(str::to_owned)
    } else if let Some(block) = text.strip_prefix("/*") {
        let block = block.split_once("*/").map_or(block, |(inside, _)| inside);
        block
            .lines()
            .map(|line| line.trim().trim_start_matches('*').trim())
            .find(|line| usable(line) && !line.starts_with('@'))
            .map(str::to_owned)
    } else {
        None
    }
}
