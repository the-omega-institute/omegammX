//! The verifier reconstructs the ordered schedule and the exact operand
//! stream independently of the compiler. Both sides read only the checkpoints.
use super::{Result, decision};
use serde::de::{Error, SeqAccess, Visitor};
use serde::ser::{SerializeSeq, Serializer};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::io::{BufRead, Read};

use decision::Observation;

/// A flag and up to four decimal u64s fit within 128 bytes.
// verus-boundary 731703475ab77b04f2d0186229582e87179e12f66c39a7492e53f22c447ecdd6 Bound a complete driver line before decoding its flag and fixed-size JSON array
pub(super) fn reply<T: serde::de::DeserializeOwned>(
    output: &mut impl BufRead,
    line: &mut String,
) -> Result<(bool, T)> {
    line.clear();
    let n = output.take(129).read_line(line)?;
    if n > 128 || !line.ends_with('\n') {
        return Err("incomplete or oversized driver response".into());
    }
    let (flag, values) = line.split_once(' ').ok_or("missing driver result")?;
    Ok((flag.parse()?, serde_json::from_str(values)?))
}

#[derive(Deserialize, Serialize)]
pub(super) struct Outputs {
    pub(super) active: u16,
    pub(super) result: [Vec<u16>; 3],
    pub(super) fallback: [Vec<u16>; 3],
}

pub(super) struct Circuit {
    pub(super) gates: Vec<(usize, usize)>,
    pub(super) filter: usize,
    pub(super) bad: usize,
}

impl Circuit {
    // verus-boundary 62a64c47d76fb026f43e729b3831718976188cc7af133c5b8bdce61c11628fb7 Decode the OC01 header and ordered NAND inputs shared by both replay modes
    pub(super) fn decode(bytes: &[u8], input_bits: usize) -> Result<Self> {
        let word = |p: &[u8]| usize::from(u16::from_le_bytes([p[0], p[1]]));
        if bytes.len() < 12
            || &bytes[..4] != b"OC01"
            || word(&bytes[4..]) != input_bits
            || bytes.len() != 12 + 4 * word(&bytes[6..])
        {
            return Err("wrong circuit dimensions".into());
        }
        Ok(Self {
            gates: bytes[12..]
                .chunks_exact(4)
                .map(|p| (word(p), word(&p[2..])))
                .collect(),
            filter: word(&bytes[8..]),
            bad: word(&bytes[10..]),
        })
    }

    // verus-boundary c30da80e79ea5e8cf3060f100f5593efd1e72371e68ab1f13ba6865d898aef6d Encode one little-endian input and decode the guarded result of append_gates
    pub(super) fn evaluate<const N: usize>(
        &self,
        bytes: &[u8],
        active: u16,
        result: &[Vec<u16>],
        fallback: &[Vec<u16>],
    ) -> Result<(bool, [u64; N])> {
        let mut w = vec![0, 0, u64::MAX];
        for byte in bytes {
            w.extend((0..8).map(|i| if byte & (1 << i) != 0 { u64::MAX } else { 0 }));
        }
        if !decision::append_gates(&mut w, &self.gates)
            || w.get(self.filter) != Some(&u64::MAX)
            || w.get(self.bad) != Some(&0)
        {
            return Err("invalid circuit evaluation".into());
        }
        let bit = |n: u16| {
            w.get(usize::from(n))
                .copied()
                .filter(|_| n != 0)
                .map(|column| column == u64::MAX)
                .ok_or("invalid output wire")
        };
        let hit = bit(active)?;
        let lanes = if hit { result } else { fallback };
        if lanes.len() != N || lanes.iter().any(|lane| lane.len() != 64) {
            return Err("invalid output dimensions".into());
        }
        let mut words = [0; N];
        for (word, lane) in words.iter_mut().zip(lanes) {
            for (i, &index) in lane.iter().enumerate() {
                *word |= u64::from(bit(index)?) << i;
            }
        }
        Ok((hit, words))
    }
}

