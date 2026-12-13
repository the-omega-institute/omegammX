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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    source: PathBuf,
    source_sha256: String,
    inputs: Vec<u64>,
    circuit_sha256: String,
}

pub type Pins = BTreeMap<String, Pin>;

// verus-boundary 6f8d9f84b0a89fc1f17684903e2d76387b7c113262160e89302759c35288765f Serialize historical TOML records for decision::preserved
pub fn history(previous: &Pins, current: &Pins) -> Result<()> {
    for (name, old) in previous {
        let prior = toml::to_string(old)?;
        let new = current.get(name).map(toml::to_string).transpose()?;
        if !decision::preserved(&prior, new.as_deref()) {
            return Err(format!("changed or missing finite pin for {name}").into());
        }
    }
    Ok(())
}

// verus-boundary ebefa85f860a4f3107bf66afe731264a58a373355ed8e93b1c6c5aa0919a1539 Join the declared package inventory with pins and hash source files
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

// verus-boundary 5863949612cf2ade7a4161fc33e10d212f6601d526a7450b432f5ef03fa9ed7c Copy validated compiler outputs to the isolated job artifact
pub(super) fn publish(out: &Path, dest: &Path, lock: &Lock) -> Result<()> {
    let from = out.join("finite");
    let to = dest.join("finite");
    fs::create_dir_all(&to)?;
    for (name, pin) in load(lock)? {
        bind(
            &pin,
            &fs::read(from.join(format!("{name}.ocirc")))?,
            &fs::read(from.join(format!("{name}.witness")))?,
        )
        .map_err(|e| format!("{name}: {e}"))?;
        for ext in ["ocirc", "witness", "lrat"] {
            let file = format!("{name}.{ext}");
            fs::copy(from.join(&file), to.join(&file))?;
        }
    }
    Ok(())
}

// verus-boundary 16630c74d48680a3c8d534fb4b0be1393a1ebfb534cd70c7174b81ced09ec9f1 Read the baseline and proof files and invoke the pinned L0 reader
pub(super) fn verify(dest: &Path, lock: &Lock, checker: &Path, prior: &str) -> Result<()> {
    let pins = load(lock)?;
    history(&toml::from_str(&fs::read_to_string(prior)?)?, &pins)?;
    let dir = dest.join("finite");
    for (name, pin) in &pins {
        let circuit = dir.join(format!("{name}.ocirc"));
        let witness = dir.join(format!("{name}.witness"));
        bind(pin, &fs::read(&circuit)?, &fs::read(&witness)?)
            .map_err(|e| format!("{name}: {e}"))?;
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
