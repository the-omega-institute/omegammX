//! The verifier reconstructs the ordered schedule and the exact operand
//! stream independently of the compiler. Both sides read only the checkpoints.
use super::{Result, decision};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write;

use decision::Observation;

#[derive(Deserialize, Serialize)]
struct Outputs {
    active: u16,
    result: [Vec<u16>; 3],
    fallback: [Vec<u16>; 3],
}

#[derive(Deserialize)]
struct Attempt {
    name: String,
    witness: [u64; 9],
    finite: Outputs,
}

#[derive(Deserialize)]
struct Attempts {
    replayed: usize,
    functions: Vec<Attempt>,
}

pub struct Trace {
    initial: [u64; 3],
    pub source: String,
    pub inputs: Vec<[u64; 9]>,
}

#[derive(Default)]
pub struct Segment {
    pub declarations: String,
    pub commands: String,
}

impl Trace {
    // verus-boundary 9b5d582bc3cebe2b5186d1dc249c75da123bd239e2e1c81f8fdbd9f99b7ae823 Map decision::step transitions to named Omega witness statements
    pub fn from_checkpoints(points: &[[u64; 4]]) -> Result<Self> {
        if !decision::replay(points) {
            return Err("invalid checkpoint sequence or missing halt".into());
        }
        let [_, a, b, c] = points[0];
        let mut s = [a, b, c];
        let mut log = Self {
            initial: s,
            source: "module mm2::replay;\n".into(),
            inputs: Vec::new(),
        };
        for _ in 0..=a + b {
            let next = decision::step(s);
            for k in 0..=next.map_or(1, |(rule, _)| rule) {
                log.inputs.push([
                    s[0],
                    s[1],
                    s[2],
                    u64::from(k == 0),
                    u64::from(k == 1),
                    0,
                    0,
                    0,
                    1,
                ]);
            }
            match next {
                Some((_, t)) => s = t,
                None => break,
            }
        }
        log.write_source()?;
        Ok(log)
    }

    // verus-boundary 3530134eff57fe3aebce24fb4a4232f43a5ce67890f6d0fe8bfb77f5905ced1c Format the independently reconstructed operand sequence one group at a time
    pub fn segment(&self, start: usize) -> Result<Segment> {
        let end = decision::segment_end(start, self.inputs.len()).ok_or("empty segment")?;
        let mut part = Segment::default();
        for (i, &[a, b, c, d, e, _, _, _, _]) in self.inputs[start..end].iter().enumerate() {
            part.attempt(
                format!("replay{}", start + i),
                [a, b, c],
                [d, e, 0],
                a >= d && b >= e,
            )?;
        }
        part.commands.push_str("};\n");
        Ok(part)
    }

    // verus-boundary bfe76cf4b6973e9ae13a0f20ac09570b2a2a2b3514d68f2d869510f11c7c07f5 Derive the exact archive filenames from the number of replayed attempts
    pub fn files(&self) -> std::collections::BTreeSet<std::ffi::OsString> {
        let mut files = std::collections::BTreeSet::new();
        let mut start = 0;
        while let Some(end) = decision::segment_end(start, self.inputs.len()) {
            for ext in ["mm0", "mm1", "mmb"] {
                files.insert(format!("{start}.{ext}").into());
            }
            start = end;
        }
        files
    }

    // verus-boundary d994d2bd1f6afe97547ee0de239f862f4242c9c29af733ffa8721b898e721351 Drive the generated line protocol and decode its three-register responses
    pub fn drive(
        &self,
        mut input: impl std::io::Write,
        mut output: impl std::io::BufRead,
    ) -> Result<Vec<Observation>> {
        let mut state = self.initial;
        let mut rule = 0;
        let mut rows = Vec::new();
        let mut reply = String::new();
        for _ in &self.inputs {
            let [a, b, c] = state;
            let [d, e] = if rule == 0 { [1, 0] } else { [0, 1] };
            writeln!(input, "0 {a} {b} {c} {d} {e} 0 0 0 1")?;
            input.flush()?;
            reply.clear();
            output.read_line(&mut reply)?;
            let (flag, values) = reply.split_once(' ').ok_or("missing native state")?;
            let hit = flag.parse::<bool>()?;
            state = serde_json::from_str(values)?;
            rows.push((rule, hit, state));
            if !hit && rule == 1 {
                break;
            }
            rule = usize::from(!hit);
        }
        drop(input);
        if !output.fill_buf()?.is_empty() {
            return Err("extra native response".into());
        }
        self.check_native(&rows)?;
        Ok(rows)
    }

    // verus-boundary 5f7b380d07ae898529e57beb4cc79e30fbb2ef3b14e83e6ec817a3f9f9a235e6 Pass decoded native observations and initial registers to ordered_run
    pub fn check_native(&self, rows: &[Observation]) -> Result<()> {
        if !decision::ordered_run(self.initial, rows) {
            return Err("native rule or state differs from checkpoint replay".into());
        }
        Ok(())
    }

