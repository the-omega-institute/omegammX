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

}