#[derive(Deserialize)]
pub(super) struct Attempt {
    pub(super) name: String,
    pub(super) witness: [u64; 9],
    pub(super) finite: Outputs,
}

#[derive(Deserialize)]
struct Attempts {
    replayed: usize,
    functions: Vec<Attempt>,
}

pub struct Trace {
    initial: [u64; 3],
    pub source: String,
}

#[derive(Default)]
pub struct Segment {
    pub declarations: String,
    pub commands: String,
}

impl<'de> Visitor<'de> for &Trace {
    type Value = ();

    // verus-boundary 3e680abe3422a736394bd7aafee31881778418881de52dfbdde0dafeacc352df Describe the native JSON array format to serde
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an array of ordered native attempts")
    }

    // verus-boundary 692bf3b2f468eb129bd7363bc6683c18d3fc61b9134e658c3249aa414c0fcb9d Decode observations one at a time for the absolute index checked by check_attempt
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<(), A::Error> {
        let total = decision::attempt_count(self.initial);
        let mut start = 0;
        while let Some(end) = decision::segment_end(start, total) {
            for i in start..end {
                let row = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(i, &self))?;
                if !decision::check_attempt(self.initial, i, row) {
                    return Err(A::Error::custom(format!(
                        "native attempt {i} differs from replay"
                    )));
                }
            }
            start = end;
        }
        if seq.next_element::<Observation>()?.is_some() {
            return Err(A::Error::custom("extra native attempt after halt"));
        }
        Ok(())
    }
}

impl Trace {
    // verus-boundary 30f45bf152b3dd4851a176580a65b090123c5ff6ceb04e81021294e8aa2f1f17 Read initial registers after decision::replay validates the ordered checkpoints
    pub fn from_checkpoints(points: &[[u64; 4]]) -> Result<Self> {
        if !decision::replay(points) {
            return Err("invalid checkpoint sequence or missing halt".into());
        }
        let [_, a, b, c] = points[0];
        let initial = [a, b, c];
        Ok(Self {
            initial,
            source: Self::source(initial, 10000)?,
        })
    }

    // verus-boundary 71ce7db9ef3bb5c69fa0808d030f62d0029befd28b4fc57573f5cabfb4df996e Encode attempt_input as three registers, denominator and numerator for the compiler and circuit
    pub fn inputs(&self) -> impl ExactSizeIterator<Item = [u64; 9]> {
        let initial = self.initial;
        (0..decision::attempt_count(initial)).map(move |i| {
            let ([a, b, c], k) =
                decision::attempt_input(initial, i).expect("index below attempt count");
            [a, b, c, u64::from(k == 0), u64::from(k == 1), 0, 0, 0, 1]
        })
    }

    // verus-boundary d7faa81f6d7e282e4e2f3cdf6660b33a237bbd10c7f278b78822048d612b82d8 Read one complete JSON sequence and reject trailing data after the closing bracket
    pub fn check_native_reader(&self, input: impl std::io::Read) -> Result<()> {
        let mut decoder = serde_json::Deserializer::from_reader(std::io::BufReader::new(input));
        (&mut decoder).deserialize_seq(self)?;
        decoder.end()?;
        Ok(())
    }

    // verus-boundary 371087d76ecc6acabe139f74f6b83d680cb737581810d05e854c40fac4db8496 Format the independently reconstructed operand sequence one group at a time
    pub fn segment(&self, start: usize) -> Result<Segment> {
        let end = decision::segment_end(start, self.inputs().len()).ok_or("empty segment")?;
        let mut part = Segment::default();
        for (i, [a, b, c, d, e, _, _, _, _]) in self.inputs().enumerate().take(end).skip(start) {
            part.attempt(format!("replay{i}"), [a, b, c], [d, e, 0], a >= d && b >= e)?;
        }
        part.commands.push_str("};\n");
        Ok(part)
    }

