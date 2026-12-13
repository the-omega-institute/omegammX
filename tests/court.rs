#[allow(dead_code)]
#[path = "../src/main.rs"]
mod court;

use court::{Dag, archive, check_history, check_report};
use serde_json::json;

#[test]
fn extensions_keep_signatures() {
    let old: Dag = serde_json::from_str(include_str!("../theorem_dag.json")).unwrap();
    let mut new: Dag = serde_json::from_str(include_str!("../theorem_dag.json")).unwrap();
    let entry = old.first_key_value().unwrap().0.clone();
    new.insert(
        "another".into(),
        court::Node {
            signature: "a".into(),
            uses: Default::default(),
        },
    );
    check_history(&old, &new, &["add".into()]).unwrap();
    new.get_mut(&entry).unwrap().signature.push_str(" changed");
    assert!(check_history(&old, &new, &[]).is_err());
    new.remove(&entry);
    assert!(check_history(&old, &new, &[]).is_err());
    assert!(check_history(&old, &old, &["missing".into()]).is_err());
}

fn proof() -> Vec<u8> {
    let mut data = vec![0; 40];
    data[..5].copy_from_slice(b"MM0B\x01");
    data[24] = 40;
    data.extend([0x46, 3, 0, 0x4e, 4, 0x14, 0, 0x46, 5, 0x55, 1, 0, 0]);
    data
}
const SPEC: &str = "theorem a: $ p $ > $ p $; -- theorem ignored\n theorem b: $ p $ > $ p $;";

#[test]
fn expands_local_references() {
    let dag = archive(SPEC, &proof()).unwrap();
    assert_eq!(dag.len(), 2);
    assert!(dag["b"].uses.contains("a"));
    assert!(dag["a"].uses.is_empty());
}

#[test]
fn rejects_unsupported_and_truncated_inputs() {
    for extra in [
        "axiom c: $ p $;",
        "theorem c: $ p $;",
        "theorem a: $ p $ > $ p $;",
    ] {
        assert!(archive(&format!("{extra}{SPEC}"), &proof()).is_err())
    }
    let mut bytes = proof();
    for end in 0..bytes.len() {
        assert!(archive(SPEC, &bytes[..end]).is_err())
    }
    bytes[50] = 2;
    assert!(archive(SPEC, &bytes).is_err());
}

#[test]
fn differential_coverage_is_per_function() {
    let row =
        json!({"name":"f","nodes":1,"obligations":1,"active":2500,"fallback":2500,"cases":5000});
    let check = |entry| {
        check_report(
            &serde_json::to_vec(&json!({"functions":[entry],"diff_test":5000})).unwrap(),
            &["f".into()],
            &["f".into()],
        )
    };
    check(row.clone()).unwrap();
    for (name, value) in [
        ("active", 0),
        ("cases", 4999),
        ("obligations", 0),
        ("fallback", u64::MAX),
    ] {
        let mut bad = row.clone();
        bad[name] = value.into();
        assert!(check(bad).is_err())
    }
}
