//! Fixed long run. Only the builder executes generated Rust.
use super::{Lock, Result, build_checker, check_report, compiler, decision, run, trace};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufReader, Read},
    path::Path,
    process::Command,
    time::Instant,
};

const DIR: &str = "target/checkpoints";
const INITIAL: [u64; 3] = [400_000_003, 599_999_997, 0];
const HITS: u64 = 1_000_000_000;
const STRIDE: u64 = 10_000;
const ATTEMPTS: u64 = 1_599_999_999;
const INPUT: [u64; 9] = [INITIAL[0], INITIAL[1], INITIAL[2], 1, 0, 0, 0, 0, 1];
const CIRCUIT: &str = "b7b48600dfed7105aaf902aed5031e7de230be3af23745cf5c6194eb8252f7b1";
const WITNESS: &str = "d5facfff9d996321f76365ca825da4fdf9e0acaaeeed1100820b8ea4edc19603";
const OUTPUTS: &str = "a68e539f3fea6c7e82d30b97a0faf622c686e225974e4dd7609d64f206b1630d";

#[derive(Deserialize)]
struct Report {
    functions: [trace::Attempt; 1],
}

// verus-boundary 1729534c2c56b3af68c61508985e6339b4fbcee94c00f9de7111c4a56f9d8672 Authenticate the fixed circuit, reviewed output order and exact nine input words
pub fn bind(circuit: &[u8], outputs: &[u8], witness: &[u8]) -> Result<()> {
    let expected: Vec<_> = INPUT.into_iter().flat_map(u64::to_le_bytes).collect();
    if !decision::bound_witness(576, &expected, witness) {
        return Err("wrong initial transfer3 witness".into());
    }
    for (data, pin, label) in [
        (circuit, CIRCUIT, "circuit"),
        (outputs, OUTPUTS, "outputs"),
        (witness, WITNESS, "witness"),
    ] {
        let digest = format!("{:x}", Sha256::digest(data));
        if !decision::preserved(pin, Some(&digest)) {
            return Err(format!("unexpected transfer3 {label} digest {digest}").into());
        }
    }
    Ok(())
}

/// Bit k of 64 consecutive integers. Low bits repeat within a word.
/// Higher bits cross at most one aligned block boundary.
// verus-boundary 89d1bd25fe8159c485bf0b2852aa59810b662b538f7134ff9e138fdc15b63eb8 Transpose a consecutive run of register values into one packed input or output wire
pub fn plane(base: u64, change: i8, k: u32) -> u64 {
    const MASKS: [u64; 6] = [
        0xaaaa_aaaa_aaaa_aaaa,
        0xcccc_cccc_cccc_cccc,
        0xf0f0_f0f0_f0f0_f0f0,
        0xff00_ff00_ff00_ff00,
        0xffff_0000_ffff_0000,
        0xffff_ffff_0000_0000,
    ];
    let broadcast = |x: u64| 0u64.wrapping_sub((x >> k) & 1);
    let increasing = |x: u64| {
        let r = (x % 64) as u32;
        if k < 6 {
            MASKS[k as usize].rotate_right(r)
        } else if r == 0 {
            broadcast(x)
        } else {
            (broadcast(x) >> r) | (broadcast(x.wrapping_add(64)) << (64 - r))
        }
    };
    match change {
        1 => increasing(base),
        -1 => increasing(base.wrapping_sub(63)).reverse_bits(),
        _ => broadcast(base),
    }
}

pub struct Packed {
    circuit: trace::Circuit,
    map: trace::Outputs,
}

// The second rule's hits are paired with first-rule misses on the same state.
const GROUPS: [u64; 5] = [INITIAL[0], INITIAL[1], INITIAL[1], 1, 1];

impl Packed {
    // verus-boundary 844ee80bae2455989bdcf85cd14bbc87036386f982f942db263164cdc295804e Decode the pinned OC01 circuit and reject reserved, absent and malformed output wires
    pub fn decode(circuit: &[u8], outputs: &[u8]) -> Result<Self> {
        let circuit = trace::Circuit::decode(circuit, 576)?;
        let map: trace::Outputs = serde_json::from_slice(outputs)?;
        let valid = |n: usize| (1..579 + circuit.gates.len()).contains(&n);
        if !valid(circuit.filter)
            || !valid(circuit.bad)
            || !valid(map.active.into())
            || map
                .result
                .iter()
                .chain(&map.fallback)
                .any(|v| v.len() != 64 || v.iter().any(|&bit| !valid(bit.into())))
        {
            return Err("invalid transfer3 output wiring".into());
        }
        Ok(Self { circuit, map })
    }

