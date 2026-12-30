//! AGENTS.md rules on the tree itself, checked: a rule only written down gets broken unseen.

// Helpers outside `#[test]` fail like the tests they serve.
#![allow(
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// First cells of the table rows in `docs/BUILDING.md` "Dependencies", up to the next `## `:
/// a crate the prose or a "why" cell names (`chrono`, rejected) has no row.
fn dependency_rows(building: &str) -> String {
    let (_, rest) = building
        .split_once("\n## Dependencies\n")
        .expect("docs/BUILDING.md has a Dependencies section");
    let section = rest.split("\n## ").next().unwrap_or(rest);
    section
        .lines()
        .filter_map(|line| line.strip_prefix("| "))
        .filter_map(|row| row.split(" | ").next())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Crates.io dependencies the workspace names itself: `(crate using it, name)`.
fn direct_dependencies() -> Vec<(String, String)> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1", "--locked"])
        .current_dir(repo().join("rust"))
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON");
    let mut found = Vec::new();
    for package in metadata["packages"].as_array().expect("packages") {
        let user = package["name"].as_str().expect("package name");
        for dependency in package["dependencies"].as_array().expect("dependencies") {
            // Path dependency (workspace's own crate): no source.
            if dependency["source"].is_null() {
                continue;
            }
            let name = dependency["name"].as_str().expect("dependency name");
            found.push((user.to_owned(), name.to_owned()));
        }
    }
    found
}

