#[allow(dead_code)]
#[path = "../src/main.rs"]
mod court;
#[path = "../src/native.rs"]
mod native;

use court::{Dag, archive, check_history, check_report};
use serde_json::json;

#[test]
fn bootstrap_uses_only_the_fresh_delivery_for_every_command() {
    use std::{ffi::OsStr, fs, os::unix::fs::PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let work = temp.path();
    let source = work.join("compiler checkout");
    fs::create_dir(&source).unwrap();
    let dest = work.join("omegalang");
    let compiler = court::bootstrap(work, &source, "proof-tools".into(), |cmd| {
        assert_eq!(cmd.get_current_dir(), Some(source.as_path()));
        assert_eq!(cmd.get_program(), "sh");
        assert!(cmd.get_args().eq([
            OsStr::new("verify.sh"),
            OsStr::new("--bootstrap"),
            dest.as_os_str(),
        ]));
        assert!(dest.is_absolute() && !dest.exists());
        fs::write(&dest, b"compiler C")?;
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o700))?;
        Ok(())
    })
    .unwrap();
    for _ in 0..4 {
        let cmd = compiler.command(work).unwrap();
        assert_eq!(cmd.get_program(), dest);
        assert_eq!(cmd.get_current_dir(), Some(work));
        assert!(
            cmd.get_envs()
                .any(|(k, v)| k == "PATH" && v == Some(OsStr::new("proof-tools")))
        );
    }
    fs::write(&dest, b"compiler A").unwrap();
    assert!(compiler.command(work).is_err());
    assert!(
        court::bootstrap(work, &source, "ignored".into(), |_| panic!("existing file")).is_err()
    );
}

#[test]
fn bootstrap_rejects_failure_missing_or_invalid_delivery() {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    for case in ["status", "missing", "empty", "nonexec", "link", "directory"] {
        let temp = tempfile::tempdir().unwrap();
        let work = temp.path();
        let dest = work.join("omegalang");
        let result = court::bootstrap(work, work, "ignored".into(), |_| {
            match case {
                "missing" => return Ok(()),
                "directory" => return Ok(fs::create_dir(&dest)?),
                "link" => {
                    let target = work.join("seed");
                    fs::write(&target, b"A")?;
                    fs::set_permissions(&target, fs::Permissions::from_mode(0o700))?;
                    return Ok(symlink(target, &dest)?);
                }
                _ => {}
            }
            fs::write(&dest, if case == "empty" { "" } else { "C" })?;
            if case != "nonexec" {
                fs::set_permissions(&dest, fs::Permissions::from_mode(0o700))?;
            }
            if case == "status" {
                return Err("bootstrap exited 7".into());
            }
            Ok(())
        });
        let error = result.err().expect(case);
        if case == "status" {
            assert_eq!(error.to_string(), "bootstrap exited 7");
        }
    }
}

#[test]
fn checkpoints_require_every_native_reply_interval_and_halt() {
    use court::checkpoints::replay;
    let mut bytes = Vec::new();
    let start = [1, 3, 2];
    let mut replies = [
        (0, true, [0, 3, 3]),
        (0, false, [0, 3, 3]),
        (1, true, [0, 2, 4]),
        (0, false, [0, 2, 4]),
        (1, true, [0, 1, 5]),
        (0, false, [0, 1, 5]),
        (1, true, [0, 0, 6]),
        (0, false, [0, 0, 6]),
        (1, false, [0, 0, 6]),
    ]
    .into_iter();
    let mut before = start;
    let count = native::drive(&mut bytes, start, 2, |args| {
        let (k, hit, next) = replies.next().unwrap();
        assert_eq!(&args[..3], &before);
        assert_eq!(&args[3..], &[1 - k, k, 0, 0, 0, 1]);
        before = next;
        (hit, next)
    })
    .unwrap();
    assert_eq!(count, 9);
    assert_eq!(replies.next(), None);
    let expected: Vec<_> = [
        0u64, 1, 3, 2, 2, 0, 2, 4, 4, 0, 0, 6, 0, 0, 0, 0, 6, 1, 0, 0, 0, 6, 9,
    ]
    .into_iter()
    .flat_map(u64::to_le_bytes)
    .collect();
    assert_eq!(bytes, expected);
    let check = |data: &[u8]| replay(data, start, 2);
    assert_eq!(check(&bytes).unwrap(), 9);
    assert!(replay(bytes.as_slice(), [2, 2, 2], 2).is_err());
    assert!(replay(bytes.as_slice(), start, 0).is_err());
    for i in 0..bytes.len() {
        assert!(check(&bytes[..i]).is_err());
        bytes[i] ^= 1;
        assert!(check(&bytes).is_err(), "byte {i}");
        bytes[i] ^= 1;
    }
    let mut duplicate = bytes.clone();
    duplicate[32..64].copy_from_slice(&bytes[0..32]);
    assert!(check(&duplicate).is_err());
    let mut swapped = bytes.clone();
    swapped[..64].rotate_left(32);
    assert!(check(&swapped).is_err());
    bytes.push(0);
    assert!(check(&bytes).is_err());
    for reply in [(false, start), (true, [1, 2, 3]), (true, [0, 3, 4])] {
        assert!(native::drive(std::io::sink(), start, 2, |_| reply).is_err());
    }
    assert!(native::drive(std::io::sink(), [0, 1, 0], 1, |_| (false, [0, 0, 0])).is_err());
}

#[test]
fn billion_window_preserves_the_old_horizon_and_counts_misses() {
    use court::decision::*;
    let initial = [400_000_003, 599_999_997, 0];
    assert!(!valid_start(initial));
    assert_eq!(attempt_count(initial), 0);
    assert_eq!(
        replay_window(initial, 10_000),
        Some(([399_990_003, 599_999_997, 10_000], 10_000))
    );
    assert_eq!(
        replay_window([3, 599_999_997, 400_000_000], 10_000),
        Some(([0, 599_990_000, 400_010_000], 19_997))
    );
    assert_eq!(
        replay_window([0, 10_000, 999_990_000], 10_000),
        Some(([0, 0, 1_000_000_000], 20_000))
    );
    assert_eq!(replay_window([0, 1, 1_000_000_000], 1), None);
    assert_eq!(replay_window([0, 1, 0], 2), None);
    assert_eq!(replay_window([u64::MAX, 1, 0], 1), None);
    assert_eq!(halt_guards([0, 1, 0]), None);
    assert_eq!(halt_guards([0, 0, 1_000_000_001]), None);
}

#[test]
fn packed_columns_match_scalar_words_including_wrap_and_partial_batches() {
    use court::checkpoints::plane;
    for start in [
        0u64,
        1,
        400_000_003,
        599_999_997,
        1_000_000_000,
        u64::MAX - 64,
    ] {
        for offset in 0..64 {
            let base = start.wrapping_add(offset);
            for change in [-1i8, 0, 1] {
                for k in 0..64 {
                    let mut expected = 0;
                    for lane in 0..64 {
                        let x = base.wrapping_add_signed(lane * i64::from(change));
                        expected |= ((x >> k) & 1) << lane;
                    }
                    assert_eq!(plane(base, change, k), expected);
                }
            }
        }
    }
}

#[test]
fn packed_miss_rejects_wrong_wires_and_the_last_live_column() {
    use court::checkpoints::Packed;
    // Group 1 misses on rule 0. Its last 61 columns have e3 = 61..1.
    let tail = 599_999_997 - 61;
    let lanes: [Vec<u16>; 3] =
        std::array::from_fn(|i| (0..64).map(|j| 3 + 64 * i as u16 + j).collect());
    let map = json!({"active":1,"result":lanes,"fallback":lanes});
    let circuit = *b"OC01\x40\x02\x01\0\x02\0\x01\0\x01\0\x01\0";
    let check = |bytes: &[u8], map: &serde_json::Value, start| {
        Packed::decode(bytes, &serde_json::to_vec(map).unwrap())
            .is_ok_and(|net| net.batch(&mut Vec::new(), 1, start))
    };
    assert!(check(&circuit, &map, tail));
    assert!(!check(&circuit, &map, tail + 61));
    for offset in [8, 10, 12, 14] {
        let mut bad = circuit;
        bad[offset] = 0;
        assert!(!check(&bad, &map, tail));
    }
    for (offset, wire) in [(8, 1), (10, 2)] {
        let mut bad = circuit;
        bad[offset] = wire;
        assert!(!check(&bad, &map, tail));
    }
    for (field, wire) in [("/active", 2), ("/fallback/1/0", 1), ("/result/0/0", 580)] {
        let mut bad = map.clone();
        *bad.pointer_mut(field).unwrap() = json!(wire);
        assert!(!check(&circuit, &bad, tail));
    }
    // In a two-column tail e3 is 2,1. Replacing its low wire by false
    // changes only the last live column; dead columns must be ignored.
    let mut wrong = map.clone();
    wrong["fallback"][1][0] = json!(1);
    assert!(!check(&circuit, &wrong, tail + 59));
    wrong["fallback"][1][0] = json!(2);
    assert!(check(&circuit, &wrong, tail + 60));
}