    // verus-boundary 2e353f476ae41d05a65e2d52898abf41578bfda12c7d6e2e39f3f643778468cf Assemble every input column and compare active, filter, bad and each selected output after append_gates
    pub fn batch(&self, w: &mut Vec<u64>, group: usize, i: u64) -> bool {
        let Some(&length) = GROUPS.get(group) else {
            return false;
        };
        if i >= length {
            return false;
        }
        let mask = u64::MAX >> (64 - (length - i).min(64));
        let [a, b, _] = INITIAL;
        let (mut state, change, rule, hit) = match group {
            0 => ([a - i, b, i], [-1, 0, 1], 0, true),
            1 => ([0, b - i, a + i], [0, -1, 1], 0, false),
            2 => ([0, b - i, a + i], [0, -1, 1], 1, true),
            _ => ([0, 0, a + b], [0, 0, 0], group - 3, false),
        };
        // Reserved, false, true, then nine little-endian 64-bit words.
        w.clear();
        w.resize(579, 0);
        w[2] = u64::MAX;
        for j in 0..3 {
            for k in 0..64 {
                w[3 + 64 * j + k] = plane(state[j], change[j], k as u32);
            }
        }
        w[3 + 64 * (3 + rule)] = u64::MAX;
        w[3 + 64 * 8] = u64::MAX;
        if !decision::append_gates(w, &self.circuit.gates)
            || w[self.circuit.filter] & mask != mask
            || w[self.circuit.bad] & mask != 0
            || w[self.map.active as usize] & mask != if hit { mask } else { 0 }
        {
            return false;
        }
        let lanes = if hit {
            state[rule] -= 1;
            state[2] += 1;
            &self.map.result
        } else {
            &self.map.fallback
        };
        for j in 0..3 {
            for (k, &wire) in lanes[j].iter().enumerate() {
                if (w[wire as usize] ^ plane(state[j], change[j], k as u32)) & mask != 0 {
                    return false;
                }
            }
        }
        true
    }

    // verus-boundary 37670e3030dca9c3adbe4d77463a5d9773eea8c0b83e886d30853c45f550209f Partition whole batches across scoped workers and count only checked columns in each group
    fn check(&self, workers: usize) -> Result<u64> {
        let counts = std::thread::scope(|scope| -> Result<[u64; 5]> {
            let mut tasks = Vec::new();
            for worker in 0..workers {
                tasks.push(scope.spawn(move || {
                    let mut w = Vec::with_capacity(579 + self.circuit.gates.len());
                    let mut done = [0; 5];
                    for (group, length) in GROUPS.into_iter().enumerate() {
                        for i in (worker as u64 * 64..length).step_by(64 * workers) {
                            if !self.batch(&mut w, group, i) {
                                return Err(format!(
                                    "circuit mismatch in group {group} at batch {i}"
                                ));
                            }
                            done[group] += (length - i).min(64);
                        }
                    }
                    Ok(done)
                }));
            }
            let mut counts = [0; 5];
            for task in tasks {
                let done = task.join().map_err(|_| "circuit worker panicked")??;
                for i in 0..5 {
                    counts[i] += done[i];
                }
            }
            Ok(counts)
        })?;
        if counts != GROUPS {
            return Err("incomplete circuit groups".into());
        }
        println!(
            "OC01: {} gates, {workers} workers, groups {counts:?}",
            self.circuit.gates.len()
        );
        Ok(counts.into_iter().sum())
    }
}

// verus-boundary 7aebd6ff876c5b473dc1fcb21e8e2a5a765c7f4f0bf0cb1935aa522960123363 Generate and verify the one-step library then compile and run the ordered driver once
pub(super) fn build(work: &Path, lock: &Lock, genesis: &Path) -> Result<()> {
    let (lang, path) = compiler(work, lock)?;
    let source = trace::Trace::source(INITIAL, HITS)?;
    fs::write(work.join("transfer3.omega"), &source)?;
    run(Command::new(lang)
        .current_dir(work)
        .env("PATH", path)
        .args([
            "build",
            "transfer3.omega",
            "--finite",
            "--emit-module",
            "--diff-test=5000",
            &format!("--genesis={}", genesis.display()),
            "--out-dir=step",
        ]))?;
    let step = work.join("step");
    let finite = step.join("finite");
    let report = fs::read(step.join("report.json"))?;
    let names = ["transfer3".to_owned()];
    check_report(&report, &names, &names)?;
    let [function] = serde_json::from_slice::<Report>(&report)?.functions;
    if function.witness != INPUT {
        return Err("wrong transfer3 input".into());
    }
    let outputs = serde_json::to_vec(&function.finite)?;
    bind(
        &fs::read(finite.join("transfer3.ocirc"))?,
        &outputs,
        &fs::read(finite.join("transfer3.witness"))?,
    )?;
    run(Command::new(".chrono-harness/bin/verus")
        .args([
            "--crate-type=lib",
            "--no-cheating",
            "--no-external-by-default",
        ])
        .arg(step.join("module.rs")))?;
    fs::write(step.join("native.rs"), include_str!("native.rs"))?;
    fs::write(
        step.join("main.rs"),
        format!(
            r#"#![forbid(unsafe_code)]
mod module;
mod native;
fn main() -> std::io::Result<()> {{
    let out = std::io::BufWriter::new(std::fs::File::create("checkpoints.bin")?);
    let n = native::drive(out, {INITIAL:?}, {STRIDE}, module::omega_transfer3)?;
    assert_eq!(n, {ATTEMPTS});
    println!("Native attempts {{n}}, including both halt guards");
    Ok(())
}}"#
        ),
    )?;
    run(Command::new("rustc").current_dir(&step).args([
        "--edition=2024",
        "-O",
        "main.rs",
        "-o",
        "ordered",
    ]))?;
    let now = Instant::now();
    run(Command::new(step.join("ordered")).current_dir(&step))?;
    println!("Native run including writes: {:?}", now.elapsed());
    let dest = Path::new(DIR);
    fs::create_dir_all(dest)?;
    for file in ["transfer3.ocirc", "transfer3.witness", "transfer3.lrat"] {
        fs::copy(finite.join(file), dest.join(file))?;
    }
    fs::write(dest.join("transfer3.omega"), source)?;
    fs::write(dest.join("outputs.json"), outputs)?;
    fs::copy(step.join("checkpoints.bin"), dest.join("checkpoints.bin"))?;
    Ok(())
}

