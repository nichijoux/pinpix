//! Summarize LLVM line counters for application modules. Only follow modules
//! reachable from src/main.rs and src/lib.rs outside cfg(test). Do not infer
//! coverage of code that the selected Windows target never emitted.
use quote::ToTokens;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};
use syn::{
    Attribute,
    visit::{self, Visit},
};

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().segments.last().is_some_and(|p| p.ident == "test")
            || (a.path().is_ident("cfg")
                && a.meta
                    .to_token_stream()
                    .to_string()
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|word| word == "test"))
    })
}

#[derive(Default)]
struct Scan {
    excluded: BTreeSet<usize>,
    children: Vec<String>,
}
impl Scan {
    fn omit(&mut self, node: &impl ToTokens) {
        let mut tokens = node.to_token_stream().into_iter();
        let first = tokens.next().unwrap().span();
        let last = tokens.last().map_or(first, |t| t.span());
        self.excluded.extend(first.start().line..=last.end().line);
    }
}

impl<'ast> Visit<'ast> for Scan {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if test_only(&node.attrs) {
            self.omit(node);
        } else if node.content.is_none() {
            assert!(
                !node.attrs.iter().any(|a| a.path().is_ident("path")),
                "resolve module path explicitly"
            );
            self.children.push(node.ident.to_string());
        } else {
            visit::visit_item_mod(self, node);
        }
    }
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if test_only(&node.attrs) {
            self.omit(node)
        } else {
            visit::visit_item_fn(self, node)
        }
    }
    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        if test_only(&node.attrs) {
            self.omit(node)
        } else {
            visit::visit_item_impl(self, node)
        }
    }
    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        if test_only(&node.attrs) {
            self.omit(node)
        } else {
            visit::visit_impl_item_fn(self, node)
        }
    }
    fn visit_stmt_macro(&mut self, node: &'ast syn::StmtMacro) {
        if test_only(&node.attrs) {
            self.omit(node)
        }
    }
}

#[derive(Default)]
struct Unit {
    skip: BTreeSet<usize>,
    lines: BTreeMap<usize, bool>,
}
type Files = BTreeMap<PathBuf, Unit>;

fn source(files: &mut Files, path: PathBuf, children: &Path) {
    let body = fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    let mut scan = Scan::default();
    scan.visit_file(&syn::parse_file(&body).unwrap());
    files.insert(
        path.canonicalize().unwrap(),
        Unit {
            skip: scan.excluded,
            ..Default::default()
        },
    );
    for child in scan.children {
        let folder = children.join(child);
        let rs = folder.with_extension("rs");
        source(
            files,
            if rs.is_file() {
                rs
            } else {
                folder.join("mod.rs")
            },
            &folder,
        );
    }
}

fn main() {
    let input = PathBuf::from(env::args_os().nth(1).expect("coverage.lcov"));
    let mut files = Files::new();
    let src = Path::new("src");
    for root in ["main.rs", "lib.rs"] {
        source(&mut files, src.join(root), src);
    }
    let mut current = None;
    for line in fs::read_to_string(&input).unwrap().lines() {
        if let Some(file) = line.strip_prefix("SF:") {
            current = Path::new(file)
                .canonicalize()
                .ok()
                .and_then(|key| files.get_mut(&key));
        } else if let Some(data) = line.strip_prefix("DA:")
            && let Some(unit) = &mut current
        {
            let (n, values) = data.split_once(',').unwrap();
            let n = n.parse::<usize>().unwrap();
            let count = values.split(',').next().unwrap().parse::<u64>().unwrap();
            if !unit.skip.contains(&n) {
                *unit.lines.entry(n).or_insert(false) |= count > 0;
            }
        }
    }
    let root = env::current_dir().unwrap().canonicalize().unwrap();
    let mut covered = 0usize;
    let mut count = 0usize;
    let mut summary = String::from("source,mapped_lines,hit_lines,percent\n");
    let mut gaps = String::new();
    for (key, unit) in files {
        let name = key
            .strip_prefix(&root)
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/");
        let n = unit.lines.len();
        if n == 0 {
            eprintln!("No mapped lines: {name}");
            continue;
        }
        let hit = unit.lines.values().filter(|v| **v).count();
        covered += hit;
        count += n;
        let percent = 100. * hit as f64 / n as f64;
        summary.push_str(&format!("{name},{n},{hit},{percent:.2}\n"));
        for (line, ok) in unit.lines {
            if !ok {
                gaps.push_str(&format!("{name}:{line}\n"));
            }
        }
    }
    assert!(count > 0 && covered > 0);
    let percent = 100. * covered as f64 / count as f64;
    summary.push_str(&format!("TOTAL,{count},{covered},{percent:.2}\n"));
    fs::write(input.with_file_name("summary.csv"), summary).unwrap();
    fs::write(input.with_file_name("uncovered.txt"), gaps).unwrap();
    println!("PINPIX_COVERAGE,{count},{covered},{percent:.2}");
}

#[test]
fn helper_bodies_and_conditional_modules_are_not_product_lines() {
    let mut scan = Scan::default();
    scan.visit_file(&syn::parse_file(
        "mod real;\n#[cfg(all(test, feature=\"optional\"))]\nmod fake;\nstruct Unit;\nimpl Unit {\n#[cfg(test)]\nfn helper() {\nlet n=4;\n}\nfn real() {}\n}\n#[cfg(test)]\nmod checks {\nfn case() {}\n}\n"
    ).unwrap());
    assert_eq!(scan.children, ["real"]);
    assert_eq!(
        scan.excluded,
        BTreeSet::from([2, 3, 6, 7, 8, 9, 12, 13, 14, 15])
    );
}