#[test]
fn clipped_gap_compares_whole_values_and_zeros_both_words_on_failure() {
    use court::decision::valid_gap;
    let max = u64::MAX;
    for (x, active, y) in [
        ([1, 0, 2, 0], false, [0, 0]),
        ([0, 0, 0, 0], true, [0, 0]),
        ([max; 4], true, [0, 0]),
        ([max, 0, 0, 1], false, [0, 0]),
        ([0, 1, max, 0], true, [1, 0]),
        ([0, 1, 1, 0], true, [max, 0]),
        ([0, 3, 1, 1], true, [max, 1]),
        ([max, max, 0, 0], true, [max, max]),
        ([3, 9, 2, 9], true, [1, 0]),
    ] {
        assert!(valid_gap(x, active, y));
        assert!(!valid_gap(x, !active, y));
        assert!(!valid_gap(x, active, [y[0] ^ 1, y[1]]));
        assert!(!valid_gap(x, active, [y[0], y[1] ^ 1]));
    }
}

#[test]
fn clipped_gap_checks_both_circuit_branches_and_word_order() {
    use serde_json::json;
    // Wire 259 negates the low bit of the baseline. This suffices for these
    // examples with baseline zero on success and three on failure.
    let circuit = b"OC01\x00\x01\x01\0\x02\0\x01\0\x83\0\x83\0";
    let reading = [(3..67).collect::<Vec<u16>>(), (67..131).collect()];
    let zeros = [vec![1u16; 64], vec![1u16; 64]];
    let cases = [[1, 0, 3, 0], [0; 4], [1, 2, 0, 0]];
    let check = |active: u16, result: &[Vec<u16>], fallback: &[Vec<u16>]| {
        let report = json!({"diff_test":5000, "functions":[{
            "name":"clipped_gap", "cases":5000, "nodes":1, "obligations":1,
            "active":2500, "fallback":2500, "finite":{
                "input_bits":256, "active":active, "result":result, "fallback":fallback
            }
        }]});
        court::check_gap_circuit(circuit, &serde_json::to_vec(&report).unwrap(), &cases)
    };
    check(259, &reading, &zeros).unwrap();
    assert!(check(259, &reading, &reading).is_err());
    let mut retained_high = zeros.clone();
    retained_high[1] = reading[1].clone();
    assert!(check(259, &reading, &retained_high).is_err());
    assert!(check(1, &reading, &zeros).is_err());
    assert!(check(259, &reading, &zeros[..1]).is_err());
    let mut swapped = reading;
    swapped.swap(0, 1);
    assert!(check(259, &swapped, &zeros).is_err());
}

#[test]
fn window_checks_each_adjacent_order_and_the_full_span() {
    use court::decision::valid_window;
    for (p, span) in [
        ([3, 5, 8], 5),
        ([0, 0, 255], 255),
        ([0, 255, 255], 255),
        ([121, 122, 122], 1),
        ([0; 3], 0),
        ([255; 3], 0),
    ] {
        assert!(valid_window(p, true, span));
        assert!(!valid_window(p, false, span));
        assert!(!valid_window(p, true, span ^ 1));
        assert!(!valid_window(p, true, u64::MAX));
    }
    for (p, span) in [
        ([3, 2, 8], 5),
        ([3, 9, 8], 5),
        ([255, 0, 0], 1),
        ([1, 127, 256], 255),
        ([256; 3], 0),
        ([u64::MAX; 3], 0),
    ] {
        assert!(!valid_window(p, true, span));
    }
}

#[test]
fn try_window_distinguishes_expiry_from_invalid_input_and_zero_span() {
    use court::decision::valid_try_window;
    for (p, active, span) in [
        ([3, 5, 8], true, 5),
        ([0, 255, 255], true, 255),
        ([255; 3], true, 0),
        ([3, 5, 4], false, 0),
        ([3, 5, 3], false, 0),
        ([255, 255, 0], false, 0),
    ] {
        assert!(valid_try_window(p, active, span));
        assert!(!valid_try_window(p, !active, span));
        assert!(!valid_try_window(p, active, span ^ 1));
    }
    for p in [
        [4, 3, 4],
        [4, 3, 2],
        [1, 2, 256],
        [0, 256, 0],
        [u64::MAX; 3],
    ] {
        assert!(!valid_try_window(p, false, 0));
        assert!(!valid_try_window(p, true, p[2].saturating_sub(p[0])));
    }
}

#[test]
fn margin_checks_both_endpoints_and_allows_expired_ticks_above_250() {
    use court::decision::valid_margin;
    for (p, live, bounds) in [
        ([5, 7, 10], true, [2, 12]),
        ([5; 3], true, [0, 10]),
        ([250; 3], true, [245, 255]),
        ([5, 6, 5], false, [0, 0]),
        ([5, 251, 250], false, [0, 0]),
        ([255, 255, 0], false, [0, 0]),
    ] {
        assert!(valid_margin(p, live, bounds));
        assert!(!valid_margin(p, !live, bounds));
        let [lo, hi] = bounds;
        assert!(!valid_margin(p, live, [lo ^ 1, hi]));
        assert!(!valid_margin(p, live, [lo, hi ^ 1]));
        assert!(!valid_margin(p, live, [u64::MAX, hi]));
    }
    for p in [[4, 5, 5], [6, 5, 5], [5, 5, 251], [5, 5, 256]] {
        assert!(!valid_margin(p, true, [0, 10]));
    }
    for p in [
        [4, 5, 0],
        [6, 5, 0],
        [5, 255, 251],
        [5, 256, 250],
        [u64::MAX; 3],
    ] {
        assert!(!valid_margin(p, false, [0, 0]));
    }
}

#[test]
fn rescale_requires_exact_doubles_and_a_positive_denominator() {
    use court::decision::valid_rescale;
    for n in 0..=127 {
        for d in 1..=127 {
            let p = [n, d];
            let out = [n + n, d + d];
            assert!(valid_rescale(p, true, out));
            assert!(!valid_rescale(p, false, out));
            assert!(!valid_rescale(p, true, p));
            assert!(!valid_rescale(p, true, [out[0] + 1, out[1]]));
            assert!(!valid_rescale(p, true, [out[0], out[1] - 1]));
        }
    }
    for p @ [n, d] in [[1, 0], [128, 1], [1, 128], [255, 255], [256, 1]] {
        assert!(!valid_rescale(p, true, [n + n, d + d]));
    }
    assert!(!valid_rescale([u64::MAX, 1], true, [0, 2]));
    assert!(!valid_rescale([1, u64::MAX], true, [2, 0]));
}

#[test]
fn interval_keeps_raw_pairs_and_rejects_each_wrong_component() {
    use court::decision::valid_interval;
    for (x, out) in [
        ([1, 3, 1, 2, 0], [1, 3, 2, 5]),
        ([1, 3, 1, 2, 1], [2, 5, 1, 2]),
        ([1, 3, 2, 5, 1], [3, 8, 2, 5]),
        ([1, 2, 2, 4, 0], [1, 2, 3, 6]),
        ([0, 1, 0, 127, 1], [0, 128, 0, 127]),
        ([0, 1, 127, 1, 0], [0, 1, 127, 2]),
        ([127, 127, 127, 127, 1], [254, 254, 127, 127]),
        ([1, 2, 1, 3, 0], [1, 2, 2, 5]),
    ] {
        assert!(valid_interval(x, true, out));
        assert!(!valid_interval(x, false, out));
        for i in 0..4 {
            let mut wrong = out;
            wrong[i] ^= 1;
            assert!(!valid_interval(x, true, wrong));
        }
    }
}