    /// The initial state and each successful transition appear once.
    // verus-boundary e4572317a6ced908fa81b2416e3d8e262ea6696099180062d4773dcbbb34f950 Encode the starting point and native hits for the eight-slot driver protocol
    pub fn write_totals(
        &self,
        attempts: &[Observation],
        id: usize,
        mut input: impl std::io::Write,
    ) -> Result<Vec<[u64; 3]>> {
        let mut states = vec![self.initial];
        states.extend(attempts.iter().filter(|row| row.1).map(|row| row.2));
        for [a, b, c] in &states {
            writeln!(input, "{id} {a} {b} {c} 0 0 0 0 0")?;
        }
        Ok(states)
    }

    // verus-boundary 2c375ff234ad38acbb9dd73b133299b529ba62d32671ea90ae927658162b5277 Match JSON responses with states and compare against decision::exponent_sum
    pub fn read_totals(&self, states: &[[u64; 3]], lines: &mut std::str::Lines<'_>) -> Result<u64> {
        let initial = decision::exponent_sum(self.initial).ok_or("invalid initial state")?;
        if states.len() as u64 != self.initial[0] + self.initial[1] + 1 {
            return Err("wrong number of states".into());
        }
        for (i, &state) in states.iter().enumerate() {
            let record = lines
                .next()
                .and_then(|line| line.strip_prefix("true "))
                .ok_or("missing or inactive exponent_total result")?;
            let [actual]: [u64; 1] = serde_json::from_str(record)?;
            if actual != initial || decision::exponent_sum(state) != Some(actual) {
                return Err(format!("exponent total mismatch at state {i}").into());
            }
        }
        Ok(initial)
    }

    /// Drive the reviewed circuit from its own previous output. Reported
    /// witnesses are observations to check, never the source of the state.
    // verus-boundary 12686c96f7bdaea57795180b8bbe246fd8d61a6e106044e36e6659ec3df37707 Decode and authenticate OC01, JSON fields and wire indices for append_gates and ordered_run
    pub fn recompute(
        &self,
        circuit: &[u8],
        witness: &[u8],
        report: &[u8],
        pins: [&str; 2],
    ) -> Result<()> {
        let digest = format!("{:x}", Sha256::digest(circuit));
        if !decision::preserved(pins[0], Some(&digest))
            || circuit.len() < 12
            || &circuit[..4] != b"OC01"
        {
            return Err("unreviewed trace circuit".into());
        }
        let word = |p: &[u8]| usize::from(u16::from_le_bytes([p[0], p[1]]));
        if word(&circuit[4..]) != 576 || circuit.len() != 12 + 4 * word(&circuit[6..]) {
            return Err("wrong trace circuit dimensions".into());
        }
        let gates = circuit[12..]
            .chunks_exact(4)
            .map(|p| (word(p), word(&p[2..])))
            .collect::<Vec<_>>();
        let report: Attempts = serde_json::from_slice(report)?;
        if !decision::inventory(report.replayed, self.inputs.len()) {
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
        let mut rows = Vec::new();
        for (name, expected) in self.inputs.iter().enumerate() {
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
            if expected != &args
                || (rows.is_empty()
                    && (record.witness != args || !decision::bound_witness(576, &bytes, witness)))
            {
                return Err(format!("incorrect input at {name}").into());
            }
            let mut w = vec![false, false, true];
            for byte in bytes {
                w.extend((0..8).map(|i| byte & (1 << i) != 0));
            }
            if !decision::append_gates(&mut w, &gates)
                || w.get(word(&circuit[8..])) != Some(&true)
                || w.get(word(&circuit[10..])) != Some(&false)
            {
                return Err(format!("invalid trace circuit evaluation at {name}").into());
            }
            let bit = |n: u16| {
                w.get(usize::from(n))
                    .copied()
                    .filter(|_| n != 0)
                    .ok_or("invalid trace output wire")
            };
            let hit = bit(map.active)?;
            let lanes = if hit { &map.result } else { &map.fallback };
            for (v, lane) in state.iter_mut().zip(lanes) {
                if lane.len() != 64 {
                    return Err("invalid trace lane width".into());
                }
                *v = 0;
                for (i, &index) in lane.iter().enumerate() {
                    *v |= u64::from(bit(index)?) << i;
                }
            }
            rows.push((rule, hit, state));
            next = if hit {
                Some(0)
            } else if rule == 0 {
                Some(1)
            } else {
                None
            };
        }
        if next.is_some() || !decision::ordered_run(self.initial, &rows) {
            return Err("circuit differs from ordered checkpoint replay".into());
        }
        Ok(())
    }

    // verus-boundary 3e54017f231d03b8d5a8a8dffaed1903e9f8199b2bd311916a4dc6d0a3402abc Encode a single reusable transfer function and its initial witness
    fn write_source(&mut self) -> Result<()> {
        let s = self.initial;
        let den = [1, 0, 0];
        let num = [0, 0, 1];
        writeln!(self.source, "fn transfer3(s: Reg[3], den: Reg[3], num: Reg[3]) -> (bool, Reg[3])
    witness(s={s:?},den={den:?},num={num:?})
    requires forall i in 0..3 => s[i] <= 10000 && num[i] <= 10000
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
        Ok(())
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
