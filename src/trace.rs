//! The verifier reconstructs the ordered schedule and the exact operand
//! stream independently of the compiler. Both sides read only the checkpoints.
use super::{Result, decision};
use sha2::{Digest, Sha256};
use std::fmt::Write;

use decision::Observation;

pub struct Trace {
    initial: [u64; 3],
    expected: Vec<Observation>,
    pub source: String,
    pub names: Vec<String>,
    pub declarations: String,
    pub commands: String,
}

impl Trace {
    // verus-boundary 01e3089064d5769d5ac7be1319d78eb8c376e2b1492e08deb04602d2493724c4 Map decision::step transitions to named Omega witness statements
    pub fn from_checkpoints(points: &[[u64; 4]]) -> Result<Self> {
        if !decision::replay(points) {
            return Err("invalid checkpoint sequence or missing halt".into());
        }
        let [_, a, b, c] = points[0];
        let mut s = [a, b, c];
        let mut log = Self {
            initial: s,
            expected: Vec::new(),
            source: "module mm2::replay;\n".into(),
            names: Vec::new(),
            declarations: String::new(),
            commands: String::new(),
        };
        let mut count = 24; // eight terms plus sixteen definitions in genesis
        for time in 0..=a + b {
            let next = decision::step(s);
            for k in 0..=next.map_or(1, |(rule, _)| rule) {
                let name = format!("step{time}_rule{k}");
                let mut den = [0; 3];
                den[k] = 1;
                let hit = next.filter(|(rule, _)| *rule == k);
                log.expected
                    .push((k, hit.is_some(), hit.map_or(s, |(_, t)| t)));
                let size = log.attempt(name, s, den, hit.is_some())?;
                count = decision::next(count, size, 4096)
                    .ok_or("trace exceeds the L0 declaration capacity")?;
            }
            match next {
                Some((_, t)) => s = t,
                None => break,
            }
        }
        log.commands.push_str("};\n");
        Ok(log)
    }

    // verus-boundary ad54e7ffc19b17e8df7fc6e2a8f5540e02637194d8b46b937c767d81cc898362 Drive the generated line protocol and decode its three-register responses
    pub fn drive(
        &self,
        mut input: impl std::io::Write,
        mut output: impl std::io::BufRead,
    ) -> Result<Vec<Observation>> {
        let mut state = self.initial;
        let mut rule = 0;
        let mut rows = Vec::new();
        let mut reply = String::new();
        for id in 0..self.names.len() {
            let [a, b, c] = state;
            let [d, e] = if rule == 0 { [1, 0] } else { [0, 1] };
            writeln!(input, "{id} {a} {b} {c} {d} {e} 0 0 0 1")?;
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

    // verus-boundary e47afced6a6243b32c942afdbc032ba64b833d8a3394340b65b5eaf9ff40f55b Compare decoded attempts against the ordered results of decision::step
    pub fn check_native(&self, rows: &[Observation]) -> Result<()> {
        if !decision::same_run(&self.expected, rows) {
            return Err("native rule or state differs from checkpoint replay".into());
        }
        Ok(())
    }

    // verus-boundary 02e5fbf47ba15b8295532d29c16c873f6a2342991939c7eebe965bee7cfdd345 Encode one attempted fraction into Omega, MM0 and MM1 formats
    fn attempt(&mut self, name: String, s: [u64; 3], den: [u64; 3], hit: bool) -> Result<usize> {
        let num = [0, 0, 1];
        writeln!(self.source, "fn {name}(s: Reg[3], den: Reg[3], num: Reg[3]) -> (bool, Reg[3])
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
        self.names.push(name);
        Ok(cells.len())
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
