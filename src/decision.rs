//! Decisions shared by the executable and the standalone Verus proof.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use vstd::prelude::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// Only the production build has the freshly emitted library beside this file.
#[cfg(omega_generated)]
#[path = "cargo_ws/src/lib.rs"]
mod generated;

verus! {

pub const SEGMENT: usize = 256;

/// L0 verifies the gate images. Check each public wire against that same table.
pub fn mapped_wire(inputs: u16, table: &[u16], src: u16, dst: u16) -> (ok: bool)
    ensures
        ok == (src != 0 && dst != 0 && if src <= inputs + 2 {
            src == dst
        } else {
            src - inputs - 3 < table.len() && table@[src - inputs - 3] == dst
        }),
{
    let first = inputs as usize + 3;
    if src == 0 || dst == 0 { return false; }
    if (src as usize) < first { return src == dst; }
    let i = src as usize - first;
    i < table.len() && table[i] == dst
}

/// Absolute attempt numbers are never reset between certificates.
pub fn segment_end(start: usize, total: usize) -> (end: Option<usize>)
    ensures
        end.is_some() == (start < total),
        end.is_some() ==> start < end.unwrap() <= total,
        end.is_some() ==> end.unwrap() <= start + 256,
        end.is_some() ==> end.unwrap() == total || end.unwrap() == start + 256,
        end.is_some() ==> 24 + (end.unwrap() - start) * 15 <= 4096,
{
    if start >= total { None }
    else if total - start > SEGMENT { Some(start + SEGMENT) }
    else { Some(total) }
}

pub fn segment_file(start: usize, total: usize) -> (ok: bool)
    ensures ok == (start < total && start % 256 == 0),
{
    start < total && start % SEGMENT == 0
}

pub fn covered(total: u64, cases: u64, nodes: u64, obligations: u64,
    guarded: bool, active: u64, fallback: u64, routed: Option<u64>) -> (yes: bool)
    ensures yes == (total == 5000 && cases == total && if routed.is_some() {
        !guarded && nodes == 0 && obligations == routed.unwrap() && active == cases && fallback == 0
    } else {
        nodes > 0 && obligations >= nodes &&
        (!guarded || (active > 0 && fallback > 0 && active + fallback == cases))
    }),
{
    total == 5000 && cases == total && if let Some(required) = routed {
        !guarded && nodes == 0 && obligations == required && active == cases && fallback == 0
    } else {
        nodes > 0 && obligations >= nodes &&
        (!guarded || (active > 0 && fallback > 0 && active < cases && fallback == cases - active))
    }
}

/// Match all 64 pins, including high bits that are zero on every valid input.
pub fn lane(wires: &[u16], first: u16, stride: u16) -> (ok: bool)
    ensures ok == (wires.len() == 64 &&
        forall|i: int| 0 <= i < 64 ==> wires@[i] == first + i * stride),
{
    if wires.len() != 64 { return false; }
    let mut i = 0usize;
    while i < 64
        invariant i <= 64, wires.len() == 64,
            forall|j: int| 0 <= j < i ==> wires@[j] == first + j * stride,
        decreases 64 - i,
    {
        assert(0 <= i * stride <= 63 * 65535) by(nonlinear_arith)
            requires i < 64, stride <= 65535;
        if wires[i] as u32 != first as u32 + i as u32 * stride as u32 { return false; }
        i += 1;
    }
    true
}

/// A pair of inverse maps can still rotate in the wrong direction.
pub fn valid_axes(p: [u64; 3], forward: (bool, [u64; 3]), inverse: (bool, [u64; 3])) -> (ok: bool)
    ensures ok == (p[0] <= 255 && p[1] <= 255 && p[2] <= 255 &&
        forward.0 && forward.1[0] == p[1] && forward.1[1] == p[2] && forward.1[2] == p[0] &&
        inverse.0 && inverse.1[0] == p[2] && inverse.1[1] == p[0] && inverse.1[2] == p[1]),
{
    let [x, y, z] = p;
    let (hit, [a, b, c]) = forward;
    let (back, [d, e, f]) = inverse;
    x <= 255 && y <= 255 && z <= 255 && hit && back &&
        a == y && b == z && c == x && d == z && e == x && f == y
}

/// All three lanes must fit even when only one is selected.
pub fn valid_coordinate(p: [u64; 3], axis: u64, active: bool, value: u64) -> (ok: bool)
    ensures ok == (active && p[0] <= 255 && p[1] <= 255 && p[2] <= 255 &&
        axis <= 2 && value == p[axis as int]),
{
    let [x, y, z] = p;
    active && x <= 255 && y <= 255 && z <= 255 &&
        ((axis == 0 && value == x) || (axis == 1 && value == y) || (axis == 2 && value == z))
}

#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
pub fn check_generated_axes(p: [u64; 3]) -> (ok: bool)
    requires p[0] <= 255, p[1] <= 255, p[2] <= 255,
    ensures ok,
{
    let mut axis = 0u64;
    while axis < 3
        invariant axis <= 3, p[0] <= 255, p[1] <= 255, p[2] <= 255,
        decreases 3 - axis,
    {
        let (active, [value]) = generated::omega_coordinate([p[0], p[1], p[2], axis]);
        assert!(valid_coordinate(p, axis, active, value));
        axis += 1;
    }
    let forward = generated::omega_cycle_axes(p);
    let inverse = generated::omega_uncycle_axes(p);
    let (hit, a) = generated::omega_uncycle_axes(forward.1);
    let (back, b) = generated::omega_cycle_axes(inverse.1);
    valid_axes(p, forward, inverse) && hit && back &&
        a[0] == p[0] && a[1] == p[1] && a[2] == p[2] &&
        b[0] == p[0] && b[1] == p[1] && b[2] == p[2]
}

/// Reflected slots are equidistant from the origin (slot 4).
fn same_or_reflected(v: u64, flip: u64, w: u64) -> (ok: bool)
    ensures ok == (v <= 8 && flip <= 1 && w == if flip == 0 { v as int } else { 8 - v }),
        ok ==> w <= 8,
{
    v <= 8 && w <= 8 && ((flip == 0 && w == v) || (flip == 1 && v + w == 8))
}

/// Undo the output permutation before checking the three input reflections.
pub fn valid_symmetry(p: [u64; 7], active: bool, out: [u64; 3]) -> (ok: bool)
    ensures ok == (active && p[0] <= 8 && p[1] <= 8 && p[2] <= 8 &&
        p[3] <= 1 && p[4] <= 1 && p[5] <= 1 && p[6] <= 5 && {
            let x = if p[3] == 0 { p[0] as int } else { 8 - p[0] };
            let y = if p[4] == 0 { p[1] as int } else { 8 - p[1] };
            let z = if p[5] == 0 { p[2] as int } else { 8 - p[2] };
            (out[0] as int, out[1] as int, out[2] as int) == match p[6] {
                0 => (x,y,z), 1 => (x,z,y), 2 => (y,x,z),
                3 => (y,z,x), 4 => (z,x,y), _ => (z,y,x),
            }
        }),
        ok ==> out[0] <= 8 && out[1] <= 8 && out[2] <= 8,
{
    let [a, b, c] = out;
    let [x, y, z] = match p[6] {
        0 => [a,b,c], 1 => [a,c,b], 2 => [b,a,c],
        3 => [c,a,b], 4 => [b,c,a], 5 => [c,b,a],
        _ => return false,
    };
    active && same_or_reflected(p[0], p[3], x) &&
        same_or_reflected(p[1], p[4], y) && same_or_reflected(p[2], p[5], z)
}

pub open spec fn folded(t: u64) -> int {
    if t <= 4 { t as int } else { 8 - t }
}

fn half_slot(t: u64) -> (v: u64)
    requires t <= 8,
    ensures v == folded(t), v <= 4,
{
    let distance = if t <= 4 { 4 - t } else { t - 4 };
    4 - distance
}

/// A sorted permutation keeps multiplicities, including ties at either end.
pub open spec fn representative(p: [u64; 3], out: [u64; 3]) -> bool {
    let x = folded(p[0]);
    let y = folded(p[1]);
    let z = folded(p[2]);
    let r = (out[0] as int, out[1] as int, out[2] as int);
    out[0] <= out[1] <= out[2] <= 4 &&
        (r == (x,y,z) || r == (x,z,y) || r == (y,x,z) ||
         r == (y,z,x) || r == (z,x,y) || r == (z,y,x))
}

/// The two extremes and the sum determine the middle slot independently.
pub fn valid_chamber(p: [u64; 3], active: bool, out: [u64; 3]) -> (ok: bool)
    ensures ok == (active && p[0] <= 8 && p[1] <= 8 && p[2] <= 8 && representative(p, out)),
{
    if !active || p[0] > 8 || p[1] > 8 || p[2] > 8 { return false; }
    let [a,b,c] = out;
    let (x,y,z) = (half_slot(p[0]), half_slot(p[1]), half_slot(p[2]));
    a <= b && b <= c && c <= 4 &&
        a == x.min(y).min(z) && c == x.max(y).max(z) && a + b + c == x + y + z
}

#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
fn check_generated_chamber(p: [u64; 3]) -> (out: [u64; 3])
    requires p[0] <= 8, p[1] <= 8, p[2] <= 8,
    ensures representative(p, out),
{
    let (active, out) = generated::omega_chamber(p);
    assert!(valid_chamber(p, active, out));
    out
}

proof fn unique_representative(p: [u64; 3], a: [u64; 3], b: [u64; 3])
    requires representative(p, a), representative(p, b),
    ensures a == b,
{
    assert(a[0] == b[0]);
    assert(a[2] == b[2]);
}

#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
fn check_generated_symmetry(p: [u64; 7], expected: [u64; 3]) -> (ok: bool)
    requires p[0] <= 8, p[1] <= 8, p[2] <= 8,
        p[3] <= 1, p[4] <= 1, p[5] <= 1, p[6] <= 5,
        representative([p[0],p[1],p[2]], expected),
    ensures ok,
{
    let (active, out) = generated::omega_symmetry(p);
    assert!(valid_symmetry(p, active, out));
    let r = check_generated_chamber(out);
    proof {
        assert(representative(out, expected));
        unique_representative(out, r, expected);
    }
    r[0] == expected[0] && r[1] == expected[1] && r[2] == expected[2]
}

/// Check the span by adding it back to the start, including zero-length windows.
pub fn valid_window(p: [u64; 3], active: bool, span: u64) -> (ok: bool)
    ensures ok == (active && p[0] <= p[1] <= p[2] <= 255 && span == p[2] - p[0]),
            ok ==> span <= 255 && p[0] + span == p[2],
{
    let [first, tick, last] = p;
    active && first <= tick && tick <= last && last <= 255 &&
        span <= 255 && first + span == last
}

/// An expired end may precede the start. Only a live window has a span.
pub fn valid_try_window(p: [u64; 3], active: bool, span: u64) -> (ok: bool)
    ensures ok == (p[0] <= p[1] <= 255 && p[2] <= 255 && if p[1] <= p[2] {
        active && span == p[2] - p[0]
    } else {
        !active && span == 0
    }),
{
    if p[1] <= p[2] {
        valid_window(p, active, span)
    } else {
        p[0] <= p[1] && p[1] <= 255 && !active && span == 0
    }
}

/// Check the midpoint and width without subtracting from an expired tick.
pub fn valid_margin(p: [u64; 3], active: bool, bounds: [u64; 2]) -> (ok: bool)
    ensures ok == (5 <= p[0] <= p[1] <= 255 && p[2] <= 250 && if p[1] <= p[2] {
        active && bounds[0] == p[1] - 5 && bounds[1] == p[1] + 5
    } else {
        !active && bounds[0] == 0 && bounds[1] == 0
    }),
    ok ==> bounds[0] <= bounds[1] <= 255,
{
    let [first, tick, last] = p;
    let [lo, hi] = bounds;
    if first < 5 || first > tick || tick > 255 || last > 250 { return false; }
    if tick > last {
        !active && lo == 0 && hi == 0
    } else {
        active && lo <= 245 && lo + 5 == tick && lo + 10 == hi
    }
}

#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
fn check_generated_windows(p: [u64; 3]) -> (ok: bool)
    requires p[0] <= p[1] <= 255, p[2] <= 255,
    ensures ok,
{
    let (active, [span]) = generated::omega_try_window(p);
    if p[1] <= p[2] {
        let (hit, [width]) = generated::omega_window(p);
        assert!(valid_window(p, hit, width));
    }
    if p[0] >= 5 && p[2] <= 250 {
        let (live, bounds) = generated::omega_margin(p);
        assert!(valid_margin(p, live, bounds));
    }
    valid_try_window(p, active, span)
}

/// Every 24-bit value encodes one distinct point of the 8-bit cube.
#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
fn check_cube() -> (count: u64)
    ensures count == 16777216,
{
    let mut i = 0u64;
    while i < 16777216
        invariant i <= 16777216,
        decreases 16777216 - i,
    {
        let p = [i % 256, (i / 256) % 256, i / 65536];
        assert!(check_generated_axes(p));
        if p[0] <= p[1] {
            assert!(check_generated_windows(p));
        }
        i += 1;
    }
    i
}

/// Equality of the fractions alone would also admit the unchanged pair.
pub fn valid_rescale(p: [u64; 2], active: bool, out: [u64; 2]) -> (ok: bool)
    ensures
        ok == (active && p[0] <= 127 && 1 <= p[1] <= 127 &&
            out[0] == 2 * p[0] && out[1] == 2 * p[1]),
        ok ==> out[0] <= 254 && 2 <= out[1] <= 254 && out[0] * p[1] == p[0] * out[1],
{
    let [n, d] = p;
    if !active || n > 127 || d == 0 || d > 127 { return false; }
    proof {
        assert((2 * n) * d == n * (2 * d)) by(nonlinear_arith);
    }
    out[0] == 2 * n && out[1] == 2 * d
}

#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
fn check_generated_rescale(p: [u64; 2]) -> (ok: bool)
    requires p[0] <= 127, 1 <= p[1] <= 127,
    ensures ok,
{
    let (active, out) = generated::omega_rescale(p);
    valid_rescale(p, active, out)
}

#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
fn main() {
    assert!(check_cube() == 16777216);
    let mut k = 0u64;
    while k < 729
        invariant k <= 729,
        decreases 729 - k,
    {
        let p = [k % 9, k / 9 % 9, k / 81];
        let r = check_generated_chamber(p);
        let again = check_generated_chamber(r);
        assert!(again[0] == r[0] && again[1] == r[1] && again[2] == r[2]);
        let mut action = 0u64;
        while action < 48
            invariant action <= 48, p[0] <= 8, p[1] <= 8, p[2] <= 8, representative(p, r),
            decreases 48 - action,
        {
            assert!(check_generated_symmetry([p[0], p[1], p[2],
                action % 2, action / 2 % 2, action / 4 % 2, action / 8], r));
            action += 1;
        }
        k += 1;
    }
    let mut i = 0u64;
    while i < 128 * 127
        invariant i <= 128 * 127,
        decreases 128 * 127 - i,
    {
        assert!(check_generated_rescale([i / 127, i % 127 + 1]));
        i += 1;
    }
}

/// Each order must compute the raw sum, even if both results agree.
pub fn mediant_lane(a: u8, b: u8, ab: u8, ba: u8) -> (yes: bool)
    ensures yes == (ab == a + b && ba == b + a),
{
    ab as u16 == a as u16 + b as u16 && ab == ba
}

/// Both subintervals have the original signed cross difference. Its sign
/// distinguishes strict order, equal values and reversed inputs.
pub fn valid_interval(x: [u64; 5], active: bool, y: [u64; 4]) -> (ok: bool)
    ensures
        ok == (active && x[0] <= 127 && 1 <= x[1] <= 127 && x[2] <= 127 &&
            1 <= x[3] <= 127 && x[4] <= 1 &&
            if x[4] == 0 {
                y[0] == x[0] && y[1] == x[1] &&
                y[2] == x[0] + x[2] && y[3] == x[1] + x[3]
            } else {
                y[0] == x[0] + x[2] && y[1] == x[1] + x[3] &&
                y[2] == x[2] && y[3] == x[3]
            }),
        ok ==> {
            let a = x[0] as int;
            let b = x[1] as int;
            let c = x[2] as int;
            let d = x[3] as int;
            let delta = b*c - a*d;
            &&& y[0] <= 254 && 1 <= y[1] <= 254 && y[2] <= 254 && 1 <= y[3] <= 254
            &&& y[1]*y[2] - y[0]*y[3] == delta
            &&& b*(a+c) - a*(b+d) == delta
            &&& (b+d)*c - (a+c)*d == delta
            &&& (a*d < b*c ==> a*(b+d) < b*(a+c) && (a+c)*d < (b+d)*c)
            &&& (a*d == b*c ==> a*(b+d) == b*(a+c) && (a+c)*d == (b+d)*c)
        },
{
    let [a, b, c, d, side] = x;
    if !active || a > 127 || b == 0 || b > 127 || c > 127 || d == 0 || d > 127 || side > 1 {
        return false;
    }
    proof {
        assert(b*(a+c) - a*(b+d) == b*c - a*d) by(nonlinear_arith);
        assert((b+d)*c - (a+c)*d == b*c - a*d) by(nonlinear_arith);
    }
    if side == 0 {
        y[0] == a && y[1] == b && y[2] == a+c && y[3] == b+d
    } else {
        y[0] == a+c && y[1] == b+d && y[2] == c && y[3] == d
    }
}

/// Check the emitted function against the independent decision for every legal input.
#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
pub fn check_generated_interval(x: [u64; 5]) -> (ok: bool)
    requires x[0] <= 127, 1 <= x[1] <= 127, x[2] <= 127, 1 <= x[3] <= 127, x[4] <= 1,
    ensures ok,
{
    let (active, y) = generated::omega_interval_step(x);
    valid_interval(x, active, y)
}

/// Interpret each little-endian pair as a single unsigned integer.
pub fn valid_gap(x: [u64; 4], active: bool, y: [u64; 2]) -> (ok: bool)
    ensures ok == {
        let reading = x[0] + x[1] * 18446744073709551616int;
        let baseline = x[2] + x[3] * 18446744073709551616int;
        let gap = y[0] + y[1] * 18446744073709551616int;
        active == (reading >= baseline) &&
            gap == if reading >= baseline { reading - baseline } else { 0 }
    },
{
    let radix = 18446744073709551616u128;
    let reading = x[0] as u128 + radix * x[1] as u128;
    let baseline = x[2] as u128 + radix * x[3] as u128;
    let gap = y[0] as u128 + radix * y[1] as u128;
    if reading < baseline {
        !active && gap == 0
    } else {
        active && gap == reading - baseline
    }
}

#[cfg(verus_keep_ghost)]
#[cfg(omega_generated)]
pub fn check_generated_gap(x: [u64; 4]) -> (ok: bool)
    ensures ok,
{
    let (active, y) = generated::omega_clipped_gap(x);
    valid_gap(x, active, y)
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

pub fn exponent_sum(s: [u64; 3]) -> (total: Option<u64>)
    ensures
        total.is_some() == (s[0] + s[1] + s[2] <= 10000),
        total.is_some() ==> total.unwrap() == s[0] + s[1] + s[2],
{
    if valid_start(s) { Some(s[0] + s[1] + s[2]) } else { None }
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

/// Rule index, guard result and all three registers after the attempt.
pub type Observation = (usize, bool, [u64; 3]);

/// The first rule consumes a alone. Each later transfer tries both rules.
/// At the final pair neither rule fires.
pub fn attempt_count(start: [u64; 3]) -> (n: usize)
    ensures n == (if start[0]+start[1]+start[2] <= 10000 {
        start[0]+2*start[1]+2
    } else { 0int }),
{
    if valid_start(start) { (start[0] + 2 * start[1] + 2) as usize } else { 0 }
}

pub open spec fn position(start: [u64;3], i: int, s: [u64;3], k: usize) -> bool {
    &&& 0 <= i < start[0]+2*start[1]+2
    &&& s[0]+s[1]+s[2] == start[0]+start[1]+start[2] <= 10000
    &&& if i < start[0] {
        k == 0 && s[0]+i == start[0] && s[1] == start[1]
    } else {
        s[0] == 0 && k <= 1 && i == start[0]+2*(start[1]-s[1])+k
    }
}

/// A segment can start at any absolute index, including the second halt guard.
pub fn attempt_input(start: [u64;3], i: usize) -> (out: Option<([u64;3], usize)>)
    ensures
        out.is_some() == (start[0]+start[1]+start[2] <= 10000 &&
                           i < start[0]+2*start[1]+2),
        out.is_some() ==> position(start, i as int, out.unwrap().0, out.unwrap().1),
{
    if i >= attempt_count(start) { return None; }
    let [a,b,c] = start;
    let j = i as u64;
    if j < a {
        Some(([a-j,b,c+j], 0))
    } else {
        let pairs = (j-a)/2;
        Some(([0,b-pairs,c+a+pairs], ((j-a)%2) as usize))
    }
}

/// The next position is unique, even at a certificate boundary.
proof fn unique_position(start: [u64;3], i: int, a: [u64;3], p: usize, b: [u64;3], q: usize)
    requires position(start,i,a,p), position(start,i,b,q),
    ensures a == b && p == q,
{
    assert(a@ == b@);
}

pub open spec fn transition(s: [u64;3], row: Observation) -> bool {
    let (rule,hit,after) = row;
    &&& hit == (if rule == 0 { s[0] > 0 } else { s[1] > 0 })
    &&& rule == 1 ==> s[0] == 0
    &&& if hit {
        &&& after[0] + (if rule == 0 { 1int } else { 0int }) == s[0]
        &&& after[1] + (if rule == 1 { 1int } else { 0int }) == s[1]
        &&& after[2] == s[2] + 1
    } else { after@ == s@ }
}

/// One actual guard evaluation. Rule 1 is legal only after rule 0 missed.
#[inline(never)]
pub fn try_rule(s: [u64;3], k: usize) -> (row: Observation)
    requires s[0]+s[1]+s[2] <= 1_000_000_000, k == 0 || (k == 1 && s[0] == 0),
    ensures row.0 == k, transition(s,row),
        row.2[0]+row.2[1]+row.2[2] == s[0]+s[1]+s[2],
{
    if s[k] == 0 { return (k, false, s); }
    if k == 0 { (k, true, [s[0]-1,s[1],s[2]+1]) }
    else { (k, true, [s[0],s[1]-1,s[2]+1]) }
}

/// Independently execute one checkpoint interval. The result counts misses too.
pub fn replay_window(start: [u64;3], hits: u64) -> (out: Option<([u64;3],u64)>)
    ensures
        out.is_some() == (start[0]+start[1]+start[2] <= 1_000_000_000 &&
                          0 < hits <= start[0]+start[1]),
        out.is_some() ==> ({
            let (s,n) = out.unwrap();
            &&& s[0] == (if hits < start[0] { start[0]-hits } else { 0int })
            &&& s[0]+s[1]+hits == start[0]+start[1]
            &&& s[2] == start[2]+hits
            &&& n+start[0] == 2*hits+s[0]
        }),
{
    let [a,b,c] = start;
    if a > 1_000_000_000 || b > 1_000_000_000-a || c > 1_000_000_000-a-b ||
        hits == 0 || hits > a+b { return None; }
    let mut s = start;
    let mut i = 0u64;
    let mut n = 0u64;
    while i < hits
        invariant
            start == [a,b,c], a+b+c <= 1_000_000_000,
            i <= hits <= a+b, hits > 0,
            s[0] == (if i < a { a-i } else { 0int }),
            s[0]+s[1]+i == a+b, s[2] == c+i,
            n+a == 2*i+s[0],
        decreases hits-i,
    {
        let first = try_rule(s,0);
        n += 1;
        if first.1 {
            s = first.2;
        } else {
            let second = try_rule(first.2,1);
            assert(second.1);
            n += 1;
            s = second.2;
        }
        i += 1;
    }
    Some((s,n))
}

/// Both terminal misses must preserve the last successful state.
pub fn halt_guards(s: [u64;3]) -> (out: Option<[Observation;2]>)
    ensures out.is_some() == (s[0] == 0 && s[1] == 0 && s[2] <= 1_000_000_000),
        out.is_some() ==> out.unwrap()[0] == (0usize,false,s) &&
                          out.unwrap()[1] == (1usize,false,s),
{
    if s[0] != 0 || s[1] != 0 || s[2] > 1_000_000_000 { return None; }
    let first = try_rule(s,0);
    let second = try_rule(first.2,1);
    Some([first,second])
}

/// Check one streamed observation. Every accepted nonterminal result is the
/// input at the following absolute index. Only the last guard may halt.
pub fn check_attempt(start: [u64;3], i: usize, row: Observation) -> (ok: bool)
    ensures ok ==> ({
        let (k,hit,after) = row;
        let end = start[0]+2*start[1]+2;
        &&& start[0]+start[1]+start[2] <= 10000
        &&& i < end
        &&& forall |s:[u64;3], r:usize| #[trigger] position(start,i as int,s,r)
            ==> r == k && transition(s,row)
        &&& (i+1 == end) == (!hit && k == 1)
        &&& i+1 < end ==> position(start,i+1,after,if hit { 0usize } else { 1usize })
        &&& i+1 == end ==> after[0] == 0 && after[1] == 0 &&
            after[2] == start[0]+start[1]+start[2]
    }),
{
    let Some((s,rule)) = attempt_input(start,i) else { return false; };
    let (k,hit,observed) = row;
    if k != rule || hit != (s[rule] > 0) { return false; }
    let after = try_rule(s,rule).2;
    if after[0] != observed[0] || after[1] != observed[1] || after[2] != observed[2] {
        return false;
    }
    assert(after@ == observed@);
    assert(transition(s,row));
    assert forall |b:[u64;3], r:usize| #[trigger] position(start,i as int,b,r)
        implies r == k && transition(b,row) by {
        unique_position(start,i as int,s,rule,b,r);
    }
    true
}

/// Each bit of a packed NAND evaluates the same gate on that column alone.
pub proof fn lane_independence(x:u64, y:u64, i:u64)
    requires i < 64,
    ensures (((!(x & y) >> i) & 1) == 1) == !(((x >> i) & 1) == 1 && ((y >> i) & 1) == 1),
{
    assert((((!(x & y) >> i) & 1) == 1) == !(((x >> i) & 1) == 1 && ((y >> i) & 1) == 1)) by(bit_vector)
        requires i < 64;
}

/// Wire zero is reserved. Each NAND may use only earlier wire numbers.
pub fn append_gates(w: &mut Vec<u64>, g: &[(usize,usize)]) -> (ok:bool)
    ensures ok ==> ({
        let n = old(w).len();
        let out = *final(w);
        &&& out.len() == n + g.len()
        &&& forall |i:int| 0 <= i < n ==> #[trigger] out[i] == old(w)[i]
        &&& forall |j:int| 0 <= j < g.len() ==> ({
            let (l,r) = #[trigger] g[j];
            0 < l < n+j && 0 < r < n+j &&
            out[n+j] == !(out[l as int] & out[r as int])
        })
    })
{
    let n = w.len();
    if n > usize::MAX-g.len() {return false;}
    let mut i = 0usize;
    while i < g.len()
        invariant
            n == old(w).len(), i <= g.len(), w.len() == n+i,
            forall |j:int| 0 <= j < n ==> w[j] == old(w)[j],
            forall |j:int| 0 <= j < i ==> ({
                let (l,r) = #[trigger] g[j];
                0 < l < n+j && 0 < r < n+j &&
                w[n+j] == !(w[l as int] & w[r as int])
            }),
        decreases g.len() - i,
    {
        let (l,r) = g[i];
        if l==0 || r==0 || l>=w.len() || r>=w.len() {return false;}
        let bit = !(w[l] & w[r]);
        w.push(bit);
        i += 1;
    }
    true
}

/// Index zero starts at rule 0. A failed rule 1 ends the entire run.
pub open spec fn legal_attempt(start: [u64; 3], rows: Seq<Observation>, i: int) -> bool
    recommends 0 <= i < rows.len(),
{
    let rule = rows[i].0;
    let before = if i == 0 { start } else { rows[i-1].2 };
    &&& rule == (if i == 0 || rows[i-1].1 { 0int } else { 1int })
    &&& i == 0 || rows[i-1].1 || rows[i-1].0 == 0
    &&& transition(before,rows[i])
}

/// Check the decoded observations without trusting a generated reference log.
pub fn ordered_run(start: [u64; 3], rows: &[Observation]) -> (ok: bool)
    ensures ok ==> ({
        let last = rows.len() - 1;
        &&& start[0] + start[1] + start[2] <= 10000
        &&& rows.len() == start[0] + 2 * start[1] + 2
        &&& forall |j:int| 0 <= j < rows.len() ==> #[trigger] legal_attempt(start,rows@,j)
        &&& rows[last].0 == 1 && !rows[last].1
        &&& rows[last].2[0] == 0 && rows[last].2[1] == 0
        &&& rows[last].2[2] == start[0] + start[1] + start[2]
    }),
{
    if rows.len() == 0 || rows.len() != attempt_count(start) {
        return false;
    }
    assert(position(start,0,start,0));
    let mut i = 0usize;
    while i < rows.len()
        invariant
            i <= rows.len(), rows.len() == start[0] + 2 * start[1] + 2,
            position(start,0,start,0),
            i > 0 ==> rows[i-1].1 || rows[i-1].0 == 0,
            i > 0 ==> position(start,i as int,rows[i-1].2,if rows[i-1].1 { 0usize } else { 1usize }),
            forall |j:int| 0 <= j < i ==> #[trigger] legal_attempt(start,rows@,j),
        decreases rows.len() - i,
    {
        if !check_attempt(start,i,rows[i]) { return false; }
        assert(legal_attempt(start,rows@,i as int));
        if i + 1 == rows.len() { return true; }
        i += 1;
    }
    false
}

pub open spec fn checkpoint(first: [u64;4], point: [u64;4]) -> bool {
    &&& point[0] <= first[1] + first[2]
    &&& point[1] == (if point[0] < first[1] { first[1] - point[0] } else { 0int })
    &&& point[0] + point[1] + point[2] == first[1] + first[2]
    &&& point[3] == first[3] + point[0]
}

pub open spec fn checkpoint_at(records: Seq<[u64;4]>, j: int) -> bool
    recommends 0 <= j < records.len(),
{
    checkpoint(records[0],records[j]) && (j == 0 || records[j-1][0] < records[j][0])
}

/// Replay every transition, requiring an ordered checkpoint at halt.
pub fn replay(records: &[[u64; 4]]) -> (ok: bool)
    ensures ok ==> records.len() >= 2 && records[0][0] == 0 &&
        records[records.len()-1][0] == records[0][1] + records[0][2] &&
        records[records.len()-1][1] == 0 && records[records.len()-1][2] == 0 &&
        records[records.len()-1][3] == records[0][1] + records[0][2] + records[0][3] &&
        (forall |j:int| 0 <= j < records.len() ==> #[trigger] checkpoint_at(records@,j)),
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
            1 <= i < records.len(),
            records[i-1][0] <= time,
            s[0] == (if time < records[0][1] { records[0][1] - time } else { 0int }),
            forall |j:int| 0 <= j < i ==> #[trigger] checkpoint_at(records@,j),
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
            assert(checkpoint_at(records@, i as int));
            if i + 1 == records.len() {
                return s[0] == 0 && s[1] == 0;
            }
            i += 1;
        }
    }
}
/// The builder checks each row before writing the two certificate bytes.
pub fn valid_rat_row(i: usize, take: u8, digit: u8) -> (ok: bool)
    ensures ok == (i < 65280 && if i / 255 >= i % 255 + 1 {
        take == 1 && digit + (i % 255 + 1) == i / 255
    } else { take == 0 && digit == i / 255 }),
{
    if i >= 65280 { return false; }
    let x = i / 255;
    let d = i % 255 + 1;
    if x >= d {
        take == 1 && digit as usize + d == x
    } else { take == 0 && digit as usize == x }
}

// The certificate contains two bytes per input, in (dividend, divisor) order.
pub fn valid_table(rows: &[u8]) -> (ok: bool)
    ensures ok ==> rows.len() == 130560 &&
        forall |i: int| 0 <= i < 65280 ==>
            (if i / 255 >= i % 255 + 1 {
                #[trigger] rows[2*i] == 1 && rows[2*i+1] + (i % 255 + 1) == i / 255
            } else { rows[2*i] == 0 && rows[2*i+1] == i / 255 }),
{
    if rows.len() != 130560 { return false; }
    let mut i: usize = 0;
    while i < 65280
        invariant i <= 65280, rows.len() == 130560,
            forall |j: int| 0 <= j < i ==>
                (if j / 255 >= j % 255 + 1 {
                    #[trigger] rows[2*j] == 1 && rows[2*j+1] + (j % 255 + 1) == j / 255
                } else { rows[2*j] == 0 && rows[2*j+1] == j / 255 }),
        decreases 65280-i,
    {
        if !valid_rat_row(i, rows[2*i], rows[2*i+1]) { return false; }
        i += 1;
    }
    true
}

pub fn divide(rows: &[u8], x: u16, d: u16) -> (res: Option<(u16,u16)>)
    ensures res.is_some() ==> 0 < d <= 255 && x <= 255 &&
        res.unwrap().0 * d + res.unwrap().1 == x &&
        res.unwrap().1 < d && res.unwrap().0 <= x,
{
    if x > 255 || d == 0 || d > 255 || rows.len() != 130560 {return None;}
    let mut r = x;
    let mut q: u16 = 0;
    loop
        invariant
            0 < d <= 255, x <= 255, rows.len() == 130560,
            q + r <= x, q * d + r == x,
        decreases r,
    {
        let i = 2 * (255 * (r as usize) + (d as usize) - 1);
        let next = rows[i+1] as u16;
        if r < d {
            if rows[i] != 0 || next != r { return None; }
            return Some((q,r));
        }
        if rows[i] != 1 || next + d != r { return None; }
        assert((q+1)*d == q*d + d) by(nonlinear_arith);
        q += 1;
        r = next;
    }
}

pub fn fits(bits: u8, n: u16, d: u16) -> (ok: bool)
    ensures ok ==> 1 <= bits <= 8 && n <= 255 && 0 < d <= 255,
{
    let bound: u16 = match bits {
        1 => 2, 2 => 4, 3 => 8, 4 => 16, 5 => 32, 6 => 64, 7 => 128, 8 => 256,
        _ => return false,
    };
    n < bound && d > 0 && d < bound
}

/// Simple continued fraction of the unsigned magnitude n/d.
pub fn fraction(rows: &[u8], bits: u8, n: u16, d: u16) -> (out: Option<Vec<u16>>)
    ensures out.is_some() ==> 0 < out.unwrap().len() <= d && 0 < d <= 255 && n <= 255,
{
    if !fits(bits,n,d) { return None; }
    let mut digits = Vec::new();
    let mut a = n;
    let mut b = d;
    while b != 0
        invariant a <= 255, d <= 255, b + digits.len() <= d, n <= 255, 0 < d,
            b == 0 ==> 0 < digits.len(),
        decreases b,
    {
        let (q,r) = divide(rows,a,b)?;
        digits.push(q);
        a = b;
        b = r;
    }
    Some(digits)
}

fn factors(rows: &[u8], x: u16, p: u16) -> (res: Option<i16>)
    ensures res.is_some() ==> 0 <= res.unwrap() <= x && 0 < x <= 255,
{
    if x == 0 || x > 255 || p < 2 || p > 255 {return None;}
    let mut a = x;
    let mut power: i16 = 0;
    loop
        invariant 0 < a <= x <= 255, 0 <= power, power + a <= x,
        decreases a,
    {
        let (q,r) = divide(rows,a,p)?;
        if r != 0 { return Some(power); }
        if q == 0 || q >= a { return None; }
        a = q;
        power += 1;
    }
}

/// v_p(0) is not finite and therefore has no result in this profile.
pub fn valuation(rows: &[u8], bits: u8, n: u16, d: u16, p: u16) -> (res: Option<i16>)
    ensures res.is_some() ==> 0 < n <= 255 && 0 < d <= 255 && 2 <= p <= 255 &&
        -255 <= res.unwrap() <= 255,
{
    if !fits(bits,n,d) || p < 2 || p > 255 { return None; }
    let mut k: u16 = 2;
    while k < p
        invariant 2 <= k <= p, p <= 255,
        decreases p-k,
    {
        if p % k == 0 {return None;}
        k += 1;
    }
    Some(factors(rows,n,p)? - factors(rows,d,p)?)
}

/// Signed axis codes +/-1, +/-2, +/-3 represent unit displacements on
/// a common denominator grid. The sample clock charges X,Y,Z at 3,1,2.
pub fn read_axis(axis: i8) -> (r: Option<(u8, i16)>)
    ensures
        r.is_some() == (-3 <= axis <= 3 && axis != 0),
        r.is_some() ==> r.unwrap().0 == 1 && 1 <= r.unwrap().1 <= 3,
        axis == 1 || axis == -1 ==> r == Some((1u8, 3i16)),
        axis == 2 || axis == -2 ==> r == Some((1u8, 1i16)),
        axis == 3 || axis == -3 ==> r == Some((1u8, 2i16)),
{
    match axis {
        1 | -1 => Some((1,3)),
        2 | -2 => Some((1,1)),
        3 | -3 => Some((1,2)),
        _ => None,
    }
}

/// Native flag and cost pairs in X, Y, Z order.
pub fn valid_clock(rows: &[u8]) -> (ok: bool)
    ensures ok == (rows.len() == 6 && rows[0] == 1 && rows[1] == 3 &&
        rows[2] == 1 && rows[3] == 1 && rows[4] == 1 && rows[5] == 2),
{
    if rows.len() != 6 { return false; }
    let mut i = 0usize;
    while i < 3
        invariant
            rows.len() == 6, i <= 3,
            i > 0 ==> rows[0] == 1 && rows[1] == 3,
            i > 1 ==> rows[2] == 1 && rows[3] == 1,
            i > 2 ==> rows[4] == 1 && rows[5] == 2,
        decreases 3-i,
    {
        let axis = (i + 1) as i8;
        let cost = rows[2*i + 1] as i16;
        let positive = read_axis(axis);
        let negative = read_axis(-axis);
        if rows[2*i] != 1 || positive.is_none() || negative.is_none() ||
            positive.unwrap().1 != cost || negative.unwrap().1 != cost {
            return false;
        }
        i += 1;
    }
    true
}

/// The whole image of the three positive basis vectors specifies an action.
pub fn arc(axes: [i8; 3], denominator: u64) -> (r: Option<(u64,u64)>)
    ensures r.is_some() ==> denominator > 0 && r.unwrap().0 == 3 && r.unwrap().1 == denominator,
{
    let x = read_axis(axes[0]);
    let y = read_axis(axes[1]);
    let z = read_axis(axes[2]);
    if denominator == 0 || x.is_none() || y.is_none() || z.is_none() { return None; }
    let a = x.unwrap();
    let b = y.unwrap();
    let c = z.unwrap();
    if a.1 == b.1 || b.1 == c.1 || a.1 == c.1 { return None; }
    Some((a.0 as u64 + b.0 as u64 + c.0 as u64, denominator))
}

/// A synchronized edge exists only when the readings agree. Include the
/// empty prefix by adjoining 0 to the shifted interval.
pub fn row(left: (u8,i16), right: (u8,i16), prev: (i16,i16)) -> (b: (i16,i16))
    requires 1 <= left.1 <= 3, 1 <= right.1 <= 3, -100 <= prev.0 <= 0 <= prev.1 <= 100,
    ensures
        b.0 <= 0 <= b.1, prev.0 - 2 <= b.0, b.1 <= prev.1 + 2,
        left.0 != right.0 ==> b == (0i16,0i16),
        left.0 == right.0 ==> ({
            let low = left.1 - right.1 + prev.0;
            let high = left.1 - right.1 + prev.1;
            &&& b.0 <= low && (b.0 == low || b.0 == 0)
            &&& b.1 >= high && (b.1 == high || b.1 == 0)
        }),
{
    if left.0 != right.0 { return (0,0); }
    let w = left.1 - right.1;
    let lo = w + prev.0;
    let hi = w + prev.1;
    (if lo < 0 { lo } else { 0 }, if hi > 0 { hi } else { 0 })
}

/// Three reachable nonterminal pairs followed by one terminal pair.
pub fn bounds(other: [i8; 3], horizon: usize) -> (r: Option<[(i16,i16);4]>)
    ensures r.is_some() ==> horizon <= 4 && r.unwrap()[3] == (0i16,0i16),
{
    if horizon > 4 || arc(other,4).is_none() { return None; }
    let mut rows = [(0i16,0i16);4];
    let mut k = 0;
    while k < horizon
        invariant k <= horizon <= 4,
            rows[3] == (0i16,0i16),
            forall |i:int| 0 <= i < 4 ==> -2*k <= #[trigger] rows[i].0 <= 0 <= rows[i].1 <= 2*k,
        decreases horizon-k,
    {
        let mut next = [(0i16,0i16);4];
        let mut i = 0usize;
        while i < 3
            invariant i <= 3, k < horizon <= 4,
                next[3] == (0i16,0i16),
                forall |j:int| 0 <= j < 4 ==> -2*k <= #[trigger] rows[j].0 <= 0 <= rows[j].1 <= 2*k,
                forall |j:int| 0 <= j < i ==> -2*(k+1) <= #[trigger] next[j].0 <= 0 <= next[j].1 <= 2*(k+1),
            decreases 3-i,
        {
            let a = read_axis((i+1) as i8);
            let b = read_axis(other[i]);
            if a.is_none() || b.is_none() { return None; }
            next[i] = row(a.unwrap(),b.unwrap(),rows[i+1]);
            i+=1;
        }
        rows = next;
        k+=1;
    }
    Some(rows)
}


pub fn stable_mirror() -> (r: Option<(u64, i16)>)
    ensures r.is_some() ==> r.unwrap().0 == 3 && r.unwrap().1 == 2,
{
    let mirror = [2i8,1,3];
    let (n,d) = arc(mirror,4)?;
    let a = bounds(mirror,3)?;
    let b = bounds(mirror,4)?;
    if n != 3 || d != 4 || a[0].0 != 0 || a[0].1 != 2 ||
        a[1].0 != -2 || a[1].1 != 0 || a[2].0 != 0 || a[2].1 != 0 {
        return None;
    }
    let mut i = 0usize;
    while i < 4
        invariant i <= 4, forall |j:int| 0 <= j < i ==> #[trigger] a[j] == b[j],
        decreases 4-i,
    {
        if a[i].0 != b[i].0 || a[i].1 != b[i].1 {return None;}
        i+=1;
    }
    Some((n,a[0].1))
}

/// One input lane is one packed 64-bit argument. The byte order is fixed
/// when translating reviewed words, before this equality check.
pub fn bound_witness(bits: u16, expected: &[u8], actual: &[u8]) -> (ok: bool)
    ensures ok == (bits > 0 && bits % 64 == 0 &&
                   expected.len()*8 == bits && expected@ == actual@),
{
    if bits == 0 || bits % 64 != 0 || (bits / 8) as usize != expected.len() ||
        expected.len() != actual.len() {return false;}
    let mut i = 0;
    while i < actual.len()
        invariant i <= actual.len() == expected.len(),
            forall |j:int| 0 <= j < i ==> #[trigger] expected[j] == actual[j],
        decreases actual.len()-i,
    {
        if expected[i] != actual[i] { return false; }
        i += 1;
    }
    assert(expected@ == actual@);
    true
}
}