// verus-boundary 2e58952d38c977800990dde2812dfa4de858fe35ff154af11345a134d6da8a13 Compare one fixed-width row with the independently computed words
fn expect(input: &mut impl Read, words: &[u64], time: u64) -> Result<()> {
    for &expected in words {
        let mut bytes = [0; 8];
        input.read_exact(&mut bytes)?;
        if u64::from_le_bytes(bytes) != expected {
            return Err(format!("incorrect record at time {time}").into());
        }
    }
    Ok(())
}

// verus-boundary 5c8a52afd314da00e3b301c2c4df854811020ac51129febfef5d91bafadf7416 Stream checkpoints in strict order and match the computed terminal observations, total and EOF
pub fn replay(mut input: impl Read, initial: [u64; 3], stride: u64) -> Result<u64> {
    let [a, b, c] = initial;
    let hits = a.checked_add(b).ok_or("invalid start")?;
    if stride == 0 || hits == 0 || hits % stride != 0 || hits > HITS || c > HITS - hits {
        return Err("invalid checkpoint schedule".into());
    }
    let mut state = initial;
    let mut attempts = 0;
    expect(&mut input, &[0, a, b, c], 0)?;
    for i in 1..=hits / stride {
        let (next, count) = decision::replay_window(state, stride).ok_or("early halt")?;
        attempts += count;
        state = next;
        let t = i * stride;
        expect(&mut input, &[t, state[0], state[1], state[2]], t)?;
    }
    for (rule, hit, [x, y, z]) in decision::halt_guards(state).ok_or("missing halt")? {
        expect(&mut input, &[rule as u64, u64::from(hit), x, y, z], hits)?;
        attempts += 1;
    }
    expect(&mut input, &[attempts], hits)?;
    if input.read(&mut [0])? != 0 {
        return Err("extra bytes after halt".into());
    }
    Ok(attempts)
}

// verus-boundary 325ccae44b93b244160ba6d591b7774ae94345ff980c553c6562a3ba7d4f3c47 Verify the fixed step with L0 and replay every interval without the compiler or generated code
pub(super) fn verify(kernel: &Path) -> Result<()> {
    let dir = Path::new(DIR);
    if fs::read(dir.join("transfer3.omega"))? != trace::Trace::source(INITIAL, HITS)?.as_bytes() {
        return Err("wrong transfer3 source".into());
    }
    let circuit = fs::read(dir.join("transfer3.ocirc"))?;
    let outputs = fs::read(dir.join("outputs.json"))?;
    bind(
        &circuit,
        &outputs,
        &fs::read(dir.join("transfer3.witness"))?,
    )?;
    build_checker(kernel)?;
    run(Command::new(kernel.join("target/release/omegamm0-cli"))
        .args(["finite", "--circuit"])
        .arg(dir.join("transfer3.ocirc"))
        .arg("--witness")
        .arg(dir.join("transfer3.witness"))
        .arg("--lrat")
        .arg(dir.join("transfer3.lrat")))?;
    let now = Instant::now();
    let file = fs::File::open(dir.join("checkpoints.bin"))?;
    if file.metadata()?.len() != (HITS / STRIDE + 1) * 32 + 88 {
        return Err("wrong checkpoint stream length".into());
    }
    let attempts = replay(BufReader::new(file), INITIAL, STRIDE)?;
    if attempts != ATTEMPTS {
        return Err("wrong total attempts".into());
    }
    println!(
        "Replayed {HITS} hits, {attempts} attempts, {} checkpoints, both halt guards in {:?}",
        HITS / STRIDE + 1,
        now.elapsed()
    );
    let now = Instant::now();
    let workers = std::thread::available_parallelism()?.get().min(12);
    let checked = Packed::decode(&circuit, &outputs)?.check(workers)?;
    if checked != attempts {
        return Err("circuit and sequential attempt counts differ".into());
    }
    println!(
        "Evaluated all gates for {checked} attempts in {:?}",
        now.elapsed()
    );
    Ok(())
}