#[test]
fn interval_rejects_invalid_input_even_with_matching_sums() {
    use court::decision::valid_interval;
    for [a, b, c, d, side] in [
        [1, 0, 1, 2, 1],
        [1, 3, 1, 0, 1],
        [128, 1, 0, 1, 1],
        [0, 128, 1, 1, 1],
        [1, 1, 128, 1, 1],
        [1, 1, 0, 128, 1],
        [1, 3, 1, 2, 2],
        [1, 3, 1, 2, u64::MAX],
    ] {
        assert!(!valid_interval(
            [a, b, c, d, side],
            true,
            [a + c, b + d, c, d]
        ));
    }
    assert!(!valid_interval([u64::MAX, 1, 1, 1, 1], true, [0, 2, 1, 1]));
}

#[test]
fn mediant_checks_each_order_against_the_sum() {
    use court::decision::mediant_lane;
    assert!(mediant_lane(0, 127, 127, 127));
    assert!(mediant_lane(127, 127, 254, 254));
    assert!(!mediant_lane(3, 2, 5, 4));
    assert!(!mediant_lane(3, 2, 4, 5));
    assert!(!mediant_lane(3, 2, 4, 4));
}

#[test]
fn nand_evaluation_rejects_reserved_and_future_wires() {
    use court::decision::append_gates;
    let one = u64::MAX;
    let mut w = vec![0, 0, one];
    assert!(append_gates(
        &mut w,
        &[(1, 1), (1, 2), (2, 1), (2, 2), (3, 6)]
    ));
    assert_eq!(w, [0, 0, one, one, one, one, 0, one]);
    for bad in [(1, 0), (0, 2), (3, 1), (2, 4)] {
        assert!(!append_gates(&mut vec![0, 0, one], &[bad]));
    }
}

#[test]
fn circuit_replay_drives_the_next_attempt_and_both_halt_guards() {
    use court::trace::Trace;
    use sha2::{Digest, Sha256};
    let trace = Trace::from_checkpoints(&[[0, 1, 0, 0], [1, 0, 0, 1]]).unwrap();
    let circuit = *b"OC01\x40\x02\x02\0\x02\0\x01\0\x03\0\x03\0\x43\x02\x43\x02";
    // Wire 580 twice negates the low bit of the first register.
    let zero = [1u16; 64];
    let mut one = zero;
    one[0] = 2;
    let result = [&zero[..], &zero[..], &one[..]];
    let fallback: [Vec<u16>; 3] =
        std::array::from_fn(|i| (0..64).map(|j| 3 + 64 * i as u16 + j).collect());
    let map = json!({"active":580,"result":result,"fallback":fallback});
    let args = [1u64, 0, 0, 1, 0, 0, 0, 0, 1];
    let w = args
        .into_iter()
        .flat_map(u64::to_le_bytes)
        .collect::<Vec<_>>();
    let rows = json!({"replayed":3, "functions":[
        {"name":"transfer3","witness":args,"finite":map}
    ]});
    let digest = format!("{:x}", Sha256::digest(circuit));
    let wires = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(580, result, &fallback)).unwrap())
    );
    let check = |c: &[u8], input: &[u8], rows: &serde_json::Value, outputs: &str| {
        trace.recompute(
            c,
            input,
            &serde_json::to_vec(rows).unwrap(),
            [&digest, outputs],
        )
    };
    let wire_hash = |active: u16| {
        let ordered = format!(
            r#"{{"active":{active},"result":{},"fallback":{}}}"#,
            json!(result),
            json!(fallback)
        );
        format!("{:x}", Sha256::digest(ordered))
    };
    let hash = wire_hash(580);
    check(&circuit, &w, &rows, &hash).unwrap();
    assert!(check(&circuit, &w, &rows, &wires).is_err());
    let mut changed = circuit;
    changed[12] = 1;
    assert!(check(&changed, &w, &rows, &hash).is_err());
    assert!(check(&circuit, &[0; 72], &rows, &hash).is_err());
    for item in [
        "/functions/0/finite/active",
        "/functions/0/witness/0",
        "/functions/0/witness/4",
        "/replayed",
    ] {
        let mut edited = rows.clone();
        *edited.pointer_mut(item).unwrap() = json!(2);
        assert!(check(&circuit, &w, &edited, &hash).is_err());
    }
    let mut altered = rows.clone();
    for row in altered["functions"].as_array_mut().unwrap() {
        row["finite"]["active"] = json!(2);
    }
    assert!(check(&circuit, &w, &altered, &wire_hash(2)).is_err());
    let mut reordered = rows.clone();
    reordered["functions"][0]["name"] = json!("other");
    assert!(check(&circuit, &w, &reordered, &hash).is_err());
    let mut partial = rows;
    partial["functions"].as_array_mut().unwrap().pop();
    assert!(check(&circuit, &w, &partial, &hash).is_err());
}

#[test]
fn finite_pins_reject_another_valid_witness_or_vacuous_circuit() {
    use court::finite::{Pin, bind};
    use sha2::{Digest, Sha256};
    // Input bit 0 must be set. Wire 67 computes NAND(bit0,bit0).
    let circuit = *b"OC01\x40\0\x01\0\x03\0\x43\0\x03\0\x03\0";
    let pin: Pin = toml::from_str(&format!(
        r#"
        source="example.omega"
        source_sha256="unused"
        inputs=[1]
        circuit_sha256="{:x}"
    "#,
        Sha256::digest(circuit)
    ))
    .unwrap();
    let one = 1u64.to_le_bytes();
    bind(&pin, &circuit, &one).unwrap();
    assert!(bind(&pin, &circuit, &3u64.to_le_bytes()).is_err());
    assert!(bind(&pin, &circuit, &1u64.to_be_bytes()).is_err());
    assert!(bind(&pin, &circuit, &one[..7]).is_err());
    for n in 0..circuit.len() {
        assert!(bind(&pin, &circuit[..n], &one).is_err());
    }
    let mut changed = circuit;
    changed[10] = 1; // replace the bad output with constant false
    assert!(bind(&pin, &changed, &one).is_err());
    for width in [0, 63, 65, 128] {
        assert!(!court::decision::bound_witness(width, &one, &one));
    }
}

#[test]
fn multiword_pins_preserve_unsigned_words_and_order() {
    use court::finite::{Pin, bind};
    use sha2::{Digest, Sha256};
    let circuit = *b"OC01\0\x01\0\0\x02\0\x01\0";
    let pin: Pin = toml::from_str(&format!(
        r#"
        source="example.omega"
        source_sha256="unused"
        inputs=[18446744073709551615,0,1,0]
        circuit_sha256="{:x}"
    "#,
        Sha256::digest(circuit)
    ))
    .unwrap();
    let restored: Pin = toml::from_str(&toml::to_string(&pin).unwrap()).unwrap();
    let mut bytes = [0; 32];
    bytes[..8].fill(255);
    bytes[16] = 1;
    bind(&restored, &circuit, &bytes).unwrap();
    bytes[..16].rotate_left(8);
    assert!(bind(&restored, &circuit, &bytes).is_err());
}

#[test]
fn previous_pins_admit_only_additions() {
    use court::finite::{Pins, history};
    let text = include_str!("../finite.toml");
    let old: Pins = toml::from_str(text).unwrap();
    let mut new: Pins = toml::from_str(text).unwrap();
    let first = new.remove("add").unwrap();
    assert!(history(&old, &new).is_err());
    history(&new, &old).unwrap();
    new.insert("add".into(), first);
    history(&old, &new).unwrap();
    let unpinned = text
        .lines()
        .filter(|line| !line.starts_with("wire_sha256 = "))
        .collect::<Vec<_>>()
        .join("\n");
    let earlier: Pins = toml::from_str(&unpinned).unwrap();
    history(&earlier, &new).unwrap();
    assert!(history(&old, &earlier).is_err());
    for (source, replacement) in [
        ("inputs = [1, 2]", "inputs = [1, 3]"),
        ("source_sha256 = \"", "source_sha256 = \"0"),
        ("circuit_sha256 = \"", "circuit_sha256 = \"0"),
        ("wire_sha256 = \"", "wire_sha256 = \"0"),
        ("add.omega", "alternate.omega"),
    ] {
        let changed: Pins = toml::from_str(&text.replacen(source, replacement, 1)).unwrap();
        assert!(history(&old, &changed).is_err());
    }
}

