//! The Go corpus is a frozen input. Its paths are identifiers, not files
//! required to build or test this application.
use std::collections::BTreeSet;

#[test]
fn all_original_cases_link_to_windows_evidence() {
    let reference = include_str!("../testdata/behavior/cases.tsv");
    let mapping = include_str!("../verification/map.tsv");
    let old = reference.lines().skip(1);
    let new = mapping.lines().skip(1);
    assert_eq!(old.clone().count(), 191);
    assert_eq!(new.clone().count(), 191);
    let mut seen = BTreeSet::new();
    let mut totals = (0, 0, 0, 0);
    for (i, (source, entry)) in old.zip(new).enumerate() {
        let fixture: Vec<_> = source.split('\t').collect();
        let row: Vec<_> = entry.split('\t').collect();
        assert_eq!(fixture.len(), 10);
        assert_eq!(row.len(), 6);
        assert_eq!(row[0], format!("P{:03}", i + 1));
        assert_eq!(&fixture[..2], &row[1..3], "{}", row[0]);
        assert!(seen.insert((row[1], row[2])), "duplicate {}", row[0]);
        assert!(row.iter().all(|s| !s.trim().is_empty()));
        assert_eq!(fixture[9], "—");
        let names: Vec<_> = row[3].split(',').collect();
        assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
        if let Some(name) = row[2].strip_prefix("Benchmark") {
            totals.2 += 1;
            assert!(names.contains(&format!("bench:{name}").as_str()));
        } else if fixture[2] == "1660413" {
            totals.0 += 1;
        } else {
            assert_eq!(fixture[2], "新增");
            totals.1 += 1;
        }
        for name in names {
            if name == "NA" {
                totals.3 += 1;
                assert_eq!((row[2], fixture[8]), ("TestUnsupported", "仅非 Windows"));
            } else {
                assert!(
                    !name.is_empty()
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"_:".contains(&c))
                );
                if name.starts_with("build:") {
                    assert_eq!(name, "build:isolated");
                    assert!(matches!(row[0], "P160" | "P185" | "P186" | "P191"));
                }
            }
        }
    }
    assert_eq!(totals, (101, 82, 8, 1));
}