    /// Directory entries have unique names. The verifier also opens all
    /// three required paths per segment, so a missing member cannot pass.
    // verus-boundary 82c4d891225bd59f48a40459f1f03329c8a2afb523e9078ad2acbabebcc79d33 Decode canonical directory entries for segment_file and inventory
    pub fn check_files(
        &self,
        entries: impl Iterator<Item = std::io::Result<std::ffi::OsString>>,
    ) -> Result<()> {
        let total = self.inputs().len();
        let expected = total.div_ceil(decision::SEGMENT) * 3;
        let mut seen = 0;
        for raw in entries {
            let name = raw?.into_string().map_err(|_| "invalid trace filename")?;
            let (number, ext) = name.split_once('.').ok_or("missing trace extension")?;
            let start = number.parse::<usize>()?;
            if !decision::segment_file(start, total)
                || number != start.to_string()
                || !matches!(ext, "mm0" | "mm1" | "mmb")
                || seen >= expected
            {
                return Err(format!("unexpected trace certificate {name}").into());
            }
            seen += 1;
        }
        if !decision::inventory(seen, expected) {
            return Err("missing trace certificate files".into());
        }
        Ok(())
    }

    // verus-boundary 8bbc15fe6851231508ccf25b4dbe4e06c77377b183cf4eae7850a70f2915118f Stream check_attempt observations to JSON and queue exponent queries for the initial state and hits
    pub fn drive(
        &self,
        mut input: impl std::io::Write,
        mut output: impl BufRead,
        mut archive: impl std::io::Write,
        total: usize,
        mut queries: impl std::io::Write,
    ) -> Result<usize> {
        let sum = decision::exponent_sum(self.initial).ok_or("invalid initial state")?;
        let mut states = 0;
        let mut query = |s: [u64; 3]| -> Result<()> {
            if decision::exponent_sum(s) != Some(sum) {
                return Err(format!("exponent total mismatch at state {states}").into());
            }
            let [a, b, c] = s;
            writeln!(queries, "{total} {a} {b} {c} 0 0 0 0 0")?;
            states += 1;
            Ok(())
        };
        let mut state = self.initial;
        query(state)?;
        let mut rule = 0;
        let count = self.inputs().len();
        let mut encoder = serde_json::Serializer::new(&mut archive);
        let mut rows = encoder.serialize_seq(Some(count))?;
        let mut line = String::new();
        for i in 0..count {
            let [a, b, c] = state;
            let [d, e] = if rule == 0 { [1, 0] } else { [0, 1] };
            writeln!(input, "0 {a} {b} {c} {d} {e} 0 0 0 1")?;
            input.flush()?;
            let (hit, after) =
                reply(&mut output, &mut line).map_err(|e| format!("native attempt {i}: {e}"))?;
            let row = (rule, hit, after);
            if !decision::check_attempt(self.initial, i, row) {
                return Err(format!("native attempt {i} differs from replay").into());
            }
            rows.serialize_element(&row)?;
            state = after;
            if hit {
                query(state)?;
            }
            rule = usize::from(!hit);
        }
        drop(input);
        if !output.fill_buf()?.is_empty() {
            return Err("extra native response".into());
        }
        rows.end()?;
        archive.flush()?;
        queries.flush()?;
        Ok(states)
    }

    // verus-boundary 5f7b380d07ae898529e57beb4cc79e30fbb2ef3b14e83e6ec817a3f9f9a235e6 Pass decoded native observations and initial registers to ordered_run
    pub fn check_native(&self, rows: &[Observation]) -> Result<()> {
        if !decision::ordered_run(self.initial, rows) {
            return Err("native rule or state differs from checkpoint replay".into());
        }
        Ok(())
    }

    /// Each queued state was already checked against the same initial sum in drive.
    // verus-boundary 3aef2fb197996964fdd6753d42bfdbab4b6b34e49dd04dfea52e9c103f83593c Match each queued query to one active reply equal to the initial exponent_sum
    pub fn read_totals(&self, states: usize, output: &mut impl BufRead) -> Result<u64> {
        let initial = decision::exponent_sum(self.initial).ok_or("invalid initial state")?;
        if states as u64 != self.initial[0] + self.initial[1] + 1 {
            return Err("wrong number of states".into());
        }
        let mut line = String::new();
        for i in 0..states {
            let (active, [actual]): (bool, [u64; 1]) =
                reply(output, &mut line).map_err(|e| format!("exponent_total state {i}: {e}"))?;
            if !active || actual != initial {
                return Err(format!("exponent total mismatch at state {i}").into());
            }
        }
        Ok(initial)
    }