#[test]
fn public_wire_pins_include_both_branches_in_order() {
    use court::finite::{Pin, bind_wires};
    use sha2::{Digest, Sha256};

    let digest = format!(
        "{:x}",
        Sha256::digest(br#"{"input_bits":2,"active":2,"result":[[3,4]],"fallback":[[4,3]]}"#)
    );
    let pin: Pin = toml::from_str(&format!(
        "source = 'source.omega'\nsource_sha256 = ''\ncircuit_sha256 = ''\ninputs = []\nwire_sha256 = '{digest}'"
    ))
    .unwrap();
    let source = json!({
        "fallback": [[4,3]], "result": [[3,4]], "active": 2, "input_bits": 2,
        "prefix": "finite/example",
    });
    bind_wires(&pin, &source).unwrap();
    for (field, changed) in [
        ("input_bits", json!(3)),
        ("active", json!(1)),
        ("result", json!([[4, 3]])),
        ("fallback", json!([])),
    ] {
        let mut bad = source.clone();
        bad[field] = changed;
        assert!(bind_wires(&pin, &bad).is_err());
    }
    let mut swapped = source.clone();
    swapped["result"] = source["fallback"].clone();
    swapped["fallback"] = source["result"].clone();
    assert!(bind_wires(&pin, &swapped).is_err());
}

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
fn coordinate_checks_the_selected_lane_and_the_whole_point() {
    use court::decision::valid_coordinate;
    for p in [[3, 5, 8], [0, 128, 255], [255; 3], [0; 3]] {
        for (axis, value) in p.into_iter().enumerate() {
            let axis = axis as u64;
            assert!(valid_coordinate(p, axis, true, value));
            assert!(!valid_coordinate(p, axis, false, value));
            assert!(!valid_coordinate(p, axis, true, value ^ 1));
            for lane in 0..3 {
                let mut bad = p;
                bad[lane] = 256;
                assert!(!valid_coordinate(bad, axis, true, bad[axis as usize]));
            }
        }
    }
    for axis in [3, 255, 256, u64::MAX] {
        assert!(!valid_coordinate([8; 3], axis, true, 8));
    }
}

#[test]
fn both_rotations_must_match_their_own_formula_and_domain() {
    use court::decision::valid_axes;
    for p @ [x, y, z] in [[1, 2, 3], [0, 255, 128], [0; 3], [255; 3]] {
        let forward = (true, [y, z, x]);
        let inverse = (true, [z, x, y]);
        assert!(valid_axes(p, forward, inverse));
        assert!(!valid_axes(p, (false, forward.1), inverse));
        assert!(!valid_axes(p, forward, (false, inverse.1)));
        if x != y {
            assert!(!valid_axes(p, inverse, forward));
        }
        for i in 0..3 {
            let mut a = forward;
            let mut b = inverse;
            a.1[i] ^= 1;
            b.1[i] ^= 1;
            assert!(!valid_axes(p, a, inverse));
            assert!(!valid_axes(p, forward, b));
        }
    }
    for v in [256, u64::MAX] {
        for p @ [x, y, z] in [[v, 0, 0], [0, v, 0], [0, 0, v]] {
            assert!(!valid_axes(p, (true, [y, z, x]), (true, [z, x, y])));
        }
    }
}

#[test]
fn direct_wiring_requires_the_entire_axis_cycle() {
    let row = json!({
        "name": "cycle_axes", "nodes": 0, "obligations": 0,
        "active": 5000, "fallback": 0, "cases": 5000,
        "finite": {
            "active": 2, "input_bits": 192, "fallback": [],
            "result": [
                (67..=130).collect::<Vec<_>>(),
                (131..=194).collect::<Vec<_>>(),
                (3..=66).collect::<Vec<_>>()
            ]
        }
    });
    let check = |entry: serde_json::Value| {
        let name = entry["name"].as_str().unwrap().to_owned();
        let report = json!({"functions":[entry], "diff_test":5000});
        check_report(&serde_json::to_vec(&report).unwrap(), &[name], &[])
    };
    check(row.clone()).unwrap();
    let mut inverse = row.clone();
    inverse["name"] = json!("uncycle_axes");
    inverse["obligations"] = json!(3);
    inverse["finite"]["result"]
        .as_array_mut()
        .unwrap()
        .rotate_left(1);
    check(inverse.clone()).unwrap();
    for wrong in [0, 1, 2, 4] {
        let mut bad = inverse.clone();
        bad["obligations"] = json!(wrong);
        assert!(check(bad).is_err());
    }
    let pair = |rows| {
        let report = json!({"functions":rows, "diff_test":5000});
        check_report(
            &serde_json::to_vec(&report).unwrap(),
            &["cycle_axes".into(), "uncycle_axes".into()],
            &[],
        )
    };
    pair([row.clone(), inverse.clone()]).unwrap();
    assert!(pair([inverse.clone(), row.clone()]).is_err());
    for (source, other) in [(&row, &inverse), (&inverse, &row)] {
        let mut swapped = source.clone();
        swapped["finite"] = other["finite"].clone();
        assert!(check(swapped).is_err());
        let mut wrong = source.clone();
        wrong["obligations"] = other["obligations"].clone();
        assert!(check(wrong).is_err());
        for lane in 0..3 {
            for bit in 0..64 {
                let mut bad = source.clone();
                bad["finite"]["result"][lane][bit] = json!(1);
                assert!(check(bad).is_err());
            }
        }
    }
    for (path, value) in [
        ("/name", json!("add")),
        ("/nodes", json!(1)),
        ("/obligations", json!(1)),
        ("/active", json!(4999)),
        ("/fallback", json!(1)),
        ("/cases", json!(4999)),
        ("/finite", json!(null)),
        ("/finite/active", json!(1)),
        ("/finite/input_bits", json!(191)),
        ("/finite/fallback", json!([[1]])),
        ("/finite/result/0", json!([3])),
        ("/finite/result/1/63", json!(1)),
        ("/finite/result/2", json!([])),
    ] {
        for mut bad in [row.clone(), inverse.clone()] {
            *bad.pointer_mut(path).unwrap() = value.clone();
            assert!(check(bad).is_err(), "{path}");
        }
    }
}

#[test]
fn ordered_attempts_check_all_inputs_and_the_two_failed_guards() {
    use court::decision::ordered_run;
    let start = [1, 1, 0];
    let exact = [
        (0, true, [0, 1, 1]),
        (0, false, [0, 1, 1]),
        (1, true, [0, 0, 2]),
        (0, false, [0, 0, 2]),
        (1, false, [0, 0, 2]),
    ];
    assert!(ordered_run(start, &exact));
    // The same end, elapsed steps and conserved sum with rule 1 firing first.
    let mut reordered = exact;
    reordered[..3].copy_from_slice(&[
        (0, false, start),
        (1, true, [1, 0, 1]),
        (0, true, [0, 0, 2]),
    ]);
    assert!(!ordered_run(start, &reordered));
    for i in 0..exact.len() {
        let mut rows = exact.to_vec();
        rows.remove(i);
        assert!(!ordered_run(start, &rows));
        rows.insert(i, exact[i]);
        rows.insert(i, exact[i]);
        assert!(!ordered_run(start, &rows));
        for field in 0..5 {
            let mut changed = exact;
            match field {
                0 => changed[i].0 ^= 1,
                1 => changed[i].1 = !changed[i].1,
                j => changed[i].2[j - 2] += 1,
            }
            assert!(!ordered_run(start, &changed));
        }
    }
    assert!(!ordered_run([u64::MAX, 1, 0], &exact));
    assert!(ordered_run([0, 0, 2], &exact[3..]));
}

fn native_replies(rows: &[court::decision::Observation]) -> String {
    rows.iter()
        .map(|(_, hit, state)| format!("{hit} {state:?}\n"))
        .collect()
}

#[test]
fn ten_thousand_second_rule_steps_have_twenty_thousand_and_two_attempts() {
    use court::decision::{ordered_run, replay};
    use sha2::{Digest, Sha256};
    use std::io::Write;
    let mut rows = Vec::new();
    for t in 0..10000 {
        rows.push((0, false, [0, 10000 - t, t]));
        rows.push((1, true, [0, 9999 - t, t + 1]));
    }
    rows.push((0, false, [0, 0, 10000]));
    rows.push((1, false, [0, 0, 10000]));
    assert!(ordered_run([0, 10000, 0], &rows));
    let trace =
        court::trace::Trace::from_checkpoints(&[[0, 0, 10000, 0], [10000, 0, 0, 10000]]).unwrap();
    let replies = native_replies(&rows);
    let mut archive = Sha256::new();
    let mut queries = Sha256::new();
    let states = trace
        .drive(
            std::io::sink(),
            replies.as_bytes(),
            &mut archive,
            7,
            &mut queries,
        )
        .unwrap();
    assert_eq!(states, 10001);
    let mut expected = Sha256::new();
    serde_json::to_writer(&mut expected, &rows).unwrap();
    assert_eq!(archive.finalize(), expected.finalize());
    let mut expected = Sha256::new();
    for t in 0..=10000 {
        writeln!(expected, "7 0 {} {t} 0 0 0 0 0", 10000 - t).unwrap();
    }
    assert_eq!(queries.finalize(), expected.finalize());
    rows[10000].2[1] -= 1;
    assert!(!ordered_run([0, 10000, 0], &rows));
    let mut points = [
        [0, 4000, 6000, 0],
        [4001, 0, 5999, 4001],
        [10000, 0, 0, 10000],
    ];
    assert!(replay(&points));
    points[1] = [4001, 1, 5998, 4001];
    assert!(!replay(&points));
    points[1] = points[0];
    assert!(!replay(&points));
}

#[test]
fn ten_steps_require_all_earlier_guards_and_both_halt_guards() {
    use court::{decision, trace::Trace};
    let checkpoints = [[0, 4, 6, 0], [1, 3, 6, 1], [4, 0, 6, 4], [10, 0, 0, 10]];
    let trace = Trace::from_checkpoints(&checkpoints).unwrap();
    assert_eq!(decision::step([4, 6, 0]), Some((0, [3, 6, 1])));
    assert_eq!(decision::step([0, 6, 4]), Some((1, [0, 5, 5])));
    assert_eq!(decision::step([0, 0, 10]), None);
    let inputs = trace.inputs().collect::<Vec<_>>();
    assert_eq!(inputs.len(), 18);
    assert_eq!(
        &inputs[3..6],
        [
            [1, 6, 3, 1, 0, 0, 0, 0, 1],
            [0, 6, 4, 1, 0, 0, 0, 0, 1],
            [0, 6, 4, 0, 1, 0, 0, 0, 1]
        ]
    );
    assert_eq!(
        &inputs[16..],
        [[0, 0, 10, 1, 0, 0, 0, 0, 1], [0, 0, 10, 0, 1, 0, 0, 0, 1]]
    );
    assert_eq!(trace.segment(0).unwrap().declarations.lines().count(), 207);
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
fn total_requests_follow_only_successful_transitions() {
    use court::trace::Trace;
    let trace = Trace::from_checkpoints(&[[0, 1, 1, 2], [2, 0, 0, 4]]).unwrap();
    let attempts = [
        (0, true, [0, 1, 3]),
        (0, false, [0, 1, 3]),
        (1, true, [0, 0, 4]),
        (0, false, [0, 0, 4]),
        (1, false, [0, 0, 4]),
    ];
    trace.check_native(&attempts).unwrap();
    let mut input = Vec::new();
    let replies = "true [0,1,3]\nfalse [0,1,3]\ntrue [0,0,4]\nfalse [0,0,4]\nfalse [0,0,4]\n";
    let mut archive = Vec::new();
    let states = trace
        .drive(
            std::io::sink(),
            replies.as_bytes(),
            &mut archive,
            7,
            &mut input,
        )
        .unwrap();
    assert_eq!(states, 3);
    assert_eq!(archive, serde_json::to_vec(&attempts).unwrap());
    assert_eq!(
        input,
        b"7 1 1 2 0 0 0 0 0\n7 0 1 3 0 0 0 0 0\n7 0 0 4 0 0 0 0 0\n"
    );
    let mut lines = "true [4]\ntrue [4]\ntrue [4]\nclock".as_bytes();
    assert_eq!(trace.read_totals(states, &mut lines).unwrap(), 4);
    assert_eq!(lines, b"clock");
    for count in [2, 4] {
        let data = "true [4]\n".repeat(count);
        assert!(trace.read_totals(count, &mut data.as_bytes()).is_err());
    }
    for i in 0..states {
        for bad in ["false [4]", "true [5]", "true [4,4]", "true 4", ""] {
            let mut rows = ["true [4]"; 3];
            rows[i] = bad;
            assert!(
                trace
                    .read_totals(states, &mut rows.join("\n").as_bytes())
                    .is_err()
            );
        }
    }
    let invalid = replies.replacen("[0,1,3]", "[0,1,4]", 1);
    let mut queued = Vec::new();
    assert!(
        trace
            .drive(
                std::io::sink(),
                invalid.as_bytes(),
                std::io::sink(),
                7,
                &mut queued,
            )
            .is_err()
    );
    assert_eq!(queued, b"7 1 1 2 0 0 0 0 0\n");
    // Both streams fit the buffer. The short write only surfaces during flush.
    let drive = |archive: &mut [u8], queries: &mut [u8]| {
        trace.drive(
            std::io::sink(),
            replies.as_bytes(),
            std::io::BufWriter::new(archive),
            7,
            std::io::BufWriter::new(queries),
        )
    };
    assert!(drive(&mut [0; 1], &mut [0; 128]).is_err());
    assert!(drive(&mut [0; 128], &mut [0; 1]).is_err());
}

#[test]
fn native_chain_consumes_each_reply_and_checks_halt() {
    use court::trace::Trace;
    let trace = Trace::from_checkpoints(&[[0, 1, 1, 0], [2, 0, 0, 2]]).unwrap();
    let replies =
        "true [0, 1, 1]\nfalse [0, 1, 1]\ntrue [0, 0, 2]\nfalse [0, 0, 2]\nfalse [0, 0, 2]\n";
    let mut requests = Vec::new();
    let mut archive = Vec::new();
    let drive = |requests: &mut Vec<u8>, data: &str, json: &mut Vec<u8>| {
        trace.drive(requests, data.as_bytes(), json, 7, std::io::sink())
    };
    assert_eq!(drive(&mut requests, replies, &mut archive).unwrap(), 3);
    assert_eq!(
        archive,
        b"[[0,true,[0,1,1]],[0,false,[0,1,1]],[1,true,[0,0,2]],[0,false,[0,0,2]],[1,false,[0,0,2]]]"
    );
    let rows: Vec<court::decision::Observation> = serde_json::from_slice(&archive).unwrap();
    assert_eq!(
        String::from_utf8(requests).unwrap(),
        concat!(
            "0 1 1 0 1 0 0 0 0 1\n",
            "0 0 1 1 1 0 0 0 0 1\n",
            "0 0 1 1 0 1 0 0 0 1\n",
            "0 0 0 2 1 0 0 0 0 1\n",
            "0 0 0 2 0 1 0 0 0 1\n",
        )
    );
    trace.check_native(&rows).unwrap();
    let padded = |n: usize| {
        let padding = " ".repeat(n - "true [0, 1, 1]\n".len());
        replies.replacen("true ", &format!("true {padding}"), 1)
    };
    drive(&mut Vec::new(), &padded(128), &mut Vec::new()).unwrap();
    for invalid in [
        padded(129),
        replies.replacen("true", "false", 1),
        replies.replacen("0, 1, 1", "1, 0, 1", 1),
        replies.replacen("false [0, 1, 1]", "false [0, 0, 1]", 1),
        replies.replacen("true", "bad", 1),
        replies.replacen("true ", &format!("true {}", " ".repeat(4096)), 1),
        replies.lines().take(4).collect::<Vec<_>>().join("\n"),
        replies.replacen("false [0, 0, 2]", "true [0, 0, 2]", 1),
        replies[..replies.len() - 2].to_owned(),
        replies.trim_end().to_owned(),
        format!("{replies}false [0, 0, 2]\n"),
    ] {
        assert!(drive(&mut Vec::new(), &invalid, &mut Vec::new()).is_err());
    }
    for index in 0..rows.len() {
        let mut wrong = rows.clone();
        wrong[index].0 = 1 - wrong[index].0;
        assert!(trace.check_native(&wrong).is_err());
        wrong[index] = rows[index];
        wrong[index].1 = !wrong[index].1;
        assert!(trace.check_native(&wrong).is_err());
        wrong[index] = rows[index];
        wrong[index].2[2] += 1;
        assert!(trace.check_native(&wrong).is_err());
    }
    assert!(trace.check_native(&rows[..4]).is_err());
    let mut extra = rows.clone();
    extra.push(rows[4]);
    assert!(trace.check_native(&extra).is_err());
}

#[test]
fn native_reader_keeps_the_second_halt_guard_across_segments() {
    use court::{decision::Observation, trace::Trace};
    let trace = Trace::from_checkpoints(&[[0, 1, 127, 0], [128, 0, 0, 128]]).unwrap();
    let mut rows: Vec<Observation> = vec![(0, true, [0, 127, 1])];
    for e5 in 1..=127 {
        rows.push((0, false, [0, 128 - e5, e5]));
        rows.push((1, true, [0, 127 - e5, e5 + 1]));
    }
    rows.push((0, false, [0, 0, 128]));
    rows.push((1, false, [0, 0, 128]));
    assert_eq!(rows.len(), 257);

    let replies = native_replies(&rows);
    let mut archive = Vec::new();
    let states = trace
        .drive(
            std::io::sink(),
            std::io::BufReader::with_capacity(1, replies.as_bytes()),
            &mut archive,
            7,
            std::io::sink(),
        )
        .unwrap();
    assert_eq!(states, 129);
    assert_eq!(archive, serde_json::to_vec(&rows).unwrap());

    let check = |attempts: &[Observation]| {
        trace.check_native_reader(serde_json::to_vec(attempts).unwrap().as_slice())
    };
    check(&rows).unwrap();
    for (index, replacement) in [
        (254, (1, true, [0, 1, 127])),
        (255, (0, false, [0, 1, 127])),
        (256, (0, false, [0, 0, 128])),
        (256, (1, true, [0, 0, 128])),
        (256, (1, false, [0, 1, 127])),
    ] {
        let mut changed = rows.clone();
        changed[index] = replacement;
        assert!(check(&changed).is_err(), "row {index}: {replacement:?}");
    }
    assert!(check(&rows[..256]).is_err());
    rows.push(rows[256]);
    assert!(check(&rows).is_err());
}

#[test]
fn native_reader_consumes_one_complete_json_array_across_short_reads() {
    use court::trace::Trace;
    use std::io::Read;
    let trace = Trace::from_checkpoints(&[[0, 1, 0, 0], [1, 0, 0, 1]]).unwrap();
    let valid = "[[0,true,[0,0,1]],[0,false,[0,0,1]],[1,false,[0,0,1]]]";
    for split in 1..valid.len() {
        let (left, right) = valid.as_bytes().split_at(split);
        trace.check_native_reader(left.chain(right)).unwrap();
    }
    let check = |input: &str| trace.check_native_reader(input.as_bytes());
    check(&format!(" \n{valid}\t\n")).unwrap();
    for bad in [
        "",
        "[]",
        "null",
        &valid[..valid.len() - 1],
        &valid.replace("true", "1"),
        &format!("{valid} []"),
        &format!("{valid}!"),
    ] {
        assert!(check(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn long_trace_keeps_every_attempt_across_segments() {
    use court::trace::Trace;
    let trace = Trace::from_checkpoints(&[[0, 0, 186, 0], [186, 0, 0, 186]]).unwrap();
    let mut inputs = trace.inputs();
    assert_eq!(inputs.len(), 374);
    assert_eq!(inputs.nth(255).unwrap(), [0, 59, 127, 0, 1, 0, 0, 0, 1]);
    assert_eq!(inputs.next().unwrap(), [0, 58, 128, 1, 0, 0, 0, 0, 1]);
    let first = trace.segment(0).unwrap();
    let last = trace.segment(256).unwrap();
    assert_eq!(first.declarations.lines().count(), 2816);
    assert_eq!(last.declarations.lines().count(), 1291);
    assert!(last.commands.contains("replay373_sound"));
    assert!(trace.segment(374).is_err());
    let check = |files: &[&str]| trace.check_files(files.iter().map(|s| Ok(s.into())));
    let mut files = ["0.mm1", "256.mm0", "0.mmb", "256.mm1", "0.mm0", "256.mmb"];
    check(&files).unwrap();
    assert!(check(&files[..5]).is_err());
    for name in [
        "512.mmb",
        "255.mmb",
        "0256.mmb",
        "+256.mmb",
        "256.mm2",
        "256.mmb.bak",
    ] {
        files[5] = name;
        assert!(check(&files).is_err(), "{name}");
    }
    use sha2::{Digest, Sha256};
    let hash = format!("{:x}", Sha256::digest(b"tactic"));
    let commands = format!("\ntactic\ndo {{\n{}", first.commands);
    first
        .bind("", &first.declarations, &commands, &hash)
        .unwrap();
    assert!(
        last.bind("", &first.declarations, &commands, &hash)
            .is_err()
    );
    assert!(last.bind("", &last.declarations, &commands, &hash).is_err());
    let boundary = Trace::from_checkpoints(&[[0, 0, 127, 0], [127, 0, 0, 127]]).unwrap();
    assert_eq!(boundary.inputs().len(), 256);
    boundary
        .check_files(
            ["0.mm0", "0.mm1", "0.mmb"]
                .into_iter()
                .map(|s| Ok(s.into())),
        )
        .unwrap();
    let split = Trace::from_checkpoints(&[[0, 1, 127, 0], [128, 0, 0, 128]]).unwrap();
    assert_eq!(split.inputs().len(), 257);
    assert_eq!(
        split.inputs().nth(256).unwrap(),
        [0, 0, 128, 0, 1, 0, 0, 0, 1]
    );
    assert_eq!(split.segment(256).unwrap().declarations.lines().count(), 8);
    let max = Trace::from_checkpoints(&[[0, 0, 10000, 0], [10000, 0, 0, 10000]]).unwrap();
    assert_eq!(max.inputs().len(), 20002);
    max.check_files((0..79).flat_map(|i| {
        ["mm0", "mm1", "mmb"].map(move |ext| Ok(format!("{}.{ext}", 256 * i).into()))
    }))
    .unwrap();
    assert!(
        max.segment(19968)
            .unwrap()
            .commands
            .contains("replay20001_sound")
    );
}

#[test]
fn unrelated_valid_arithmetic_cannot_replace_a_trace() {
    use court::trace::Trace;
    use sha2::{Digest, Sha256};
    let trace = Trace::from_checkpoints(&[[0, 1, 1, 0], [2, 0, 0, 2]]).unwrap();
    let other = Trace::from_checkpoints(&[[0, 2, 0, 0], [2, 0, 0, 2]]).unwrap();
    let hash = format!("{:x}", Sha256::digest(b"tactic"));
    let trace = trace.segment(0).unwrap();
    let other = other.segment(0).unwrap();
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
                &proof.replace("replay0", "replay1"),
                &hash
            )
            .is_err()
    );
}

fn reference_table() -> Vec<u8> {
    let mut rows = Vec::with_capacity(130560);
    for n in 0..=u8::MAX {
        for d in 1..=u8::MAX {
            rows.extend([u8::from(n >= d), n.checked_sub(d).unwrap_or(n)]);
        }
    }
    rows
}

#[test]
fn driver_output_requires_every_table_row_and_eof() {
    use court::{read_tables, trace::Trace};
    use std::fmt::Write;
    let trace = Trace::from_checkpoints(&[[0, 1, 0, 0], [1, 0, 0, 1]]).unwrap();
    let mut data = "true [1]\ntrue [1]\n".to_owned();
    data.push_str("true [2, 3, 1]\ntrue [3, 1, 2]\n");
    data.push_str("true [1]\ntrue [2]\ntrue [3]\n");
    data.push_str("true [5, 0, 5]\n");
    data.push_str("true [0, 3, 3]\n");
    for (pair, left, right) in [
        ([2, 5], [1, 3, 2, 5], [2, 5, 1, 2]),
        ([127, 128], [0, 1, 127, 128], [127, 128, 127, 127]),
        ([254, 128], [127, 127, 254, 128], [254, 128, 127, 1]),
        ([5, 254], [2, 127, 5, 254], [5, 254, 3, 127]),
    ] {
        writeln!(data, "true {pair:?}\ntrue {pair:?}").unwrap();
        writeln!(data, "true {left:?}\ntrue {right:?}").unwrap();
    }
    data.push_str("false [0, 0]\ntrue [0, 0]\ntrue [0, 0]\nfalse [0, 0]\ntrue [1, 0]\n");
    data.push_str("true [18446744073709551615, 0]\ntrue [18446744073709551615, 1]\n");
    data.push_str("true [18446744073709551615, 18446744073709551615]\ntrue [1, 0]\n");
    data.push_str("true [5]\ntrue [0]\ntrue [255]\nfalse [0]\nfalse [0]\n");
    data.push_str("true [2, 12]\ntrue [0, 10]\ntrue [245, 255]\nfalse [0, 0]\nfalse [0, 0]\n");
    data.push_str("true [3]\ntrue [1]\ntrue [2]\n");
    let expected = reference_table();
    for row in expected.chunks_exact(2) {
        writeln!(data, "{} [{}]", row[0] != 0, row[1]).unwrap();
    }
    let mut bytes = Vec::new();
    let (sum, clock) = read_tables(&trace, 2, data.as_bytes(), &mut bytes).unwrap();
    assert_eq!(sum, 1);
    assert_eq!(clock, [1, 3, 1, 1, 1, 2]);
    assert_eq!(bytes, expected);
    let reject = |s: &str| assert!(read_tables(&trace, 2, s.as_bytes(), std::io::sink()).is_err());
    reject(data.strip_prefix("true [1]\n").unwrap());
    reject(&format!("true [1]\n{data}"));
    reject(&data.replacen("true [2, 3, 1]", "false [2, 3, 1]", 1));
    reject(&data.replacen("true [3, 1, 2]", "true [2, 3, 1]", 1));
    reject(&data.replacen("true [2]\ntrue [3]", "true [3]\ntrue [2]", 1));
    reject(&data.replacen("true [2]", "false [2]", 1));
    reject(&data.replacen("true [5, 0, 5]", "false [5, 0, 5]", 1));
    reject(&data.replacen("[5, 0, 5]", "[0, 5, 5]", 1));
    reject(&data.replacen("true [0, 3, 3]", "false [0, 3, 3]", 1));
    reject(&data.replacen("[0, 3, 3]", "[0, 2, 3]", 1));
    reject(&data.replacen("true [2, 5]", "false [2, 5]", 1));
    reject(&data.replacen("true [1, 3, 2, 5]", "false [1, 3, 2, 5]", 1));
    reject(&data.replacen("[1, 3, 2, 5]", "[2, 5, 1, 2]", 1));
    reject(&data.replacen("[2, 5, 1, 2]", "[2, 5, 1, 3]", 1));
    reject(&data.replacen("false [0, 0]", "false [1, 0]", 1));
    reject(&data.replacen("true [0, 0]", "false [0, 0]", 1));
    reject(&data.replacen("[18446744073709551615, 1]", "[18446744073709551615, 2]", 1));
    reject(&data.replacen("true [0]", "false [0]", 1));
    reject(&data.replacen("true [255]", "true [254]", 1));
    reject(&data.replacen("false [0]", "true [0]", 1));
    reject(&data.replacen("true [2, 12]", "true [12, 2]", 1));
    reject(&data.replacen("true [245, 255]", "true [245, 254]", 1));
    reject(&data.replacen("false [0, 0]\ntrue [3]", "true [0, 0]\ntrue [3]", 1));
    reject(&data.replacen("true [3]\ntrue [1]", "true [1]\ntrue [1]", 1));
    reject(&data.replacen("true [2]\nfalse [0]", "true [2]\nfalse [1]", 1));
    reject(data.strip_suffix("true [0]\n").unwrap());
    reject(data.trim_end());
    reject(&format!("{data}true [0]\n"));
    assert!(read_tables(&trace, 2, data.as_bytes(), &mut [0u8; 1][..]).is_err());
    assert!(!court::decision::valid_rat_row(65280, 1, 255));
}

#[test]
#[cfg(unix)]
fn driver_waits_even_after_parse_failure_and_requires_success() {
    use court::finish_driver;
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;
    for parsed in [true, false] {
        for code in [0, 1] {
            let mut waited = false;
            let result =
                finish_driver("mock", parsed.then_some(()).ok_or("bad row".into()), || {
                    waited = true;
                    Ok(ExitStatus::from_raw(code << 8))
                });
            assert!(waited);
            assert_eq!(result.is_ok(), parsed && code == 0);
            if !parsed {
                assert!(result.unwrap_err().to_string().contains("bad row"));
            }
        }
    }
    assert!(finish_driver("mock", Ok(()), || Err(std::io::Error::other("wait failed"))).is_err());
}

#[test]
fn rational_table_must_cover_both_branches_exactly() {
    use court::decision::*;
    let mut rows = reference_table();
    assert!(valid_table(&rows));
    assert!(!valid_table(&rows[2..]));
    for i in [0, 1, 510, 511, 130558, 130559] {
        rows[i] ^= 1;
        assert!(!valid_table(&rows));
        rows[i] ^= 1;
    }
    for b in 1..=8 {
        let limit = 1u16 << b;
        assert!(fits(b, limit - 1, limit - 1));
        assert!(!fits(b, limit, 1));
        assert!(!fits(b, 1, limit));
    }
    assert_eq!(fraction(&rows, 0, 1, 1), None);
    assert_eq!(fraction(&rows, 9, 1, 1), None);
    assert_eq!(fraction(&rows, 8, 1, 0), None);
    assert_eq!(fraction(&rows, 8, 12, 8), Some(vec![1, 2]));
    assert_eq!(valuation(&rows, 8, 12, 8, 2), Some(-1));
    for p in [0, 1, 4, 9, 25, 255, 256] {
        assert_eq!(valuation(&rows, 8, 12, 8, p), None);
    }
}

#[test]
fn every_pair_replays_the_euclidean_algorithm() {
    use court::decision::*;
    fn ord(mut a: u16, p: u16) -> i16 {
        assert!(a > 0);
        let mut count = 0;
        while a % p == 0 {
            a /= p;
            count += 1;
        }
        count
    }
    let rows = reference_table();
    for n in 0..=255 {
        for d in 1..=255 {
            let (mut a, mut b) = (n, d);
            let mut digits = Vec::new();
            while b > 0 {
                digits.push(a / b);
                (a, b) = (b, a % b);
            }
            assert_eq!(fraction(&rows, 8, n, d).unwrap(), digits);
            for p in [2, 3, 5] {
                let expected = (n != 0).then(|| ord(n, p) - ord(d, p));
                assert_eq!(valuation(&rows, 8, n, d, p), expected);
            }
        }
    }
}

#[test]
fn signed_actions_preserve_neighbor_arcs_and_are_closed() {
    use court::decision::{arc, bounds, read_axis, valid_symmetry};
    // Images of X, Y, Z in output space, in driver order.
    let mut actions = std::collections::BTreeMap::new();
    for (order, [a, b, c]) in [
        [1, 2, 3],
        [1, 3, 2],
        [2, 1, 3],
        [3, 1, 2],
        [2, 3, 1],
        [3, 2, 1],
    ]
    .into_iter()
    .enumerate()
    {
        for sx in [-1, 1] {
            for sy in [-1, 1] {
                for sz in [-1, 1] {
                    let action: [i8; 3] = [a * sx, b * sy, c * sz];
                    let [u, v, w] = action.map(|d| u64::from(d < 0));
                    let image = |[x, y, z]: [u64; 3]| {
                        let mut out = [4; 3];
                        for (d, value) in action.into_iter().zip([x, y, z]) {
                            out[d.unsigned_abs() as usize - 1] =
                                if d < 0 { 8 - value } else { value };
                        }
                        assert!(valid_symmetry([x, y, z, u, v, w, order as u64], true, out));
                        out
                    };
                    let points: Vec<_> = (0..729)
                        .map(|i| image([i % 9, i / 9 % 9, i / 81]))
                        .collect();
                    for (i, point) in points.iter().enumerate() {
                        for step in [1, 9, 81] {
                            if i / step % 9 < 8 {
                                let next = points[i + step];
                                let distance: u64 =
                                    (0..3).map(|j| point[j].abs_diff(next[j])).sum();
                                assert_eq!(distance, 1);
                            }
                        }
                    }
                    assert!(actions.insert(action, points).is_none());
                    assert_eq!(arc(action, 4), Some((3, 4)));
                    for v in action {
                        assert_eq!(read_axis(v).unwrap().0, 1);
                    }
                    assert_eq!(bounds(action, 3), bounds(action, 4));
                }
            }
        }
    }
    assert_eq!(actions.len(), 48);
    let compose = |a: [i8; 3], b: [i8; 3]| a.map(|v| v.signum() * b[v.unsigned_abs() as usize - 1]);
    for (&a, first) in &actions {
        let mut inverses = 0;
        for (&b, second) in &actions {
            let product = compose(a, b);
            let combined = &actions[&product];
            for (i, &[x, y, z]) in first.iter().enumerate() {
                assert_eq!(second[(x + 9 * y + 81 * z) as usize], combined[i]);
            }
            if product == [1, 2, 3] {
                assert_eq!(compose(b, a), [1, 2, 3]);
                inverses += 1;
            }
        }
        assert_eq!(inverses, 1);
    }
    for bad in [[0, 1, 2], [-1, 1, 2], [1, 2, 4], [i8::MIN, 1, 2]] {
        assert_eq!(arc(bad, 4), None);
        assert_eq!(bounds(bad, 3), None);
    }
    assert_eq!(arc([1, 2, 3], 0), None);
}

#[test]
fn chamber_preserves_ties_and_has_35_representatives() {
    use court::decision::valid_chamber;
    let mut reps = std::collections::BTreeSet::new();
    for k in 0..729u64 {
        let p = [k % 9, k / 9 % 9, k / 81];
        let mut r = p.map(|v| v.min(8 - v));
        r.sort_unstable();
        assert!(valid_chamber(p, true, r));
        assert!(valid_chamber(r, true, r));
        assert!(!valid_chamber(p, false, r));
        for i in 0..3 {
            let mut wrong = r;
            wrong[i] ^= 1;
            assert!(!valid_chamber(p, true, wrong));
        }
        reps.insert(r);
    }
    assert_eq!(reps.len(), 35);
    assert!(!valid_chamber([3, 5, 8], true, [3, 0, 3]));
    for i in 0..3 {
        for bad in [9, 15, 16, u64::MAX] {
            let mut p = [4; 3];
            p[i] = bad;
            assert!(!valid_chamber(p, true, [4; 3]));
            assert!(!valid_chamber([4; 3], true, p));
        }
    }
}

#[test]
fn symmetry_rejects_invalid_inputs_and_wrong_images() {
    use court::decision::valid_symmetry;
    let p = [3, 5, 8, 1, 0, 1, 3];
    let out = [5, 0, 5];
    assert!(valid_symmetry(p, true, out));
    assert!(!valid_symmetry(p, false, out));
    for lane in 0..3 {
        let mut wrong = out;
        wrong[lane] ^= 1;
        assert!(!valid_symmetry(p, true, wrong));
    }
    for (i, limit) in [9, 9, 9, 2, 2, 2, 6].into_iter().enumerate() {
        for bad in [limit, u64::MAX] {
            let mut input = [4, 4, 4, 0, 0, 0, 0];
            input[i] = bad;
            assert!(!valid_symmetry(input, true, [4; 3]));
        }
    }
}

#[test]
fn synchronized_observations_match_the_two_certified_witnesses() {
    use court::decision::{bounds, row};
    let mirror = [2, 1, 3];
    assert_ne!(bounds(mirror, 0), bounds(mirror, 1));
    assert_eq!(bounds(mirror, 3), Some([(0, 2), (-2, 0), (0, 0), (0, 0)]));
    assert_eq!(bounds(mirror, 3), bounds(mirror, 4));
    assert_eq!(bounds(mirror, 5), None);
    assert_eq!(row((1, 3), (2, 1), (-1, 2)), (0, 0));
    let mut dag: Dag = serde_json::from_str(include_str!("../theorem_dag.json")).unwrap();
    court::projection(&dag).unwrap();
    for (name, _) in dag
        .iter()
        .filter(|(name, _)| name.starts_with("axis_cost_"))
    {
        let mut altered: Dag = serde_json::from_str(include_str!("../theorem_dag.json")).unwrap();
        altered.get_mut(name).unwrap().signature = dag["clock_gap_sound"].signature.clone();
        assert!(court::projection(&altered).is_err(), "{name}");
    }
    let wrong = dag["arc3_sound"].signature.clone();
    dag.get_mut("clock_gap_sound").unwrap().signature = wrong;
    assert!(court::projection(&dag).is_err());
}

#[test]
fn generated_axis_costs_match_both_directions() {
    use court::decision::valid_clock;
    let rows = [1, 3, 1, 1, 1, 2];
    assert!(valid_clock(&rows));
    for i in 0..rows.len() {
        let mut altered = rows;
        altered[i] ^= 1;
        assert!(!valid_clock(&altered));
        assert!(!valid_clock(&rows[..i]));
    }
    assert!(!valid_clock(&[1, 1, 1, 3, 1, 2]));
    assert!(!valid_clock(&[1, 3, 1, 1, 1, 2, 1, 2]));
}

#[test]
fn substitution_outputs_require_a_retained_image() {
    use court::decision::mapped_wire;
    // Two constants, one input, then a retained gate, a deletion and XOR -> false.
    let table = [4, 0, 1];
    for (src, image) in [(1, 1), (2, 2), (3, 3), (4, 4), (6, 1)] {
        assert!(mapped_wire(1, &table, src, image));
        assert!(!mapped_wire(1, &table, src, image + 1));
    }
    for (src, image) in [(0, 0), (5, 0), (5, 1), (7, 1), (u16::MAX, 1)] {
        assert!(!mapped_wire(1, &table, src, image));
    }
}

#[test]
fn mapped_outputs_keep_lane_order_and_exclude_site_records() {
    use court::finite::check_images;
    // Only exercise the public-wire reader. L0 checks actual NAND replacement proofs.
    let before = b"OC01\x01\0\x01\0\x02\0\x01\0\x03\0\x03\0";
    let mut plan = b"OS01\x01\0".to_vec();
    plan.extend([2, 0, 3, 0, 4, 0, 5, 0, 6, 0]);
    let mut row = json!({
        "input_bits": 1, "active": 2, "result": [vec![1; 64], vec![3; 64]], "fallback": [vec![3; 64]],
        "substitution": {
            "format": "OS01", "lemma": "finite/xor-self", "sites": 1,
            "before": {"active": 2, "result": [vec![4; 64], vec![3; 64]], "fallback": [vec![3; 64]]}
        }
    });
    let check = |p: &[u8], row: &serde_json::Value| {
        check_images(before, p, &serde_json::to_vec(row).unwrap())
    };
    check(&plan, &row).unwrap();
    for n in 0..plan.len() {
        assert!(check(&plan[..n], &row).is_err());
    }
    for (key, bad) in [
        ("/active", json!(1)),
        ("/result/0/63", json!(2)),
        ("/fallback/0/1", json!(1)),
        ("/fallback", json!([])),
        ("/result/0", json!(vec![1; 63])),
        ("/substitution/sites", json!(2)),
        ("/substitution/before/active", json!(5)),
    ] {
        let mut changed = row.clone();
        *changed.pointer_mut(key).unwrap() = bad;
        assert!(check(&plan, &changed).is_err(), "{key}");
    }
    row["result"].as_array_mut().unwrap().reverse();
    assert!(check(&plan, &row).is_err());
}

#[test]
fn axis_reports_bind_all_three_outputs_to_the_pinned_circuits() {
    check_axis_report("symmetry", 448, [8824, 9144, 9464], 26, 47);
    check_axis_report("chamber", 192, [6025, 6345, 5195], 15, 27);
}

fn check_axis_report(name: &str, bits: u16, starts: [u16; 3], nodes: u16, obligations: u16) {
    let wires = starts.map(|first| (0..64).map(|i| first + i * 5).collect::<Vec<_>>());
    let row = json!({
        "name": name, "nodes": nodes, "obligations": obligations,
        "active": 5000, "fallback": 0, "cases": 5000,
        "finite": {"active": 2, "input_bits": bits, "fallback": [], "result": wires}
    });
    let check = |entry| {
        let report = json!({"functions":[entry], "diff_test":5000});
        check_report(&serde_json::to_vec(&report).unwrap(), &[name.into()], &[])
    };
    check(row.clone()).unwrap();
    for (a, b) in [(0, 1), (1, 2), (0, 2)] {
        let mut swapped = row.clone();
        swapped["finite"]["result"]
            .as_array_mut()
            .unwrap()
            .swap(a, b);
        assert!(check(swapped).is_err(), "{name} swapped {a} and {b}");
    }
    for (axis, lane) in wires.iter().enumerate() {
        for (i, wire) in lane.iter().enumerate() {
            let mut bad = row.clone();
            bad["finite"]["result"][axis][i] = json!(wire - 1);
            assert!(check(bad).is_err(), "{name} axis {axis} bit {i}");
        }
    }
    for (key, value) in [
        ("/finite/input_bits", json!(bits - 1)),
        ("/finite/active", json!(1)),
        ("/finite/fallback", json!([[1]])),
        ("/finite", json!(null)),
        ("/nodes", json!(0)),
    ] {
        let mut changed = row.clone();
        *changed.pointer_mut(key).unwrap() = value;
        assert!(check(changed).is_err(), "{key}");
    }
}
