//! Compiled alongside the freshly generated transfer3 module.
use std::io::{Error, Result, Write};

// verus-boundary 6b7d91b907f82581cc824a3f0e3508b69f08dea950264c4dba4d262e7698fa98 Encode checkpoint words and terminal observations without padding
fn record(out: &mut impl Write, words: &[u64]) -> Result<()> {
    for word in words {
        out.write_all(&word.to_le_bytes())?;
    }
    Ok(())
}

// verus-boundary 159ef0ff8e5dd5a831097917d3267ff5a5ce91667e6e88757850231f259ea63d Feed every native reply back into the generated function and record successful intervals and both misses
pub fn drive(
    mut out: impl Write,
    mut state: [u64; 3],
    stride: u64,
    mut transfer: impl FnMut([u64; 9]) -> (bool, [u64; 3]),
) -> Result<u64> {
    let [a, b, c] = state;
    let mut hits = 0;
    let mut rule = 0;
    let mut attempts = 0;
    record(&mut out, &[0, a, b, c])?;
    loop {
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
        let (hit, next) = transfer(std::hint::black_box(args));
        attempts += 1;
        if hit != (state[rule] > 0) {
            return Err(Error::other("incorrect native guard"));
        }
        if hit {
            let mut expected = state;
            expected[rule] -= 1;
            expected[2] += 1;
            if next != expected {
                return Err(Error::other("incorrect native transfer"));
            }
            hits += 1;
            if hits % stride == 0 {
                record(&mut out, &[hits, next[0], next[1], next[2]])?;
            }
            rule = 0;
        } else {
            if next != state {
                return Err(Error::other("native miss changed state"));
            }
            if hits == a + b {
                record(
                    &mut out,
                    &[rule as u64, u64::from(hit), next[0], next[1], next[2]],
                )?;
            }
            if rule == 1 {
                break;
            }
            rule = 1;
        }
        state = next;
    }
    if hits != a + b || attempts != a + 2 * b + 2 {
        return Err(Error::other("wrong native length"));
    }
    record(&mut out, &[attempts])?;
    out.flush()?;
    Ok(attempts)
}
