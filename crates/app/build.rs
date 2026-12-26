//! Turns `tools/strings/*.txt` into the string tables the app is compiled with, and embeds the
//! application manifest.
//!
//! One `Key = text` file per language, English being the source of truth. Each key becomes a
//! variant of `S`, so a mistyped string name is a compile error rather than a blank label found
//! by a user, and every language's table is complete: a key a translation leaves out is filled
//! in from English here, at build time.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

fn parse(path: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (key, value) = line.split_once('=').unwrap_or_else(|| panic!("{}: no '=' in '{line}'", path.display()));
            (key.trim().to_owned(), value.trim().replace("\\n", "\n"))
        })
        .collect()
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let strings_dir = manifest_dir.join("../../tools/strings");
    println!("cargo:rerun-if-changed={}", strings_dir.display());

    let english = parse(&strings_dir.join("en.txt"));

    let mut tags: Vec<String> = std::fs::read_dir(&strings_dir)
        .unwrap()
        .filter_map(|entry| entry.ok()?.path().file_stem()?.to_str().map(str::to_owned))
        .filter(|tag| tag != "en")
        .collect();
    tags.sort();
    tags.insert(0, "en".to_owned());

    let mut out = String::from("/// One variant per user-visible string. A few are kept for translators' sake after the code that\n/// showed them has gone, hence the allowance.\n#[allow(dead_code)]\n#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum S {\n");
    for (key, _) in &english {
        writeln!(out, "    {key},").unwrap();
    }

    out.push_str("}\n\n/// Every shipped language: its tag, then its text for each `S` in declaration order.\n");
    out.push_str("pub const TABLES: &[(&str, &[&str])] = &[\n");
    for tag in &tags {
        let translated: HashMap<String, String> = parse(&strings_dir.join(format!("{tag}.txt"))).into_iter().collect();
        writeln!(out, "    ({tag:?}, &[").unwrap();
        for (key, fallback) in &english {
            writeln!(out, "        {:?},", translated.get(key).unwrap_or(fallback)).unwrap();
        }

        out.push_str("    ]),\n");
    }

    out.push_str("];\n");
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("strings.rs"), out).unwrap();

    let manifest = manifest_dir.join("app.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
}
