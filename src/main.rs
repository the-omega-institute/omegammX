#![forbid(unsafe_code)]

pub mod checkpoints;
pub mod decision;
pub mod finite;
pub mod trace;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const OUT: &str = "target_universe";

#[derive(Deserialize)]
struct Lock {
    omegamm0: String,
    omegalang: String,
    mm0_rs: String,
    mm0_c: String,
    genesis_sha256: String,
    packages: Vec<PathBuf>,
    functions: Vec<String>,
    guarded: Vec<String>,
    checkpoints: Vec<[u64; 4]>,
    tactic_sha256: String,
    trace_circuit_sha256: String,
    trace_outputs_sha256: String,
}

#[derive(Deserialize)]
struct Report {
    diff_test: u64,
    functions: Vec<Coverage>,
}

#[derive(Deserialize)]
struct Coverage {
    name: String,
    cases: u64,
    nodes: u64,
    obligations: u64,
    active: u64,
    fallback: u64,
    finite: Option<Outputs>,
}

#[derive(Deserialize, Serialize, PartialEq)]
struct Outputs {
    input_bits: u16,
    active: u16,
    result: Vec<Vec<u16>>,
    fallback: Vec<Vec<u16>>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Node {
    pub signature: String,
    pub uses: BTreeSet<String>,
}

pub type Dag = BTreeMap<String, Node>;

// Run external tools with inherited diagnostics, stopping on the original failure.
// verus-boundary 635bbfc0037476763b0ab0c9376ca4f86c0bdd4054ac3ca1a666c59b813dc408 Forward command status and inherited diagnostics
fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status()?;
    if !status.success() {
        return Err(format!("{cmd:?}: {status}").into());
    }
    Ok(())
}

// verus-boundary b8e4600e791056d788b96a3a781e67346c0471388ff0f6949e78bd5cffa8ecda Fetch a pinned Git commit into an isolated source directory
fn checkout(work: &Path, repo: &str, revision: &str) -> Result<PathBuf> {
    if !decision::pinned(revision.as_bytes()) {
        return Err(format!("{repo}: missing exact revision").into());
    }
    let repo_dir = work.join(repo);
    run(Command::new("git").args(["init", "-q"]).arg(&repo_dir))?;
    run(Command::new("git").current_dir(&repo_dir).args([
        "fetch",
        "--quiet",
        "--depth=1",
        &format!("https://github.com/{repo}.git"),
        revision,
    ]))?;
    run(Command::new("git")
        .current_dir(&repo_dir)
        .args(["checkout", "--quiet", "--detach", revision]))?;
    Ok(repo_dir)
}

pub(crate) struct Compiler {
    binary: PathBuf,
    digest: String,
    path: std::ffi::OsString,
}