    /// Drive the reviewed circuit from its own previous output. Reported
    /// witnesses are observations to check, never the source of the state.
    // verus-boundary 7ffc1d3e9b75348a64b1eb2f906be5d0a59af01f3df1ca356ffc00bbdef1e524 Decode and authenticate OC01, JSON fields and wire indices for append_gates and ordered_run
    pub fn recompute(
        &self,
        circuit: &[u8],
        witness: &[u8],
        report: &[u8],
        pins: [&str; 2],
    ) -> Result<()> {
        let digest = format!("{:x}", Sha256::digest(circuit));
        if !decision::preserved(pins[0], Some(&digest)) {
            return Err("unreviewed trace circuit".into());
        }
        let network = Circuit::decode(circuit, 576)?;
        let report: Attempts = serde_json::from_slice(report)?;
        if !decision::inventory(report.replayed, self.inputs().len()) {
            return Err("missing or extra circuit attempts".into());
        }
        let [record] = report.functions.as_slice() else {
            return Err("expected one transfer function".into());
        };
        let map = &record.finite;
        let hash = format!("{:x}", Sha256::digest(serde_json::to_vec(map)?));
        if !decision::preserved(pins[1], Some(&hash)) || record.name != "transfer3" {
            return Err("unreviewed transfer outputs".into());
        }
        let mut state = self.initial;
        let mut next = Some(0usize);
        for (name, expected) in self.inputs().enumerate() {
            let rule = next.ok_or("extra circuit attempt after halt")?;
            let [x, y, z] = state;
            let args = [
                x,
                y,
                z,
                u64::from(rule == 0),
                u64::from(rule == 1),
                0,
                0,
                0,
                1,
            ];
            let bytes = args
                .into_iter()
                .flat_map(u64::to_le_bytes)
                .collect::<Vec<_>>();
            if expected != args
                || (name == 0
                    && (record.witness != args || !decision::bound_witness(576, &bytes, witness)))
            {
                return Err(format!("incorrect input at {name}").into());
            }
            let (hit, next_state) = network
                .evaluate(&bytes, map.active, &map.result, &map.fallback)
                .map_err(|e| format!("trace circuit at {name}: {e}"))?;
            state = next_state;
            if !decision::check_attempt(self.initial, name, (rule, hit, state)) {
                return Err(format!("circuit attempt {name} differs from replay").into());
            }
            next = if hit {
                Some(0)
            } else if rule == 0 {
                Some(1)
            } else {
                None
            };
        }
        if next.is_some() {
            return Err("circuit differs from ordered checkpoint replay".into());
        }
        Ok(())
    }

