//! The producer supplies proof bytes. The source checkout supplies the
//! independently reviewed pins, and CI supplies history from the base SHA.
use super::{Lock, Result, decision, run};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    source: PathBuf,
    source_sha256: String,
    inputs: Vec<u64>,
    circuit_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    wire_sha256: Option<String>,
    substitution: Option<Substitution>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Substitution {
    before_sha256: String,
    outputs_sha256: String,
}

const XOR_SELF: &str = "f2010765e971d00a551ecb2e5417fbd37fce2a55d24980df5002f7f0a5c2f5ae";

#[derive(Deserialize)]
struct Wires {
    active: u16,
    result: Vec<Vec<u16>>,
    fallback: Vec<Vec<u16>>,
}

// verus-boundary 5d3b65399bd90f5b3182362491ea3035f382730482cc38710edc598af4f25dd2 Bind ordered public wires from the compiler report to the reviewed digest
pub fn bind_wires(pin: &Pin, outputs: &serde_json::Value) -> Result<()> {
    let wires = serde_json::from_value::<super::Outputs>(outputs.clone())?;
    let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&wires)?));
    if !decision::preserved(
        pin.wire_sha256.as_deref().ok_or("missing wire pin")?,
        Some(&digest),
    ) {
        return Err("unreviewed public wire map".into());
    }
    Ok(())
}

// verus-boundary d186e34d5a368be6e3ce06b4c5954b4055e87781c464623ae829d846a31a23d6 Decode the public output lists and the gate section of the L0-checked OS01 map
pub fn check_images(before: &[u8], plan: &[u8], outputs: &[u8]) -> Result<()> {
    let row: serde_json::Value = serde_json::from_slice(outputs)?;
    let sub = &row["substitution"];
    let bits = u16::try_from(row["input_bits"].as_u64().ok_or("missing input width")?)?;
    let circuit = super::trace::Circuit::decode(before, usize::from(bits))?;
    let end = 4 + circuit.gates.len() * 2;
    // The pinned XOR rule binds five u16 words at every site.
    if !plan.starts_with(b"OS01")
        || plan.len() <= end
        || (plan.len() - end) % 10 != 0
        || sub["sites"] != (plan.len() - end) / 10
        || sub["format"] != "OS01"
        || sub["lemma"] != "finite/xor-self"
    {
        return Err("invalid substitution layout".into());
    }
    let table: Vec<_> = plan[4..end]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let src: Wires = serde_json::from_value(sub["before"].clone())?;
    let dst: Wires = serde_json::from_value(row)?;
    let mapped = |a, b| decision::mapped_wire(bits, &table, a, b);
    if !mapped(src.active, dst.active)
        || src.result.len() != dst.result.len()
        || src.fallback.len() != dst.fallback.len()
    {
        return Err("invalid mapped branch or output count".into());
    }
    for (left, right) in src
        .result
        .iter()
        .chain(&src.fallback)
        .zip(dst.result.iter().chain(&dst.fallback))
    {
        if left.len() != 64
            || right.len() != 64
            || !left.iter().zip(right).all(|(&a, &b)| mapped(a, b))
        {
            return Err("invalid mapped output wire".into());
        }
    }
    Ok(())
}

pub type Pins = BTreeMap<String, Pin>;

// verus-boundary b3e593af8620178b8ddbec768b0952b1f51b594b7642d7c8f4bc5fa8b839fe36 Compare historical pins and allow a wire digest to be added to a record predating it
pub fn history(previous: &Pins, current: &Pins) -> Result<()> {
    for (name, old) in previous {
        let prior = toml::to_string(old)?;
        let new = current
            .get(name)
            .map(|pin| {
                let mut candidate = pin.clone();
                if old.wire_sha256.is_none() {
                    candidate.wire_sha256 = None;
                }
                toml::to_string(&candidate)
            })
            .transpose()?;
        if !decision::preserved(&prior, new.as_deref()) {
            return Err(format!("changed or missing finite pin for {name}").into());
        }
    }
    Ok(())
}

// verus-boundary dd1cf392f243c06883f3a5e21fdab6b83b3431c9d0a3f13b27412f7505debaad Join the package inventory with source hashes and require every wire digest
pub(super) fn load(lock: &Lock) -> Result<Pins> {
    let pins: Pins = toml::from_str(&fs::read_to_string("finite.toml")?)?;
    let names: BTreeSet<_> = lock.functions.iter().collect();
    let packages: BTreeSet<_> = pins.values().map(|p| &p.source).collect();
    if !decision::inventory(pins.len(), lock.functions.len())
        || names != pins.keys().collect()
        || packages != lock.packages.iter().collect()
        || packages.len() != lock.packages.len()
    {
        return Err("finite pins do not cover each registered function and package".into());
    }
    for (name, pin) in &pins {
        if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err("invalid finite function name".into());
        }
        if pin.wire_sha256.is_none() {
            return Err(format!("missing wire pin for {name}").into());
        }
        let hash = format!("{:x}", Sha256::digest(fs::read(&pin.source)?));
        if !decision::preserved(&pin.source_sha256, Some(&hash)) {
            return Err(format!("source mismatch for {name}").into());
        }
    }
    Ok(pins)
}

