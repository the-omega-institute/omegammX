//! Decisions shared by the executable and the standalone Verus proof.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use vstd::prelude::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

verus! {

pub fn covered(total: u64, cases: u64, nodes: u64, obligations: u64,
    guarded: bool, active: u64, fallback: u64) -> (yes: bool)
    ensures yes == (total == 5000 && cases == total && nodes > 0 && obligations >= nodes &&
        (!guarded || (active > 0 && fallback > 0 && active + fallback == cases))),
{
    total == 5000 && cases == total && nodes > 0 && obligations >= nodes &&
        (!guarded || (active > 0 && fallback > 0 && active < cases && fallback == cases - active))
}

pub fn preserved(previous: &str, current: Option<&str>) -> (yes: bool)
    ensures yes == (current.is_some() && current.unwrap()@ == previous@),
{
    match current {
        Some(value) => value == previous,
        None => false,
    }
}

pub fn paired(witness: bool, result: bool) -> (accept: bool)
    ensures accept == (witness && result),
{
    witness && result
}

pub fn allowed(axiom: bool, theorem: bool, delimiters: usize) -> (ok: bool)
    ensures ok == (!axiom && (theorem ==> delimiters == 4)),
{
    !axiom && (!theorem || delimiters == 4)
}

/// No addition can wrap, and each command advances the cursor.
pub fn next(start: usize, count: usize, limit: usize) -> (end: Option<usize>)
    ensures
        end.is_some() == (count > 0 && start + count <= limit),
        end.is_some() ==> start < end.unwrap() <= limit && end.unwrap() == start + count,
{
    if count > 0 && start < limit && count <= limit - start {
        Some(start + count)
    } else {
        None
    }
}

pub fn reference(id: usize, prior: usize) -> (ok: bool)
    ensures ok == (id < prior),
{
    id < prior
}

pub fn inventory(decoded: usize, declarations: usize) -> (ok: bool)
    ensures ok == (decoded > 0 && decoded == declarations),
{
    decoded != 0 && decoded == declarations
}

pub fn pinned(rev: &[u8]) -> (ok: bool)
    ensures ok == (rev.len() == 40 && forall |j: int| 0 <= j < rev.len() ==>
        (48 <= #[trigger] rev[j] <= 57 || 97 <= rev[j] <= 102)),
{
    if rev.len() != 40 { return false; }
    let mut i = 0;
    while i < rev.len()
        invariant i <= rev.len(),
            forall |j: int| 0 <= j < i ==> (48 <= #[trigger] rev[j] <= 57 || 97 <= rev[j] <= 102),
        decreases rev.len() - i,
    {
        let c = rev[i];
        if !(48 <= c && c <= 57 || 97 <= c && c <= 102) { return false; }
        i += 1;
    }
    true
}


/// An exponent vector for the ordered program [5/2, 5/3].
/// Valid inputs fit a bounded replay of up to 10,000 transitions.
pub fn valid_start(s: [u64; 3]) -> (yes: bool)
    ensures yes == (s[0] + s[1] + s[2] <= 10000),
{
    s[0] <= 10000 && s[1] <= 10000 - s[0] && s[2] <= 10000 - s[0] - s[1]
}

pub fn step(s: [u64; 3]) -> (out: Option<(usize, [u64; 3])>)
    ensures
        out.is_none() == (s[0] + s[1] + s[2] > 10000 || (s[0] == 0 && s[1] == 0)),
        out.is_some() ==> ({
            let k = out.unwrap().0;
            let t = out.unwrap().1;
            &&& ((k == 0 && s[0] > 0 && t[0] + 1 == s[0] && t[1] == s[1])
                || (k == 1 && s[0] == 0 && s[1] > 0 && t[0] == s[0] && t[1] + 1 == s[1]))
            &&& t[2] == s[2] + 1
            &&& t[0] + t[1] + 1 == s[0] + s[1]
            &&& t[0] + t[1] + t[2] == s[0] + s[1] + s[2]
        }),
{
    if !valid_start(s) { return None; }
    if s[0] > 0 {
        Some((0, [s[0] - 1, s[1], s[2] + 1]))
    } else if s[1] > 0 {
        Some((1, [s[0], s[1] - 1, s[2] + 1]))
    } else { None }
}

/// Replay every transition, requiring an ordered checkpoint at halt.
pub fn replay(records: &[[u64; 4]]) -> (ok: bool)
    ensures ok ==> records.len() >= 2 && records[0][0] == 0 &&
        records[records.len()-1][0] == records[0][1] + records[0][2] &&
        records[records.len()-1][1] == 0 && records[records.len()-1][2] == 0 &&
        records[records.len()-1][3] == records[0][1] + records[0][2] + records[0][3],
{
    if records.len() < 2 || records[0][0] != 0 { return false; }
    let mut s = [records[0][1], records[0][2], records[0][3]];
    if !valid_start(s) { return false; }
    let mut i = 1usize;
    let mut time = 0u64;
    loop
        invariant
            records.len() >= 2,
            records[0][0] == 0,
            i < records.len(),
            s[0] + s[1] + s[2] <= 10000,
            time + s[0] + s[1] == records[0][1] + records[0][2],
            s[2] == time + records[0][3],
        decreases s[0] + s[1],
    {
        let transition = step(s);
        if transition.is_none() { return false; }
        s = transition.unwrap().1;
        time += 1;
        let r = records[i];
        if r[0] < time { return false; }
        if r[0] == time {
            if r[1] != s[0] || r[2] != s[1] || r[3] != s[2] { return false; }
            if i + 1 == records.len() {
                return s[0] == 0 && s[1] == 0;
            }
            i += 1;
        }
    }
}
}