    // verus-boundary 07d000e0c97575cfa92f216ee9de8d19dffc3a38e8d1b4a73610a5f89ea4cde3 Encode a single reusable transfer function and its initial witness
    pub(super) fn source(s: [u64; 3], limit: u64) -> Result<String> {
        let mut source = String::from("module mm2::replay;\n");
        let den = [1, 0, 0];
        let num = [0, 0, 1];
        writeln!(source, "fn transfer3(s: Reg[3], den: Reg[3], num: Reg[3]) -> (bool, Reg[3])
    witness(s={s:?},den={den:?},num={num:?})
    requires forall i in 0..3 => s[i] <= {limit} && num[i] <= {limit}
    ensures result.0 == true ==> (forall i in 0..3 => s[i] >= den[i] && result.1[i] == (s[i] - den[i]) + num[i])
    ensures result.0 == false ==> (exists i in 0..3 => s[i] < den[i]) && result.1 == s
{{
    if s >= den {{
        let next = (s - den) + num;
        return (true, next);
    }} else {{
        return (false, s);
    }}
}}")?;
        Ok(source)
    }
}

impl Segment {
    // verus-boundary 98b151c00405b515198192214b4094d80b07a2dc19a044b87b7e5e0538a8161e Reconstruct MM0 and MM1 operands for a single ordered rule attempt
    fn attempt(&mut self, name: String, s: [u64; 3], den: [u64; 3], hit: bool) -> Result<()> {
        let num = [0, 0, 1];

        let mut cells = Vec::new();
        for i in 0..3 {
            cells.extend([('s', 10000, s[i]), ('s', 10000, num[i])]);
        }
        for i in 0..3 {
            cells.push(('s', s[i], den[i]));
            if s[i] < den[i] {
                break;
            }
        }
        if hit {
            for i in 0..3 {
                cells.push(('s', s[i], den[i]));
            }
            for i in 0..3 {
                cells.push(('a', s[i] - den[i], num[i]));
            }
        }
        for (i, &(op, x, y)) in cells.iter().enumerate() {
            let suffix = if i == 0 {
                "witness".into()
            } else if i + 1 == cells.len() {
                "sound".into()
            } else {
                format!("trace{i}")
            };
            let z = if op == 'a' {
                x as i128 + y as i128
            } else {
                x as i128 - y as i128
            };
            let literal = if z < 0 {
                format!("{{0 - {}}}", -z)
            } else {
                z.to_string()
            };
            writeln!(
                self.commands,
                "  (arithmetic '{name}_{suffix} '{op} {x} {y} {literal})"
            )?;
            let (expected, actual) = expression(op, x, y, z);
            writeln!(
                self.declarations,
                "theorem {name}_{suffix}: $ claim {expected} $ > $ claim {actual} $;"
            )?;
        }
        Ok(())
    }

    // verus-boundary 8a3e96d2bdba4c6ba55849123402efa41ecc31d1de096c8a7c9716ce5c1f7c40 Decode the MM0 and MM1 envelopes and authenticate the tactic digest
    pub fn bind(&self, genesis: &str, spec: &str, source: &str, tactic_sha256: &str) -> Result<()> {
        if !decision::preserved(&self.declarations, spec.strip_prefix(genesis)) {
            return Err("MM0 operand schedule differs from replay".into());
        }
        let tactic = source
            .strip_prefix(genesis)
            .and_then(|s| s.strip_prefix('\n'))
            .and_then(|s| s.strip_suffix(&self.commands))
            .and_then(|s| s.strip_suffix("\ndo {\n"))
            .ok_or("MM1 operand schedule differs from replay")?;
        if format!("{:x}", Sha256::digest(tactic.as_bytes())) != tactic_sha256 {
            return Err("unexpected trace tactic".into());
        }
        Ok(())
    }
}

// Recover each carry/borrow from the whole low prefix, independently of the
// producer's next-carry recurrence. The suffix above the low prefix is live.
// verus-boundary 836a7b89f2daae448de324e83a7711005fcf00e16a6f3a1d541b87e7cebbb340 Serialize a cell record as two prefix expressions for MM0
pub(super) fn expression(op: char, x: u64, y: u64, z: i128) -> (String, String) {
    let n = 64 - (x | y).leading_zeros();
    let terminal = match z >> n {
        -1 => "deficit",
        0 => "n0",
        _ => "( b1 n0 )",
    };
    let (mut expected, mut actual) = (terminal.to_owned(), terminal.to_owned());
    let carry = |i| {
        let m = (1u128 << i) - 1;
        let (p, q) = (x as u128 & m, y as u128 & m);
        if op == 'a' { p + q > m } else { p < q }
    };
    for i in (0..n).rev() {
        let cell = format!("{op}{}{}{}", (x >> i) & 1, (y >> i) & 1, u8::from(carry(i)));
        expected = format!("( b{} {expected} )", (z >> i) & 1);
        actual = if carry(i + 1) {
            format!("( {cell} dead {actual} )")
        } else {
            format!("( {cell} {actual} dead )")
        };
    }
    (expected, actual)
}