// verus-boundary 44d0fb4ed994d1f988dcc88e80851c6e2d4016f37a954c882f385f64020d8c5a Hash OC01 bytes and decode input width and words for decision::bound_witness
pub fn bind(pin: &Pin, circuit: &[u8], witness: &[u8]) -> Result<()> {
    let digest = format!("{:x}", Sha256::digest(circuit));
    if !decision::preserved(&pin.circuit_sha256, Some(&digest)) {
        return Err("unreviewed circuit".into());
    }
    let header = circuit
        .strip_prefix(b"OC01")
        .ok_or("invalid circuit header")?;
    let bits = u16::from_le_bytes(header.get(..2).ok_or("missing input width")?.try_into()?);
    let words = pin
        .inputs
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect::<Vec<_>>();
    if !decision::bound_witness(bits, &words, witness) {
        return Err("witness differs from the declared input words".into());
    }
    Ok(())
}

// verus-boundary 26dc368c6415faf79100cfce4b24493cdc4ee68272f92be2974c7792d9f513e8 Bind the publisher's wires and certificates before copying the verified files
pub(super) fn publish(out: &Path, dest: &Path, lock: &Lock) -> Result<()> {
    let from = out.join("finite");
    let to = dest.join("finite");
    fs::create_dir_all(&to)?;
    let report: serde_json::Value = serde_json::from_slice(&fs::read(out.join("report.json"))?)?;
    let rows = report["functions"].as_array().ok_or("missing functions")?;
    let mut rule = false;
    for (name, pin) in load(lock)? {
        bind(
            &pin,
            &fs::read(from.join(format!("{name}.ocirc")))?,
            &fs::read(from.join(format!("{name}.witness")))?,
        )
        .map_err(|e| format!("{name}: {e}"))?;
        let row = rows
            .iter()
            .find(|r| r["name"] == name)
            .ok_or("missing function")?;
        let outputs = &row["finite"];
        bind_wires(&pin, outputs).map_err(|e| format!("{name}: {e}"))?;
        if outputs.get("substitution").is_some() != pin.substitution.is_some() {
            return Err(format!("unexpected or missing substitution for {name}").into());
        }
        if pin.substitution.is_some() {
            if !rule {
                for ext in ["ocirc", "witness", "lrat"] {
                    let file = format!("xor-self.{ext}");
                    fs::copy(from.join(&file), to.join(&file))?;
                }
                rule = true;
            }
            for ext in ["before.ocirc", "os01"] {
                let file = format!("{name}.{ext}");
                fs::copy(from.join(&file), to.join(&file))?;
            }
            fs::write(
                to.join(format!("{name}.outputs.json")),
                serde_json::to_vec(outputs)?,
            )?;
        }
        for ext in ["ocirc", "witness", "lrat"] {
            let file = format!("{name}.{ext}");
            fs::copy(from.join(&file), to.join(&file))?;
        }
    }
    Ok(())
}

// verus-boundary 4a8bdc82438e87478d76c4543c4e1499ff5aca9d2ceb53d42f5f4a3cc0f130f7 Independently bind public mappings and certificate inputs before invoking L0
pub(super) fn verify(dest: &Path, lock: &Lock, checker: &Path, prior: &str) -> Result<()> {
    let pins = load(lock)?;
    history(&toml::from_str(&fs::read_to_string(prior)?)?, &pins)?;
    let dir = dest.join("finite");
    let report_bytes = fs::read(dest.join("report.json"))?;
    super::check_report(&report_bytes, &lock.functions, &lock.guarded)?;
    let report: serde_json::Value = serde_json::from_slice(&report_bytes)?;
    let rows = report["functions"].as_array().ok_or("missing functions")?;
    for (name, pin) in &pins {
        let circuit = dir.join(format!("{name}.ocirc"));
        let witness = dir.join(format!("{name}.witness"));
        bind(pin, &fs::read(&circuit)?, &fs::read(&witness)?)
            .map_err(|e| format!("{name}: {e}"))?;
        let row = rows
            .iter()
            .find(|row| row["name"] == *name)
            .ok_or("missing function")?;
        bind_wires(pin, &row["finite"]).map_err(|e| format!("{name}: {e}"))?;
        if let Some(sub) = &pin.substitution {
            let original = dir.join(format!("{name}.before.ocirc"));
            let map = dir.join(format!("{name}.os01"));
            let before = fs::read(&original)?;
            let outputs = fs::read(dir.join(format!("{name}.outputs.json")))?;
            if format!("{:x}", Sha256::digest(&before)) != sub.before_sha256
                || format!("{:x}", Sha256::digest(&outputs)) != sub.outputs_sha256
            {
                return Err(format!("unreviewed original circuit or outputs for {name}").into());
            }
            run(Command::new(checker)
                .arg("substitute")
                .arg("--before")
                .arg(original)
                .arg("--after")
                .arg(&circuit)
                .arg("--map")
                .arg(&map)
                .arg("--lemma")
                .arg(dir.join("xor-self"))
                .args(["--sha256", XOR_SELF]))?;
            check_images(&before, &fs::read(map)?, &outputs)?;
            println!("Verified {name} substitution and public output wires");
        }
        run(Command::new(checker)
            .args(["finite", "--circuit"])
            .arg(circuit)
            .arg("--witness")
            .arg(witness)
            .arg("--lrat")
            .arg(dir.join(format!("{name}.lrat"))))?;
        println!("Verified {name} circuit {}", pin.circuit_sha256);
    }
    Ok(())
}
