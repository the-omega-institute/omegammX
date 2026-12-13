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

#[test]
fn ten_steps_require_all_earlier_guards_and_both_halt_guards() {
    use court::{decision, trace::Trace};
    let checkpoints = [[0, 4, 6, 0], [1, 3, 6, 1], [4, 0, 6, 4], [10, 0, 0, 10]];
    let trace = Trace::from_checkpoints(&checkpoints).unwrap();
    assert_eq!(decision::step([4, 6, 0]), Some((0, [3, 6, 1])));
    assert_eq!(decision::step([0, 6, 4]), Some((1, [0, 5, 5])));
    assert_eq!(decision::step([0, 0, 10]), None);
    assert_eq!(trace.names.len(), 18);
    assert_eq!(
        &trace.names[3..6],
        ["step3_rule0", "step4_rule0", "step4_rule1"]
    );
    assert_eq!(&trace.names[16..], ["step10_rule0", "step10_rule1"]);
    assert_eq!(trace.declarations.lines().count(), 207);
    let mut wrong = checkpoints;
    wrong[1] = [1, 4, 5, 1]; // valid denominator, wrong priority
    assert!(!decision::replay(&wrong));
    assert!(!decision::replay(&checkpoints[..3]));
    wrong[1] = wrong[2];
    assert!(!decision::replay(&wrong));
    assert!(decision::replay(&[[0, 10000, 0, 0], [10000, 0, 0, 10000]]));
    assert!(!decision::replay(&[[0, u64::MAX, 1, 0], [1, 0, 0, 0]]));
}

#[test]
fn unrelated_valid_arithmetic_cannot_replace_a_trace() {
    use court::trace::Trace;
    use sha2::{Digest, Sha256};
    let trace = Trace::from_checkpoints(&[[0, 1, 1, 0], [2, 0, 0, 2]]).unwrap();
    let other = Trace::from_checkpoints(&[[0, 2, 0, 0], [2, 0, 0, 2]]).unwrap();
    let hash = format!("{:x}", Sha256::digest(b"tactic"));
    let proof = format!("\ntactic\ndo {{\n{}", trace.commands);
    trace.bind("", &trace.declarations, &proof, &hash).unwrap();
    assert!(trace.bind("", &other.declarations, &proof, &hash).is_err());
    assert!(
        trace
            .bind(
                "",
                &trace.declarations,
                &proof.replace("tactic", "other"),
                &hash
            )
            .is_err()
    );
    assert!(
        trace
            .bind(
                "",
                &trace.declarations,
                &proof.replace("rule0", "rule1"),
                &hash
            )
            .is_err()
    );
}