// verus-boundary f3a41d983b491750a3769e37fe5be471ce1c986391ff8a7d75127c4436c5684a Inspect and hash the regular executable in the private build directory
fn compiler_digest(binary: &Path) -> Result<String> {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::symlink_metadata(binary)?;
    if !meta.is_file() || meta.len() == 0 || meta.permissions().mode() & 0o111 == 0 {
        return Err("bootstrap did not deliver a nonempty executable file".into());
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(binary)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

// verus-boundary da333e81576ba2fe1c17abe2680f0c7ce15dfd5406320a5840761fd8ac3d35a2 Run the pinned bootstrap and bind its fresh output only after successful comparison
pub(crate) fn bootstrap(
    work: &Path,
    source: &Path,
    path: std::ffi::OsString,
    execute: impl FnOnce(&mut Command) -> Result<()>,
) -> Result<Compiler> {
    let binary = work.join("omegalang");
    if !binary.is_absolute()
        || !matches!(fs::symlink_metadata(&binary), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        return Err("bootstrap requires a fresh absolute destination".into());
    }
    let start = std::time::Instant::now();
    execute(
        Command::new("sh")
            .current_dir(source)
            .args(["verify.sh", "--bootstrap"])
            .arg(&binary),
    )?;
    let digest = compiler_digest(&binary)?;
    eprintln!(
        "Bootstrapped omegalang sha256={digest} in {:?}",
        start.elapsed()
    );
    Ok(Compiler {
        binary,
        digest,
        path,
    })
}

impl Compiler {
    // verus-boundary 86c7cd782e939d99b5cc9a771a7d5c0e365208fd463a6bc696fa2155c0cf2df9 Recheck the delivered bytes before each use and set the pinned MM0 search path
    pub(crate) fn command(&self, work: &Path) -> Result<Command> {
        let digest = compiler_digest(&self.binary)?;
        if digest != self.digest {
            return Err("bootstrapped compiler changed".into());
        }
        eprintln!("Using {} sha256={digest}", self.binary.display());
        let mut cmd = Command::new(&self.binary);
        cmd.current_dir(work).env("PATH", &self.path);
        Ok(cmd)
    }
}

// verus-boundary faae349baed01f27bdc7e91afb79f87642b2c85610cbf331e5a72c3110bfa907 Bootstrap the pinned compiler and supply its pinned MM0 proof compiler on PATH
fn compiler(work: &Path, lock: &Lock) -> Result<Compiler> {
    let lang = checkout(work, "the-omega-institute/omegalang", &lock.omegalang)?;
    let mm = checkout(work, "the-omega-institute/mm0", &lock.mm0_rs)?.join("mm0-rs");
    let path = env::join_paths(
        std::iter::once(mm.join("target/debug")).chain(env::split_paths(
            &env::var_os("PATH").ok_or("missing PATH")?,
        )),
    )?;
    let compiler = bootstrap(work, &lang, path, run)?;
    run(Command::new("cargo")
        .current_dir(&mm)
        .env("CARGO_PROFILE_DEV_OPT_LEVEL", "0")
        .args([
            "build",
            "--locked",
            "--no-default-features",
            "--bin",
            "mm0-rs",
        ]))?;
    Ok(compiler)
}

// verus-boundary 0330d46a2bb937051b9d993fb113bbd8318a44c7993bacd5ba5b5124cd0cbc5f Run the compiler, verified axis, symmetry, chamber, window and fraction traversals, mediant probes and Cargo and publish artifacts
fn build(work: &Path, lock: &Lock, genesis: &Path, compiler: &Compiler) -> Result<()> {
    let packages = lock
        .packages
        .iter()
        .map(fs::read_to_string)
        .collect::<std::io::Result<Vec<_>>>()?;
    fs::write(work.join("workspace.omega"), packages.join("\n"))?;
    run(compiler.command(work)?.args([
        "build",
        "--workspace",
        "--emit-module",
        "--finite",
        "--diff-test=5000",
        &format!("--genesis={}", genesis.display()),
        "--out-dir=out",
    ]))?;
    let out = work.join("out");
    let report = fs::read(out.join("report.json"))?;
    check_report(&report, &lock.functions, &lock.guarded)?;
    let cargo = out.join("cargo_ws");
    fs::create_dir_all(cargo.join("src"))?;
    let library = cargo.join("src/lib.rs");
    fs::rename(out.join("module.rs"), &library)?;
    let proof = out.join("decision.rs");
    fs::copy("src/decision.rs", &proof)?;
    let checks = out.join("native_checks");
    run(Command::new(".chrono-harness/bin/verus")
        .args([
            "--compile",
            "--no-cheating",
            "--no-external-by-default",
            "--cfg",
            "omega_generated",
        ])
        .arg(&proof)
        .arg("-o")
        .arg(&checks))?;
    run(&mut Command::new(checks))?;
    println!("Verified both axis formulas and round trips on all 16777216 native points");
    println!("Verified all three coordinate projections on all 16777216 native points");
    println!("Verified all 48 native symmetries on all 729 quarter-grid points");
    println!("Verified chamber on 729 points, their representatives and all 34992 symmetry images");
    println!("Verified the native window span on every ordered 8-bit triple");
    println!("Verified native try_window on every 8-bit triple with first <= tick");
    println!(
        "Verified native margin on every 8-bit triple with 5 <= first <= tick and last <= 250"
    );
    println!("Verified both rescale outputs on all 16256 native fractions");
    let driver = fs::read_to_string(out.join("driver.rs"))?;
    fs::write(
        cargo.join("src/main.rs"),
        format!("use omega_science::*;\n{driver}"),
    )?;
    fs::write(
        cargo.join("Cargo.toml"),
        "[package]\nname = \"omega_science\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [lints.rust]\nunsafe_code = \"forbid\"\nunexpected_cfgs = { level = \"warn\", check-cfg = ['cfg(verus_keep_ghost)'] }\n",
    )?;
    run(Command::new("cargo")
        .current_dir(&cargo)
        .args(["build", "--release", "--offline", "--target-dir"])
        .arg(work.join("compiled")))?;
    let dest = Path::new(OUT);
    fs::create_dir_all(dest.join("cargo_ws/src"))?;
    finite::publish(&out, dest, lock)?;
    let circuit = fs::read(dest.join("finite/clipped_gap.ocirc"))?;
    check_gap_circuit(&circuit, &report, &GAP_CASES)?;
    // Preserve the published source pin. Compile only the alternate postcondition in scratch space.
    let source = fs::read_to_string("packages/mm1_arith/mediant.omega")?;
    let (before, after) = source
        .split_once("result[i] == a[i] + b[i]")
        .ok_or("missing mediant postcondition")?;
    fs::write(
        work.join("symmetry.omega"),
        format!("{before}result[i] == b[i] + a[i]{after}"),
    )?;
    run(compiler.command(work)?.args([
        "build",
        "symmetry.omega",
        "--finite",
        "--diff-test=5000",
        &format!("--genesis={}", genesis.display()),
        "--out-dir=symmetry",
    ]))?;
    let swap = work.join("symmetry");
    let alternate = fs::read(swap.join("report.json"))?;
    check_report(&alternate, &["mediant".into()], &[])?;
    for file in ["finite/mediant.ocirc", "finite/mediant.witness"] {
        if fs::read(swap.join(file))? != fs::read(dest.join(file))? {
            return Err(format!("reversed mediant contract changed {file}").into());
        }
    }
    if output_wires(&report, "mediant")? != output_wires(&alternate, "mediant")? {
        return Err("reversed mediant contract changed output wiring".into());
    }
    for file in [
        "cargo_ws/Cargo.toml",
        "cargo_ws/Cargo.lock",
        "cargo_ws/src/lib.rs",
        "cargo_ws/src/main.rs",
        "report.json",
    ] {
        fs::copy(out.join(file), dest.join(file))?;
    }
    fs::copy(out.join("target.mm0"), dest.join("universe.mm0"))?;
    fs::copy(out.join("proof.mmb"), dest.join("universe.mmb"))?;
    let trace = trace::Trace::from_checkpoints(&lock.checkpoints)?;
    fs::write(work.join("discovery.omega"), &trace.source)?;
    let mut inputs = std::io::BufWriter::new(fs::File::create(work.join("attempts.json"))?);
    serde::Serializer::collect_seq(
        &mut serde_json::Serializer::new(&mut inputs),
        trace.inputs(),
    )?;
    std::io::Write::flush(&mut inputs)?;
    drop(inputs);
    run(compiler.command(work)?.args([
        "build",
        "discovery.omega",
        "--finite",
        "--replay=attempts.json",
        "--diff-test=5000",
        &format!("--genesis={}", genesis.display()),
        "--out-dir=discovery",
    ]))?;
    let dir = work.join("discovery");
    let finite = dir.join("finite");
    for ext in ["ocirc", "witness", "lrat"] {
        fs::copy(
            finite.join(format!("transfer3.{ext}")),
            dest.join(format!("discovery_trace.{ext}")),
        )?;
    }
    let names = ["transfer3".to_owned()];
    check_report(&fs::read(dir.join("report.json"))?, &names, &names)?;
    write_tables(work, &lock.functions, dest, &trace, &dir.join("native"))?;
    println!("Executed {} ordered native attempts", trace.inputs().len());
    fs::copy(dir.join("report.json"), dest.join("discovery_trace.json"))?;
    let parts = dest.join("discovery_trace");
    fs::create_dir(&parts)?;
    let mut start = 0;
    while let Some(end) = decision::segment_end(start, trace.inputs().len()) {
        let from = dir.join("replay").join(start.to_string());
        for (src, ext) in [
            ("target.mm0", "mm0"),
            ("proof.mm1", "mm1"),
            ("proof.mmb", "mmb"),
        ] {
            fs::copy(from.join(src), parts.join(format!("{start}.{ext}")))?;
        }
        start = end;
    }
    Ok(())
}

// verus-boundary 545873e4f1a2748e43a1378ceba0a121dbeaabdd9a2d21d85ed3d021ff9f9f64 Decode one named output wire map from the compiler report
fn output_wires(report: &[u8], name: &str) -> Result<Outputs> {
    serde_json::from_slice::<Report>(report)?
        .functions
        .into_iter()
        .find(|row| row.name == name)
        .and_then(|row| row.finite)
        .ok_or_else(|| format!("missing {name} circuit outputs").into())
}

// Both pipes have been closed by the time the parser returns, even on early errors.
// verus-boundary 9eb9c47750b203c970f8ceda8e19a7eff9739a564bc0dfc264c0e105e81e0692 Join a driver before returning its decoded output or reporting a failed exit
pub fn finish_driver<T>(
    name: &str,
    result: Result<T>,
    wait: impl FnOnce() -> std::io::Result<std::process::ExitStatus>,
) -> Result<T> {
    let status = wait()?;
    if !status.success() {
        return Err(match result {
            Err(error) => format!("{name} exited {status}: {error}"),
            Ok(_) => format!("{name} exited {status}"),
        }
        .into());
    }
    result
}

const AXES: [u64; 3] = [1, 2, 3];
const SYMMETRY: [u64; 7] = [3, 5, 8, 1, 0, 1, 3];
const PAIRS: [[u8; 4]; 4] = [
    [1, 3, 1, 2],
    [0, 1, 127, 127],
    [127, 127, 127, 1],
    [2, 127, 3, 127],
];

const TRY_WINDOW_CASES: [[u64; 3]; 5] =
    [[3, 5, 8], [5; 3], [0, 255, 255], [3, 5, 4], [255, 255, 0]];

const MARGIN_CASES: [[u64; 3]; 5] = [
    [5, 7, 10],
    [5; 3],
    [5, 250, 250],
    [5, 251, 250],
    [255, 255, 0],
];

const GAP_CASES: [[u64; 4]; 9] = [
    [1, 0, 2, 0],
    [0; 4],
    [u64::MAX; 4],
    [u64::MAX, 0, 0, 1],
    [0, 1, u64::MAX, 0],
    [0, 1, 1, 0],
    [0, 3, 1, 1],
    [u64::MAX, u64::MAX, 0, 0],
    [3, 9, 2, 9],
];

// verus-boundary b8d6f52a37ad4c9aa482251eed4d2c2c8e69739e9e3d8f5d1a075cf8d63a802a Decode OC01 and report wires for the same independent decision used on the native driver
pub fn check_gap_circuit(circuit: &[u8], report: &[u8], cases: &[[u64; 4]]) -> Result<()> {
    let network = trace::Circuit::decode(circuit, 256)?;
    let map = output_wires(report, "clipped_gap")?;
    if map.input_bits != 256 {
        return Err("invalid clipped_gap input width".into());
    }
    // OC01 wire 1 is false for every input, including untested readings.
    if map.fallback.len() != 2 || map.fallback.iter().any(|word| word != &[1u16; 64]) {
        return Err("clipped_gap fallback must be two constant zero words".into());
    }
    for &x in cases {
        let bytes = x.into_iter().flat_map(u64::to_le_bytes).collect::<Vec<_>>();
        let (active, result) = network.evaluate(&bytes, map.active, &map.result, &map.fallback)?;
        if !decision::valid_gap(x, active, result) {
            return Err(format!("invalid clipped_gap circuit output for {x:?}").into());
        }
    }
    Ok(())
}

// verus-boundary 10a2472e7aa9a09423de27ba253d035f6eb37659d69f5e0a7a0533781d27a4f3 Stream native observations and driver requests to files and publish after both successful exits
fn write_tables(
    work: &Path,
    names: &[String],
    dest: &Path,
    trace: &trace::Trace,
    native: &Path,
) -> Result<()> {
    let id = names
        .iter()
        .position(|name| name == "rat_step")
        .ok_or("missing rat_step")?;
    let clock = names
        .iter()
        .position(|name| name == "axis_cost")
        .ok_or("missing axis_cost")?;
    let total = names
        .iter()
        .position(|name| name == "exponent_total")
        .ok_or("missing exponent_total")?;
    let mediant = names
        .iter()
        .position(|name| name == "mediant")
        .ok_or("missing mediant")?;
    let interval = names
        .iter()
        .position(|name| name == "interval_step")
        .ok_or("missing interval_step")?;
    let gap = names
        .iter()
        .position(|name| name == "clipped_gap")
        .ok_or("missing clipped_gap")?;
    let mut archive = tempfile::NamedTempFile::new_in(dest)?;
    let mut input = tempfile::tempfile_in(work)?;
    let mut child = Command::new(native)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = trace.drive(
        BufWriter::new(child.stdin.take().expect("piped native input")),
        BufReader::new(child.stdout.take().expect("piped native output")),
        BufWriter::new(&mut archive),
        total,
        BufWriter::new(&mut input),
    );
    let states = finish_driver("native trace", result, || child.wait())?;
    {
        let mut stream = BufWriter::new(&mut input);
        let [x, y, z] = AXES;
        for name in ["cycle_axes", "uncycle_axes"] {
            let id = names
                .iter()
                .position(|n| n == name)
                .ok_or("missing axis function")?;
            writeln!(stream, "{id} {x} {y} {z}")?;
        }
        let coordinate = names
            .iter()
            .position(|n| n == "coordinate")
            .ok_or("missing coordinate")?;
        for axis in 0..3 {
            writeln!(stream, "{coordinate} {x} {y} {z} {axis}")?;
        }
        let symmetry = names
            .iter()
            .position(|n| n == "symmetry")
            .ok_or("missing symmetry")?;
        let [x, y, z, fx, fy, fz, order] = SYMMETRY;
        writeln!(stream, "{symmetry} {x} {y} {z} {fx} {fy} {fz} {order}")?;
        let chamber = names
            .iter()
            .position(|n| n == "chamber")
            .ok_or("missing chamber")?;
        writeln!(stream, "{chamber} {x} {y} {z}")?;
        for [a, b, c, d] in PAIRS {
            writeln!(stream, "{mediant} {a} {b} {c} {d}")?;
            writeln!(stream, "{mediant} {c} {d} {a} {b}")?;
            for side in 0..=1 {
                writeln!(stream, "{interval} {a} {b} {c} {d} {side}")?;
            }
        }
        for [a, b, c, d] in GAP_CASES {
            writeln!(stream, "{gap} {a} {b} {c} {d}")?;
        }
        for (name, cases) in [
            ("try_window", TRY_WINDOW_CASES.as_slice()),
            ("margin", MARGIN_CASES.as_slice()),
        ] {
            let id = names
                .iter()
                .position(|n| n == name)
                .ok_or("missing observer")?;
            for [first, tick, last] in cases {
                writeln!(stream, "{id} {first} {tick} {last}")?;
            }
        }
        for axis in 1..=3 {
            writeln!(stream, "{clock} {axis}")?;
        }
        for x in 0..=255 {
            for d in 1..=255 {
                writeln!(stream, "{id} {x} {d}")?;
            }
        }
        stream.flush()?;
    }
    std::io::Seek::rewind(&mut input)?;
    let mut arithmetic = tempfile::NamedTempFile::new_in(dest)?;
    let mut child = Command::new(work.join("compiled/release/omega_science"))
        .stdin(input)
        .stdout(Stdio::piped())
        .spawn()?;
    let result = read_tables(
        trace,
        states,
        BufReader::new(child.stdout.take().expect("piped table output")),
        BufWriter::new(&mut arithmetic),
    );
    let (sum, clock) = finish_driver("table driver", result, || child.wait())?;
    fs::write(dest.join("axis_cost.bin"), clock)?;
    arithmetic.persist(dest.join("rat_step.bin"))?;
    archive.persist(dest.join("native_trace.json"))?;
    println!("Verified exponent total {sum} at {states} native states");
    println!(
        "Verified {} clipped_gap cases in native Rust and OC01",
        GAP_CASES.len()
    );
    println!(
        "Verified mediant symmetry and both interval_step directions for {} native input pairs",
        PAIRS.len()
    );
    Ok(())
}

// verus-boundary fb250fce246ebec37aa9dd10e72eec992bebc003751b18dc128ed9f22acc6f3e Decode exactly the requested table rows and stream validated rat_step bytes
pub fn read_tables(
    trace: &trace::Trace,
    states: usize,
    mut output: impl BufRead,
    mut arithmetic: impl Write,
) -> Result<(u64, [u8; 6])> {
    let sum = trace.read_totals(states, &mut output)?;
    let mut line = String::new();
    let forward = trace::reply(&mut output, &mut line)?;
    let inverse = trace::reply(&mut output, &mut line)?;
    if !decision::valid_axes(AXES, forward, inverse) {
        return Err("invalid native axis rotation".into());
    }
    for axis in 0..3 {
        let (active, [value]) = trace::reply(&mut output, &mut line)?;
        if !decision::valid_coordinate(AXES, axis, active, value) {
            return Err(format!("invalid native coordinate for axis {axis}").into());
        }
    }
    let (active, result) = trace::reply(&mut output, &mut line)?;
    if !decision::valid_symmetry(SYMMETRY, active, result) {
        return Err("invalid native symmetry".into());
    }
    let (active, result) = trace::reply(&mut output, &mut line)?;
    let [x, y, z, ..] = SYMMETRY;
    if !decision::valid_chamber([x, y, z], active, result) {
        return Err("invalid native chamber".into());
    }
    for [a, b, c, d] in PAIRS {
        let (ab, [p, q]) = trace::reply(&mut output, &mut line)?;
        let (ba, [r, s]) = trace::reply(&mut output, &mut line)?;
        if !ab || !ba || !decision::mediant_lane(a, c, p, r) || !decision::mediant_lane(b, d, q, s)
        {
            return Err("invalid mediant or swapped input result".into());
        }
        for side in 0..=1 {
            let (active, result) = trace::reply(&mut output, &mut line)?;
            let x = [a, b, c, d, side].map(u64::from);
            if !decision::valid_interval(x, active, result) {
                return Err(format!("invalid interval_step output for {x:?}").into());
            }
        }
    }
    for x in GAP_CASES {
        let (active, result) = trace::reply(&mut output, &mut line)?;
        if !decision::valid_gap(x, active, result) {
            return Err(format!("invalid native clipped_gap output for {x:?}").into());
        }
    }
    for p in TRY_WINDOW_CASES {
        let (active, [span]) = trace::reply(&mut output, &mut line)?;
        if !decision::valid_try_window(p, active, span) {
            return Err(format!("invalid native try_window output for {p:?}").into());
        }
    }
    for p in MARGIN_CASES {
        let (active, bounds) = trace::reply(&mut output, &mut line)?;
        if !decision::valid_margin(p, active, bounds) {
            return Err(format!("invalid native margin output for {p:?}").into());
        }
    }
    let mut clock = [0; 6];
    for row in clock.chunks_exact_mut(2) {
        let (active, [cost]) = trace::reply(&mut output, &mut line)?;
        row.copy_from_slice(&[u8::from(active), cost]);
    }
    if !decision::valid_clock(&clock) {
        return Err("invalid axis_cost output".into());
    }
    for i in 0..65280 {
        let (active, [digit]) =
            trace::reply(&mut output, &mut line).map_err(|e| format!("rat_step row {i}: {e}"))?;
        let flag = u8::from(active);
        if !decision::valid_rat_row(i, flag, digit) {
            return Err(format!("invalid rat_step output at row {i}").into());
        }
        arithmetic.write_all(&[flag, digit])?;
    }
    if !output.fill_buf()?.is_empty() {
        return Err("extra table driver response".into());
    }
    arithmetic.flush()?;
    Ok((sum, clock))
}

// verus-boundary 2e6f26598494e33c12ab5fa0b9937e44baecb6ff42788a1791707ce6aa99ccf5 Decode compiler JSON in driver order and select coverage and expected output wires by function name
pub fn check_report(bytes: &[u8], expected: &[String], guarded: &[String]) -> Result<()> {
    let report: Report = serde_json::from_slice(bytes)?;
    let mut names: BTreeSet<_> = expected.iter().collect();
    if !decision::inventory(names.len(), expected.len()) {
        return Err("invalid required functions".into());
    }
    for (id, row) in report.functions.into_iter().enumerate() {
        if expected.get(id) != Some(&row.name) {
            return Err(format!("unexpected driver index {id} for {}", row.name).into());
        }
        let axes = match row.name.as_str() {
            "cycle_axes" => Some((192, [67, 131, 3], 1, Some(0))),
            "uncycle_axes" => Some((192, [131, 3, 67], 1, Some(3))),
            // The pinned symmetry circuit ends each bit with a five-gate select.
            "symmetry" => Some((448, [8824, 9144, 9464], 5, None)),
            // The last compare-exchange only rewrites the two lower slots.
            "chamber" => Some((192, [6025, 6345, 5195], 5, None)),
            _ => None,
        };
        if let Some((input_bits, starts, stride, _)) = axes
            && !row.finite.is_some_and(|out| {
                out.input_bits == input_bits
                    && out.active == 2
                    && out.fallback.is_empty()
                    && out.result.len() == 3
                    && out
                        .result
                        .iter()
                        .zip(starts)
                        .all(|(w, first)| decision::lane(w, first, stride))
            })
        {
            return Err(format!("invalid axis wiring for {}", row.name).into());
        }
        if !names.remove(&row.name)
            || !decision::covered(
                report.diff_test,
                row.cases,
                row.nodes,
                row.obligations,
                guarded.contains(&row.name),
                row.active,
                row.fallback,
                axes.and_then(|(_, _, _, routed)| routed),
            )
        {
            return Err(format!("invalid differential coverage for {}", row.name).into());
        }
    }
    if !names.is_empty() {
        return Err(format!("missing {names:?}").into());
    }
    Ok(())
}

// Compare the verified inventory with independently encoded sample operands.
// verus-boundary 3fd89266410a1de3531959b17afdd9bc2f08851916004722c7c333fe2f7340ef Encode stable_mirror outputs in MM0 and forward each signature to preserved
pub fn projection(dag: &Dag) -> Result<()> {
    let (n, gap) = decision::stable_mirror().ok_or("unstable signed observation bounds")?;
    for (name, op, x, y, z) in [
        ("arc3_witness", 's', 1, 1, 0),
        ("arc3_trace1", 's', 1, 1, 0),
        ("arc3_trace2", 's', 1, 1, 0),
        ("arc3_trace3", 'a', 1, 1, 2),
        ("arc3_sound", 'a', 2, 1, i128::from(n)),
        ("clock_gap_witness", 's', 3, 3, 0),
        ("clock_gap_trace1", 's', 3, 1, 2),
        ("clock_gap_sound", 's', 3, 1, i128::from(gap)),
        ("axis_cost_witness", 's', 2, 1, 1),
        ("axis_cost_trace1", 's', 3, 2, 1),
        ("axis_cost_trace2", 's', 2, 2, 0),
        ("axis_cost_trace3", 'a', 1, 0, 1),
        ("axis_cost_trace4", 's', 1, 2, -1),
        (
            "axis_cost_sound",
            'a',
            1,
            0,
            i128::from(decision::read_axis(2).ok_or("missing Y")?.1),
        ),
    ] {
        let (expected, actual) = trace::expression(op, x, y, z);
        let sig = format!("theorem {name}: $ claim {expected} $ > $ claim {actual} $;");
        if !decision::preserved(&sig, dag.get(name).map(|v| v.signature.as_str())) {
            return Err(format!("unrelated arithmetic for {name}").into());
        }
    }
    Ok(())
}

// verus-boundary 9df2e429e3d1533422aeae8680641059c916b08ea6a1964b34d8dfee04e5edf8 Build the independent checker from the checked out kernel
fn build_checker(kernel: &Path) -> Result<()> {
    run(Command::new("cargo").current_dir(kernel).args([
        "build",
        "--release",
        "--locked",
        "-p",
        "omegamm0-cli",
    ]))
}

// The verifier never builds omegalang or runs files from the compiler artifact.
// verus-boundary 9855111e1f65f5ddc1ceb6a971a726809ba7e48fea08ca8e2d75dad712917f03 Read the arithmetic table and trace records and run both certificate readers
fn verify(work: &Path, lock: &Lock, kernel: &Path, genesis: &Path, prior: &str) -> Result<()> {
    let dest = Path::new(OUT);
    let trace = trace::Trace::from_checkpoints(&lock.checkpoints)?;
    trace.check_native_reader(fs::File::open(dest.join("native_trace.json"))?)?;
    let coverage = fs::read(dest.join("discovery_trace.json"))?;
    let names = ["transfer3".to_owned()];
    check_report(&coverage, &names, &names)?;
    println!(
        "Replayed {} native rule attempts, including the halt",
        trace.inputs().len()
    );
    if !decision::valid_clock(&fs::read(dest.join("axis_cost.bin"))?) {
        return Err("invalid axis_cost table".into());
    }
    println!("Verified X, Y, Z costs against both directions");
    let rows = fs::read(dest.join("rat_step.bin"))?;
    if !decision::valid_table(&rows) {
        return Err("invalid rat_step table".into());
    }
    let digits = decision::fraction(&rows, 8, 12, 8).ok_or("failed continued fraction")?;
    let power = decision::valuation(&rows, 8, 12, 8, 2).ok_or("failed valuation")?;
    println!("Verified 65280 rat_step rows. 12/8 has digits {digits:?}, v2 = {power}");
    build_checker(kernel)?;
    finite::verify(
        dest,
        lock,
        &kernel.join("target/release/omegamm0-cli"),
        prior,
    )?;
    let circuit = dest.join("discovery_trace.ocirc");
    let witness = dest.join("discovery_trace.witness");
    trace.recompute(
        &fs::read(&circuit)?,
        &fs::read(&witness)?,
        &coverage,
        [&lock.trace_circuit_sha256, &lock.trace_outputs_sha256],
    )?;
    run(Command::new(kernel.join("target/release/omegamm0-cli"))
        .args(["finite", "--circuit"])
        .arg(circuit)
        .arg("--witness")
        .arg(witness)
        .arg("--lrat")
        .arg(dest.join("discovery_trace.lrat")))?;
    println!(
        "Recomputed {} ordered attempts with the pinned transfer circuit, including both halt guards",
        trace.inputs().len()
    );
    let official = checkout(work, "digama0/mm0", &lock.mm0_c)?;
    let verifier = work.join("mm0-c");
    run(Command::new("gcc")
        .arg("-O2")
        .arg(official.join("mm0-c/main.c"))
        .arg("-o")
        .arg(&verifier))?;
    let check = |stem: &Path| -> Result<()> {
        let spec = stem.with_extension("mm0");
        let proof = stem.with_extension("mmb");
        run(Command::new(kernel.join("target/release/omegamm0-cli"))
            .args(["verify", "--genesis"])
            .arg(genesis)
            .arg("--target")
            .arg(&spec)
            .arg("--proof")
            .arg(&proof)
            .arg("--require-witness"))?;
        run(Command::new(&verifier)
            .arg(proof)
            .stdin(fs::File::open(spec)?))
    };
    check(&dest.join("universe"))?;
    let parts = dest.join("discovery_trace");
    let prefix = fs::read_to_string(genesis)?;
    trace.check_files(fs::read_dir(&parts)?.map(|entry| entry.map(|e| e.file_name())))?;
    let mut start = 0;
    while let Some(end) = decision::segment_end(start, trace.inputs().len()) {
        let stem = parts.join(start.to_string());
        let part = trace.segment(start)?;
        part.bind(
            &prefix,
            &fs::read_to_string(stem.with_extension("mm0"))?,
            &fs::read_to_string(stem.with_extension("mm1"))?,
            &lock.tactic_sha256,
        )?;
        check(&stem)?;
        println!(
            "Verified attempts {start}..{end} ({} conversions) in Rust and C",
            part.declarations.lines().count()
        );
        start = end;
    }
    Ok(())
}

// verus-boundary 6214ffc128de973f98a30a23cbbe9b608732504ce93c173a1d74c892d40794c6 Read variable-width little-endian operands with decision::next
fn command(data: &[u8], cursor: &mut usize) -> Result<(u8, usize)> {
    let tag = *data.get(*cursor).ok_or("truncated command")?;
    let width = [0, 1, 2, 4][usize::from(tag >> 6)];
    let end = decision::next(*cursor, 1 + width, data.len()).ok_or("truncated operand")?;
    let mut word = [0; 4];
    word[..width].copy_from_slice(&data[*cursor + 1..end]);
    *cursor = end;
    Ok((tag & 63, u32::from_le_bytes(word) as usize))
}

/// Read the MM0B v1 proof stream after both verifiers accept. Public names
/// come from MM0, never the optional MMB debug index.
// verus-boundary 3059aa954a7459c47f34236bb72be8c72fe6d77dd888000c8b2335d7684fdcbc Translate verified MMB proof references and MM0 declarations to JSON nodes
pub fn archive(source: &str, data: &[u8]) -> Result<Dag> {
    let text = source
        .lines()
        .map(|line| line.split("--").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let mut declarations = vec![];
    for statement in text.split(';') {
        let fields = statement.split_whitespace().collect::<Vec<_>>();
        let kind = fields.first().copied();
        if !decision::allowed(
            kind == Some("axiom"),
            kind == Some("theorem"),
            statement.matches('$').count(),
        ) {
            return Err("zero-axiom profile requires conditional statements".into());
        }
        if kind == Some("theorem") {
            let name = fields.get(1).ok_or("missing name")?.trim_end_matches(':');
            declarations.push((name.to_owned(), format!("{};", fields.join(" "))));
        }
    }
    if data.len() < 40 || !data.starts_with(b"MM0B\x01") {
        return Err("invalid MM0B header".into());
    }
    let mut pos = u32::from_le_bytes(data[24..28].try_into()?) as usize;
    let mut dag = Dag::new();
    let mut refs: Vec<BTreeSet<String>> = vec![];
    loop {
        let mut cursor = pos;
        let (kind, length) = command(data, &mut cursor)?;
        if kind == 0 {
            break;
        }
        pos = decision::next(pos, length, data.len()).ok_or("invalid statement length")?;
        if cursor > pos {
            return Err("invalid statement header".into());
        }
        match kind {
            4 | 5 | 13 => continue,
            6 | 14 => (),
            _ => return Err("unsupported statement".into()),
        }
        let mut deps = BTreeSet::new();
        loop {
            let (op, id) = command(&data[..pos], &mut cursor)?;
            if op == 0 {
                break;
            }
            if matches!(op, 0x14 | 0x15) {
                if !decision::reference(id, refs.len()) {
                    return Err("forward reference".into());
                }
                deps.extend(refs[id].iter().cloned());
            }
        }
        if cursor != pos {
            return Err("extra proof bytes".into());
        }
        if kind == 14 {
            refs.push(deps);
            continue;
        }
        let (name, signature) = declarations.get(dag.len()).ok_or("extra proof")?.clone();
        refs.push(BTreeSet::from([name.clone()]));
        if dag
            .insert(
                name,
                Node {
                    signature,
                    uses: deps,
                },
            )
            .is_some()
        {
            return Err("duplicate name".into());
        }
    }
    if !decision::inventory(dag.len(), declarations.len()) {
        return Err("incomplete inventory".into());
    }
    Ok(dag)
}

// verus-boundary 501c5e66c2df99ed8b5b7857d0f0b3570c6fcbd107cdee843bb369ee92fd5508 Join two JSON inventories by name and forward matching signatures and exports to decision
pub fn check_history(previous: &Dag, current: &Dag, functions: &[String]) -> Result<()> {
    for (name, node) in previous {
        if !decision::preserved(
            &node.signature,
            current.get(name).map(|n| n.signature.as_str()),
        ) {
            return Err(format!("historical theorem removed or changed: {name}").into());
        }
    }
    for name in functions {
        if !decision::paired(
            current.contains_key(&format!("{name}_witness")),
            current.contains_key(&format!("{name}_sound")),
        ) {
            return Err(format!("missing witness or result for {name}").into());
        }
    }
    Ok(())
}

// verus-boundary 48d807098a31918a02368815ff6c77c1e87a9c00db5fccde7cbbcf7597cfe838 Read checked files and write the sorted inventory
fn history(previous: &str, lock: &Lock) -> Result<()> {
    let dest = Path::new(OUT);
    let dag = archive(
        &fs::read_to_string(dest.join("universe.mm0"))?,
        &fs::read(dest.join("universe.mmb"))?,
    )?;
    let old: Dag = serde_json::from_slice(&fs::read(previous)?)?;
    check_history(&old, &dag, &lock.functions)?;
    projection(&dag)?;
    let bytes = format!("{}\n", serde_json::to_string_pretty(&dag)?);
    fs::write(dest.join("theorem_dag.json"), &bytes)?;
    if bytes != fs::read_to_string("theorem_dag.json")? {
        return Err("review target_universe/theorem_dag.json".into());
    }
    println!(
        "Validated {} public signatures and their dependencies",
        dag.len()
    );
    Ok(())
}

// verus-boundary 803c37202650767ae28e0a7e79eeafa4983126b5ebcb907227c53e937e6e850b Parse CLI options and the lock then dispatch build or verification
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let lock: Lock = toml::from_str(&fs::read_to_string("Omega.toml")?)?;
    if let [cmd, previous] = args.as_slice()
        && cmd == "history"
    {
        return history(previous, &lock);
    }
    if !matches!(args.as_slice(),[mode] if matches!(mode.as_str(), "build" | "checkpoints" | "build-all" | "verify-checkpoints"))
        && !matches!(args.as_slice(),[mode,_] if mode=="verify")
    {
        return Err(
            "usage: omega-science build | build-all | verify PRIOR.toml | history PREVIOUS.json | checkpoints | verify-checkpoints".into(),
        );
    }
    let temp = tempfile::tempdir()?;
    let work = temp.path().canonicalize()?;
    let work = work.as_path();
    let kernel = checkout(work, "the-omega-institute/omegamm0", &lock.omegamm0)?;
    let genesis = kernel.join("spec/genesis.mm0");
    if format!("{:x}", Sha256::digest(fs::read(&genesis)?)) != lock.genesis_sha256 {
        return Err("genesis digest mismatch".into());
    }
    match args[0].as_str() {
        "verify-checkpoints" => checkpoints::verify(&kernel),
        "verify" => verify(work, &lock, &kernel, &genesis, &args[1]),
        mode => {
            let compiler = compiler(work, &lock)?;
            if mode != "checkpoints" {
                build(work, &lock, &genesis, &compiler)?;
            }
            if mode != "build" {
                checkpoints::build(work, &compiler, &genesis)?;
            }
            Ok(())
        }
    }
}