/// Every dependency, dev and build too, is named in BUILDING.md's table (AGENTS.md "New
/// dependency must earn its keep").
#[test]
fn every_dependency_is_named_in_the_dependency_table() {
    let building = fs::read_to_string(repo().join("docs/BUILDING.md")).expect("read BUILDING.md");
    let rows = dependency_rows(&building);
    let dependencies = direct_dependencies();
    assert!(
        dependencies.len() >= 10,
        "cargo metadata named only {} dependencies: the scan no longer reads it",
        dependencies.len()
    );

    let mut missing: Vec<String> = dependencies
        .iter()
        .filter(|(_, name)| !rows.contains(&format!("`{name}`")))
        .map(|(user, name)| format!("{name} (used by {user})"))
        .collect();
    missing.sort();
    missing.dedup();

    assert!(
        missing.is_empty(),
        "a dependency is not named in the first cell of a row in the table of \
         docs/BUILDING.md \"Dependencies\". Add one \
         that says what it is used for and why it stays (well maintained, \
         widely used, builds at Rust 1.75), or do without the crate.\n  {}",
        missing.join("\n  ")
    );
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            // `vendor`: scripts/vendor-crates.sh's copy of other people's crates.
            if name != "target" && name != "tests" && name != "vendor" {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// `file:line` of every plain `//` comment running past four lines. Doc comments don't count:
/// `missing_docs` wants them.
fn long_comments(file: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut run = 0;
    for (number, line) in text.lines().enumerate() {
        let line = line.trim_start();
        let plain = line.starts_with("//") && !line.starts_with("///") && !line.starts_with("//!");
        run = if plain { run + 1 } else { 0 };
        if run == 5 {
            found.push(format!("{}:{}", file.display(), number - 3));
        }
    }
    found
}

/// Shipped Rust (not tests): no comment past four lines (AGENTS.md "Comments and docs").
/// Tests, QML, scripts still hold older long ones: trimmed when touched, no sweep.
#[test]
fn no_comment_in_shipped_rust_runs_past_four_lines() {
    let mut files = Vec::new();
    rust_files(&repo().join("rust"), &mut files);
    assert!(
        files.len() >= 50,
        "found only {} Rust files: the scan no longer reads the tree",
        files.len()
    );

    let mut offenders = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read Rust file");
        offenders.extend(long_comments(file, &text));
    }

    assert!(
        offenders.is_empty(),
        "a comment runs past four lines. Keep the constraint, the quirk or \
         the invariant the code can't show, in one line where possible; the \
         story of a fix belongs in the PR.\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn a_five_line_comment_is_found_and_a_doc_comment_is_not() {
    let five = "// a\n// b\n// c\n// d\n// e\nfn f() {}\n";
    assert_eq!(long_comments(Path::new("x.rs"), five), ["x.rs:1"]);
    let four = "fn f() {\n    // a\n    // b\n    // c\n    // d\n}\n";
    assert_eq!(long_comments(Path::new("x.rs"), four), Vec::<String>::new());
    let doc = "/// a\n/// b\n/// c\n/// d\n/// e\n//! f\nfn f() {}\n";
    assert_eq!(long_comments(Path::new("x.rs"), doc), Vec::<String>::new());
}

/// Every `cpp!(unsafe ...)`, over however many lines: its line, and whether a `// SAFETY:` note
/// stands right above. Clippy's `undocumented_unsafe_blocks` can't see into macros.
fn cpp_blocks(text: &str) -> Vec<(usize, bool)> {
    let mut found = Vec::new();
    for (at, name) in text.match_indices("cpp!") {
        let (before, rest) = text.split_at(at);
        let block = rest
            .strip_prefix(name)
            .and_then(|rest| rest.trim_start().strip_prefix(['(', '[', '{']))
            .and_then(|inside| {
                let mut lines = inside.lines().map(str::trim_start);
                lines.find(|line| !line.is_empty() && !line.starts_with("//"))
            })
            .is_some_and(|first| first.starts_with("unsafe"));
        let mut above = before.rsplit('\n').map(str::trim_start);
        let in_comment = above.next().is_some_and(|line| line.starts_with("//"));
        if block && !in_comment {
            let noted = above
                .take_while(|line| line.starts_with("//"))
                .any(|line| line.starts_with("// SAFETY: "));
            found.push((before.matches('\n').count() + 1, noted));
        }
    }
    found
}

#[test]
fn every_cpp_block_says_why_it_is_sound() {
    let mut files = Vec::new();
    rust_files(&repo().join("rust"), &mut files);
    let mut blocks = 0;
    let mut offenders = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read Rust file");
        for (line, noted) in cpp_blocks(&text) {
            blocks += 1;
            if !noted {
                offenders.push(format!("{}:{line}", file.display()));
            }
        }
    }
    assert!(blocks >= 20, "found only {blocks} C++ blocks");
    assert!(
        offenders.is_empty(),
        "a C++ block has no `// SAFETY:` note above it that says why it is sound.\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn a_cpp_block_without_a_note_is_found_and_one_with_it_is_not() {
    for block in [
        "let a = cpp!(unsafe [] {});\n",
        "let a = cpp!(\n    unsafe [] {}\n);\n",
        "let a = cpp! {\n\n    unsafe [] {}\n};\n",
        "let a = cpp!(\n    // Why.\n    unsafe [] {}\n);\n",
    ] {
        let bare = format!("// Why.\n{block}");
        assert_eq!(cpp_blocks(&bare), [(2, false)], "{block}");
        let noted = format!("// SAFETY: keeps\n// nothing.\n{block}");
        assert_eq!(cpp_blocks(&noted), [(3, true)], "{block}");
    }
    let not_right_above = "// SAFETY: b's.\nlet b = 1;\nlet a = cpp!(unsafe [] {});\n";
    assert_eq!(cpp_blocks(not_right_above), [(3, false)]);
    let none = "cpp! {{\n#include <x>\n}}\n// `cpp!(unsafe [] {})`, in words.\n";
    assert_eq!(cpp_blocks(none), []);
}

/// Rules a test file or fake server may switch off as a whole (`docs/BUILDING.md` "Lints"):
/// those that only guard against a crash, then those qmetaobject's macros break.
const OFF_FOR_A_FILE: [&str; 10] = [
    "clippy::arithmetic_side_effects",
    "clippy::expect_used",
    "clippy::indexing_slicing",
    "clippy::panic",
    "clippy::panic_in_result_fn",
    "clippy::print_stderr",
    "clippy::print_stdout",
    "clippy::unwrap_used",
    "clippy::needless_pass_by_value",
    "clippy::useless_transmute",
];

/// Rules `text` switches off for its whole file, or for a whole module. A module's `dead_code`
/// is left out: files share it, none uses all of it.
fn off_for_the_file(text: &str) -> Vec<String> {
    let code: String = text
        .lines()
        .flat_map(|line| ["\n", line.split("//").next().unwrap_or_default()])
        .collect();
    let mut rules = Vec::new();
    // Own line: not the ones in a string here.
    for (at, _) in code.match_indices("\n#") {
        let Some((attribute, rest)) = code.get(at..).and_then(|tail| tail.split_once(']')) else {
            continue;
        };
        let whole_file = attribute.starts_with("\n#![");
        // Attributes between, over several lines too.
        let mut item = rest.trim_start();
        while item.starts_with('#') {
            item = item
                .split_once(']')
                .map_or("", |(_, after)| after.trim_start());
        }
        // `mod x;`, `pub mod x;`, `pub(crate) mod x {`.
        let module = item.split(' ').take(2).any(|word| word == "mod");
        // Last bracket: `cfg_attr(test, allow(…))` too.
        let Some((kind, names)) = attribute.rsplit_once('(') else {
            continue;
        };
        let switches_off = ["allow", "expect", "warn"]
            .iter()
            .any(|k| kind.ends_with(k));
        if !switches_off || !(whole_file || module) {
            continue;
        }
        rules.extend(
            names
                .split([',', ')'])
                .map(str::trim)
                .filter(|rule| !rule.is_empty() && (whole_file || *rule != "dead_code"))
                .map(str::to_owned),
        );
    }
    rules
}

#[test]
fn a_test_file_switches_off_only_what_tests_may() {
    let rust = repo().join("rust");
    let mut files = Vec::new();
    for member in fs::read_dir(&rust).expect("read rust/").flatten() {
        for dir in ["tests", "src/bin"] {
            rust_files(&member.path().join(dir), &mut files);
        }
    }
    assert!(files.len() >= 300, "found only {} files", files.len());
    let mut offenders = Vec::new();
    for file in &files {
        // Helper modules: no test file uses all of them.
        let helpers = file.parent().is_some_and(|dir| dir.ends_with("common"));
        let text = fs::read_to_string(file).expect("read Rust file");
        for rule in off_for_the_file(&text) {
            let may = OFF_FOR_A_FILE.contains(&rule.as_str()) || helpers && rule == "dead_code";
            if !may {
                offenders.push(format!("{}: {rule}", file.display()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a test file switches off a rule that holds in tests too. Fix the code, or put the \
         `allow` on the one function or item.\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn a_rule_switched_off_for_a_file_is_found_and_one_for_a_function_is_not() {
    let text = "#![allow(\n    dead_code, // Why, or not.\n    clippy::panic\n)]\n\
                #![expect(clippy::todo)]\n\
                #![cfg_attr(test, allow(clippy::exit))]\n\
                #[allow(dead_code, clippy::dbg_macro)]\n#[path = \"x.rs\"]\nmod x;\n\
                #[allow(clippy::disallowed_methods)] // Why.\nmod y;\n\
                #[allow(clippy::mem_forget)]\n#[cfg(any(\n    unix,\n    test\n))]\npub(crate) mod z;\n\
                #[allow(clippy::too_many_lines)]\nfn f() {}\n";
    let found = [
        "dead_code",
        "clippy::panic",
        "clippy::todo",
        "clippy::exit",
        "clippy::dbg_macro",
        "clippy::disallowed_methods",
        "clippy::mem_forget",
    ];
    assert_eq!(off_for_the_file(text), found);
}
