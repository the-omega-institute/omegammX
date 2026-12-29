# OmegaMath science packages

[简体中文](README.zh-CN.md) · [Requirements](spec/catalog.json) · [Contribution tools](.chrono-harness/USAGE.md)

[Bounded addition](packages/mm1_arith/add.omega) adds two integers up to 100. [Fraction transfer](packages/mm2_fractran/transfer.omega) acts on two prime exponents. For example, with state and denominator `[1,0]` and numerator `[0,1]`, it returns `(true,[0,1])`. An insufficient exponent returns false and the unchanged state.

## Finite rational arithmetic

[mediant](packages/mm1_arith/mediant.omega) takes two `Reg[2,8]` pairs
in numerator, denominator order. A numerator can be 0 through 127. A
denominator must be 1 through 127. The operator adds corresponding lanes
and keeps the raw pair, so two copies of 1/1 give 2/2. The largest sum
is 254. The generated Rust checks the bounds on the four `u64` input
words before computing. A zero denominator or a component above 127
fails the input assertion and is outside the circuit's accepted domain.

Swapping the inputs leaves the raw pair unchanged. To exercise the compiler's
handling of operand order, the build keeps the pinned body `return a + b;`
and compiles a temporary copy with `result[i] == b[i] + a[i]` in its contract.
The circuit, witness and output wires must match the published function.
The generated library also runs four pairs in both orders, checking both
lanes against independently computed sums. The circuit check covers the
compiled representation. The native samples check selected inputs, and
the translation of the source contract still depends on the compiler.

```rust
use omega_science::omega_mediant;
assert_eq!(omega_mediant([1, 3, 1, 2]), (true, [2, 5]));
assert_eq!(omega_mediant([0, 1, 0, 1]), (true, [0, 2]));
assert_eq!(omega_mediant([127; 4]), (true, [254, 254]));
```

[rescale](packages/mm1_arith/rescale.omega) takes one such pair `[n, d]`
and calls `mm1::mediant::mediant` with that pair twice. It keeps both
doubled components, so 1/3 becomes 2/6. The numerator ranges from 0 to
127 and the denominator from 1 to 127. The driver rejects a zero
denominator or a component above 127. Both outputs fit in 8 bits.

During `build`, [Verus](src/decision.rs) checks that the generated
function returns `[2*n, 2*d]` with a positive denominator and that
`out[0] * d == n * out[1]`. The build also runs the generated Rust on
all 16,256 legal inputs. Only pairs within the input bounds can be
scaled again.

```rust
use omega_science::omega_rescale;
assert_eq!(omega_rescale([1, 3]), (true, [2, 6]));
assert_eq!(omega_rescale([0, 1]), (true, [0, 2]));
assert_eq!(omega_rescale([127, 127]), (true, [254, 254]));
```

[interval_step](packages/mm1_arith/interval_step.omega) takes the same two
pairs and one direction bit. For ordered endpoints `a/b <= c/d`, let
`m = (a+c)/(b+d)`. Direction 0 returns `[a/b, m]` and 1 returns `[m, c/d]`.
For reversed inputs the same component formulas apply without an interval
interpretation. Each call takes one user-selected step. It makes no claim
of best approximation. Reuse the four raw outputs only while each still
fits the input bound of 127. Invalid inputs, including a direction above 1,
fail the generated Rust assertion and are excluded by the circuit filter.

```rust
use omega_science::omega_interval_step;
assert_eq!(omega_interval_step([1, 3, 1, 2, 0]), (true, [1, 3, 2, 5]));
assert_eq!(omega_interval_step([1, 3, 1, 2, 1]), (true, [2, 5, 1, 2]));
```

During `build`, Verus checks the generated function against the independent
[integer formulas](src/decision.rs) for every legal input. Both adjacent
determinants `b*(a+c) - a*(b+d)` and `(b+d)*c - (a+c)*d` equal `b*c - a*d`.
A positive value puts the mediant strictly inside. Zero means all three
fractions are equal. The build also checks both directions on four native
input pairs. The separate verifier checks the pinned circuit, witness
and LRAT certificate. The circuit reflects the compiler's translation.

[rat_step](packages/mm1_arith/rat_step.omega) implements one guarded subtraction.
The build executes the generated Rust over all 65,280 pairs of an 8-bit
unsigned dividend and a nonzero 8-bit divisor. In `rat_step.bin`, row
`255*x + d - 1` stores two bytes, the execution flag and the new dividend.
The separate verifier checks every row before using this table.

For nonnegative magnitudes with a horizon of 1 through 8 bits, the
[arithmetic routines](src/decision.rs) replay Euclidean division and
prime valuation. Each subtraction decreases the remainder. Each continued
fraction step decreases the divisor. Exact division by a prime decreases
the positive argument. For 12/8 the digits are [1, 2] and the valuation
at 2 is -1. Zero has no finite valuation. Composite bases are rejected.
The table covers this finite domain. The MM0 statements cover the specific
conversions recorded by the compiler.

## Chrono Harness

The [Chrono Harness upgrade](https://github.com/the-omega-institute/omegamm0/issues/23)
covers three repositories. This repository (`omegammX`) supplies the science packages.
[omegalang](https://github.com/the-omega-institute/omegalang) compiles them and
[omegamm0](https://github.com/the-omega-institute/omegamm0) independently verifies
their certificates. The [tool settings](.chrono-harness/template-answers.yml)
pin Copier 0.2.0 and Runner 0.1.51 for local and CI checks. The compiler and
kernel revisions in [Omega.toml](Omega.toml) stay unchanged.

## Reproduce a result

The kernel has zero axioms. Each public MM0 statement is a conditional conversion for a concrete witness or trace step. Its expected observation is a hypothesis. The `_sound` label covers that instance only. The static checks and sampled runs supply separate evidence about the program. They do not establish a theorem for all inputs.

For every public function, the build adds `finite/<name>.ocirc`, `.witness` and `.lrat` under `target_universe`. L0 evaluates the witness to establish that the filter accepts at least one input. It then checks that no bit assignment can satisfy both the filter and the violation output of the pinned NAND circuit. This covers the encoded finite domain. Source translation and the connection to machine code still depend on review, Verus and differential checks.

[finite.toml](finite.toml) binds each package file and circuit by SHA-256 and fixes the witness words in declaration order, flattened across register lanes. Each word occupies eight little-endian bytes. The isolated job compares these pins with the base commit, rejects changed or deleted records and sends all certificate triples to `omegamm0-cli finite` without installing omegalang or a solver. For the initial migration only, CI checks the digest of the entire pin file against the reviewed value. Add a new function in a new source file to preserve the existing byte commitments. Pin its circuit after reviewing its filter, violation output and witness against that source. A different LRAT derivation is allowed for the same circuit.

Each record also pins the public wire map from the accepted archive. Its digest covers compact JSON with `input_bits`, `active`, `result` and `fallback` in that order. Lists retain their lane and bit order. Both production and isolated verification compare every function's map in `report.json` with this pin. A swap of result and fallback wires can survive a check of the circuit and its certificate alone.

For `rescale`, the isolated verifier also checks the original OC01 and the replacement evidence pinned in `finite.toml`. `finite/rescale.outputs.json` carries both sets of wire numbers from the compiler report. `omegamm0-cli substitute` validates the shared `xor-self` rule, the original and final circuits and the OS01 table. The verifier checks the branch flag and every result and fallback bit against the gate images in that table. These checks establish the circuit replacement given the reviewed original graph and outputs. They still rely on the source translation.

Start at the repository root on Linux with Git, a Rust 2024 toolchain, GCC,
curl, tar, sha256sum, unzip and network access to GitHub and Cargo. The
compiler bootstrap can fetch Bitwuzla on supported hosts when it is absent
from PATH. [Omega.toml](Omega.toml) pins the compiler and the v1.0.0 kernel.
Compare the genesis digest against an independently approved copy before
relying on the result.

The build uses the registered Verus toolchain. On a fresh checkout use the same bootstrap as the build job.

```sh
sh .chrono-harness/ci/bootstrap.sh
cargo run --locked --release -- build
cargo run --locked --release -- verify finite.toml
cargo run --locked --release -- history theorem_dag.json
```

For the four packages and both traces together, use
`cargo run --locked --release -- build-all` in place of the build command.
The [workflow](.github/workflows/supreme_court.yml) uses this single process
within the 30-minute build budget. The standalone `build` includes the
short trace. Use `checkpoints` for the billion-step run alone.

Each build runs `sh verify.sh --bootstrap ABSOLUTE_DEST` once at the root
of a fresh checkout of the pinned compiler. The script compares rebuilt
compilers B and C and delivers C to a new path in a private temporary
directory. Check the logged SHA-256 of C against the digest before each
use. In the combined build these uses are the workspace, the swapped
mediant probe, the short trace and the long trace. A failed bootstrap,
missing executable or changed digest stops the build. The executable
expires with the process. The separate verifier never runs it.

Local reproduction uses the checked-out pins. To check a proposed change, pass the previous accepted copy of `finite.toml` to `verify` instead. The [workflow](.github/workflows/supreme_court.yml) separates production and verification.

1. The build reads packages in manifest order, joins them as `workspace.omega` and runs `omegalang build --workspace --emit-module --finite --diff-test=5000`. It verifies the generated library with Verus and links the command-line driver to that library. Differential testing samples the executable behavior.
2. A fresh runner receives the specification, proof, finite triples, output report, replay records, `axis_cost.bin` and `rat_step.bin`. It builds the pinned L0 verifier, checks the genesis digest, and requires a witness for each exported instance. It never invokes the generator.
3. The same runner builds official `mm0-c` directly from its pinned C sources and checks the same two pairs. Both tools must accept.
4. The history check reconstructs signatures from the checked specification and edges from MMB theorem references, following local proof helpers. It rejects deletion or changes of previous signatures, including renamed variables. Only whitespace runs and line comments are normalized. Dependencies may change when a proof is replaced. The checked-in [inventory](theorem_dag.json) must equal the regenerated one.

The checked-rust artifact contains a standalone Cargo crate under `target_universe/cargo_ws/`.
Add the crate as a path dependency named `omega_science` to call the same operators as the driver.
For example, the following invocation checks the subtraction guard and returns the remaining numerator.

```rust
use omega_science::omega_rat_step;
assert_eq!(omega_rat_step([12, 8]), (true, [4]));
```

Keep inputs within the preconditions in `src/lib.rs`. Verus checks the contracts during the build.
The clean job verifies data without building the generator or executing the supplied library.

When adding a theorem, the last command writes `target_universe/theorem_dag.json` after checking the previous signatures. Review the new inventory, update the tracked file and rerun the comparison. CI always reads the previous inventory from the fixed base commit. Only the initial empty template lacks one. CI artifacts expire after one day.

## Ordered trace

[Exponent total](packages/mm2_fractran/exponent_total.omega) uses
`fold` to sum eight exponent slots. Each slot ranges from 0 through
65,535. The finite certificate covers this sum on that domain.

The build sends the initial state and each successful native transition
to the generated library. It appends five zero slots and compares each
result with the independent three-slot sum and with the initial total.
For [5/2, 5/3], a successful step moves one exponent unit from the
first or second slot to the third. Starting at [4,6,0], the total stays
10 at all 11 states. Failed attempts leave the state unchanged. Other
programs can change this total. For example, 5/4 spends two units and
adds one.

The separate [replay](src/trace.rs) reads checkpoints of the form
`[time, e2, e3, e5]` from Omega.toml. The first matching fraction in
`[5/2, 5/3]` fires. Starting at `[4,6,0]`, the first rule wins four times.
Six failed guards precede the second rule's six steps. Both guards fail at
`[0,0,10]`. The 18 attempts produce 207 conditional conversions.

The build also runs the generated Rust executable from the initial exponents.
Each response supplies the next input. A hit restarts at the first rule.
A miss tries the next rule or stops if both have failed. The build records
each response as `[rule_index, hit, [e2, e3, e5]]` in `native_trace.json`.
For example, attempt five returns `[0, false, [0, 6, 4]]`. Attempt six
returns `[1, true, [0, 5, 5]]`. The isolated job checks both the native
and circuit observations directly from the initial registers. Starting at
`[a,b,c]`, the first rule succeeds `a` times. Each of the next `b` successes
requires a failed first guard. Two final misses confirm the halt, giving
`a + 2b + 2` attempts. Verus checks the rule, guard, and three output
registers at every attempt, plus the time and state of every checkpoint.
The process, transport and JSON decoder remain outside this proof.

The build compiles one three-register function with `--finite --replay`.
It compares the interpreter, circuit and Rust on 5,000 samples plus every
attempt. The report is `target_universe/discovery_trace.json`. In the
`discovery_trace/` directory, each group of up to 256 attempts has three
files named after its first zero-based attempt, e.g. `0.mm0`, `0.mm1`,
`0.mmb`, then `256.mm0`, `256.mm1`, `256.mmb`. Each input needs at most
15 conversions. Including the 24 initial declarations, a group uses at
most 3,864 of the kernel's 4,096 slots.

The isolated job checks each directory entry and the number of files,
then opens every required path. For each group it reconstructs
the MM0 declarations and MM1 operands using global attempt numbers,
checks the tactic hash and runs both kernels. The native and circuit
replays continue across group boundaries, even between a miss and the
next attempted fraction. Verus checks the segment bounds, priority,
decrease of `e2 + e3` and final state for exponent sums up to 10,000.
The verifier reads one native record at a time. Given a zero-based index
`i` and initial state `[a,b,c]`, it checks rule 0 for `i < a`, then
rule `(i - a) % 2`. With `[1,127,0]`, the first group ends on a miss
at index 255. The next group must start at index 256 on rule 1 in
`[0,0,128]`. Restarting at rule 0 would repeat the preceding miss.
File encoding and I/O remain outside the proof. The build checks each
native reply before appending it to the JSON array. It queues the initial
state and each hit in a temporary driver input file, checking each sum
against the initial total. It then checks one driver reply per queued
state and writes the arithmetic table row by row. Both drivers must exit
successfully. Replies are limited to 128 bytes per line. The temporary
input and the archived records and certificates still grow with the run.

The same trace now includes `discovery_trace.ocirc`, `.witness` and `.lrat`.
All attempts use one three-register circuit and the first input. The isolated
job checks both SHA-256 values in `Omega.toml`. One covers the circuit, the
other the compact JSON output fields `active`, `result`, `fallback` in that
order. L0 verifies the proof and initial witness. Starting from the checkpoint,
the job evaluates every attempt, taking the next input from its own outputs
and comparing it with the reconstructed inputs. It requires the two failed halt
guards. Both this run and the native run must match the checkpoint replay.
Verus covers NAND evaluation, prior-wire references and each decoded
transition. The pin selection, decoding and wire-to-register mapping remain trusted.

## One billion transfers

The separate long run uses the same build prerequisites as the four packages.
Run from the repository root. Both commands exit nonzero on failure.

```sh
cargo run --locked --release -- checkpoints
cargo run --locked --release -- verify-checkpoints
```

The builder compiles `transfer3.omega` with the pinned compiler, checks
the generated Rust module with Verus and calls it once per attempt.
The next input comes from that reply. Starting at [400000003,599999997,0],
try 5/2 first and 5/3 only after a miss. At time 400000000 three units
remain in the first register. The next 10000 hits take 19997 attempts.
Two final misses leave [0,0,1000000000] unchanged.

Transfer all six files under `target/checkpoints/` to the verifier.
`checkpoints.bin` holds 100001 rows of four little-endian u64 words
[time,e2,e3,e5], from zero through one billion in steps of 10000 hits.
Two [rule,hit,e2,e3,e5] rows record the final misses. One last u64
records the attempt count. Missing, changed or extra bytes fail replay.
The other files are `transfer3.omega`, `transfer3.ocirc`, `transfer3.witness`,
`transfer3.lrat` and `outputs.json` with the active, result and fallback wires.

Verification builds the pinned L0 checker without omegalang or a solver.
It matches the source, checks pinned hashes and the exact nine-word input,
and verifies one LRAT certificate for the step circuit. It replays every
attempt in priority order from the fixed start, comparing checkpoints and
the halt. Separately, it evaluates every NAND on every input, packing up to
64 inputs per word. The five groups contain 400000003 first-rule hits,
599999997 first-rule misses before second-rule hits, 599999997 second-rule
hits and the two final misses. Each live column must pass the input filter,
clear the violation wire and match the guard and all output bits.

Verus covers ordered transitions, interval counts and conservation, both
halt guards, gate references and single-bit independence. Source generation,
the compiler, I/O, hashing, packing, group coverage and scheduling remain
outside these proofs. Checkpoints do not attest which executable ran.
The long run produces no per-attempt MMB or LRAT. The existing `build`
and `verify` commands retain the 10000 limit and segmented proofs.

Two local release runs for [#91](https://github.com/the-omega-institute/omegammX/issues/91)
produced six byte-identical files totaling 3269024 bytes before compression.
Elapsed seconds below cover each phase separately. The circuit phase used
12 workers to evaluate 9162 gates on all 1599999999 attempts.

| Run | Native including writes | Sequential replay | Circuit |
| --- | ---: | ---: | ---: |
| First | 10.706 | 6.375 | 27.169 |
| Final | 22.210 | 9.268 | 50.816 |

## Geometry and finite observations

[Axis cycling](packages/mm3_octarcon/cycle_axes.omega) takes three
8-bit coordinates and returns `[y, z, x]`. It reads lanes 2, 3, 1 in
one-based order. Applying it to the positive basis vectors X, Y, Z gives
Z, X, Y respectively. These images encode the signed permutation
`[3, 1, 2]` among the [48 actions](tests/court.rs).

The [inverse](packages/mm3_octarcon/uncycle_axes.omega) calls
`mm3::octarcon::cycle_axes` twice. Its contract specifies `[z, x, y]`
directly. The separate module keeps the original source digest and
driver numbers intact. The forward call uses number 11 and the inverse
uses 17. For each call the build checks all 192 output wires and the
number of inlined preconditions, zero forward and three inverse.
Each finite certificate covers one function. The six new MM0 conversions
check bounds for the concrete witness `[1, 2, 3]`.

[Verus](src/decision.rs) checks the generated functions against both
coordinate formulas and proves that either composition returns the input.
The build runs that check natively on all 256³ triples. A coordinate above
255 fails the circuit input filter and the native driver's assertion.
These checks cover this rotation and its inverse only.

```rust
use omega_science::{omega_cycle_axes, omega_uncycle_axes};
assert_eq!(omega_cycle_axes([1, 2, 3]), (true, [2, 3, 1]));
assert_eq!(omega_cycle_axes([1, 0, 0]), (true, [0, 0, 1]));
assert_eq!(omega_uncycle_axes([1, 2, 3]), (true, [3, 1, 2]));
assert_eq!(omega_uncycle_axes([2, 3, 1]), (true, [1, 2, 3]));
assert_eq!(omega_cycle_axes([3, 1, 2]), (true, [1, 2, 3]));
```

[coordinate](packages/mm3_octarcon/coordinate.omega) reads one lane of
an 8-bit point with `p[axis]`. Driver function 22 takes `[x, y, z, axis]`.
The zero-based axis numbers 0, 1 and 2 select X, Y and Z respectively.
The driver rejects an axis above 2 or any coordinate above 255, even
when that coordinate is not selected.

```rust
use omega_science::omega_coordinate;
assert_eq!(omega_coordinate([3, 5, 8, 0]), (true, [3]));
assert_eq!(omega_coordinate([3, 5, 8, 1]), (true, [5]));
assert_eq!(omega_coordinate([3, 5, 8, 2]), (true, [8]));
```

During the same 256³ traversal, the build calls the generated function
for all three axes at each point. The [Verus check](src/decision.rs)
compares each flag and value with the corresponding X, Y or Z component.

[Symmetry](packages/mm3_octarcon/symmetry.omega) acts on the 729 points
of the quarter grid. Slot `v` ranges from 0 to 8 and represents
`(v - 4)/4`. Driver function 23 takes `[x, y, z, fx, fy, fz, order]`.
A flip bit of 1 replaces its **input** slot with `8 - v`. A zero leaves it
unchanged. Orders 0 through 5 then read the reflected slots in the order
`xyz`, `xzy`, `yxz`, `yzx`, `zxy`, `zyx`. The driver rejects any other
slot, flip bit or order.

```rust
use omega_science::omega_symmetry;
// Reflect X and Z to get [5, 5, 0], then read Y, Z, X.
assert_eq!(omega_symmetry([3, 5, 8, 1, 0, 1, 3]), (true, [5, 0, 5]));
```

For this pinned circuit the build checks 448 input bits, active wire 2,
no fallback wires and three 64-bit outputs starting at wires 8824, 9144
and 9464, with a stride of 5 between successive bits.

The finite certificate covers one application. The build runs the
generated library on all 34,992 point and action pairs. The
[Verus check](src/decision.rs) undoes the permutation and checks that
each reflected pair sums to 8. The [Rust tests](tests/court.rs) compare
the same check with signed basis images, verify all 2,304 compositions
on every point, find each two-sided inverse and check that every
neighboring pair stays one step (1/4) apart.

[Chamber](packages/mm3_octarcon/chamber.omega), driver 24, maps a point
to its orbit representative. It replaces each slot `t` with `min(t, 8 - t)`
and sorts the three slots in ascending order, keeping ties. The driver
rejects a slot above 8. Each point can reach its representative by
reflections and permutations. Every point in that orbit maps to the
same representative. The 35
sorted triples in `0..=4` therefore distinguish all 35 orbits.

```rust
use omega_science::omega_chamber;
assert_eq!(omega_chamber([3, 5, 8]), (true, [0, 3, 3]));
```

The contract specifies each output separately. The implementation swaps
pairs with three comparisons. For the pinned circuit the build checks 192
input bits, active wire 2, no fallback wires and three 64-bit outputs
starting at 6025, 6345 and 5195, each with stride 5. The [Verus check](src/decision.rs)
computes `4 - abs(t - 4)` and checks order, extremes and sum. The build
runs the generated function on all 729 points, their representatives and
all 34,992 symmetry images, checking that each returns the same representative.

[Lattice translation](packages/mm3_octarcon/translation.omega) uses
multiple 64-bit words for one coordinate. List the least significant
word first and put all words of the starting point before the offset.
Each witness word occupies eight little-endian bytes. In a `Nat`,
carry and borrow propagate between words. The lanes of a `Reg`
remain independent.

`translate` adds two inputs smaller than 2^127. The maximum sum is
2^128 − 2. For `retreat`, the point must be at least 2^192 and the
offset below 2^192. This guarantees that subtraction stays positive.
These bounds describe the accepted inputs even when other pairs
would have a representable result.

```rust
use omega_science::{omega_translate, omega_retreat};
let m = u64::MAX;
assert_eq!(omega_translate([m, 0, 1, 0]), (true, [0, 1]));
assert_eq!(omega_retreat([0, 0, 0, 1, 1, 0, 0, 0]), (true, [m, m, m, 0]));
```

[Lattice reflection](packages/mm3_octarcon/reflect.omega) sends a point
`x` in the closed interval `[0, span]` to `span - x`. The two instances
share a source file and witness `[3, 10]`. Each has its own finite proof
and Rust function. The 8-bit instance accepts spans through 255. The
16-bit instance accepts spans through 65,535. Rust asserts the width
and `x <= span` on the two input words.

```rust
use omega_science::{omega_reflect_b8, omega_reflect_b16};
assert_eq!(omega_reflect_b8([3, 10]), (true, [7]));
assert_eq!(omega_reflect_b8([7, 10]), (true, [3]));
assert_eq!(omega_reflect_b16([3, 256]), (true, [253]));
```

The circuit checks one reflection. To check a round trip in the native
library, pass its result back as the first argument and keep the same
span. The endpoints must swap, including the single point at span zero.

The signed axis codes ±1, ±2 and ±3 denote the six unit directions of the
rational grid with denominator 4. [Three unit edges](packages/mm3_octarcon/arc.omega)
have length 3/4. The mirror uses OmegaMath's [swapXY](https://github.com/the-omega-institute/omegamath/blob/2fa25f5ccbfbe3297bab86362421975c0f83e365/src/OmegaMath/Geometry/OctantEdgeSum.lean).
This example uses the nearest-neighbor graph metric.

The observer implements one finite instance of
[archiveSynchronizedEdge, row and paths](https://github.com/the-omega-institute/omegamath/blob/2fa25f5ccbfbe3297bab86362421975c0f83e365/src/OmegaMath/Computability/ArchiveClockSignedTables.lean).
The example assigns X, Y and Z clock costs 3, 1 and 2. Equal unit readings
admit a transition. XYZ and YXZ give [signed differences](packages/mm4_observer/clock.omega)
+2, -2 and 0. Including the empty path at each vertex, the reachable intervals
at horizon 3 are [0,2], [-2,0], [0,0], [0,0]. Updating every row at horizon
4 gives the same table. The history gate binds fourteen arithmetic conversions
to the three sample computations.

[axis_cost](packages/mm4_observer/clock.omega) uses unsigned selection on
axis magnitudes 1 through 3. The build runs the generated library for each
input. The independent job checks all three flag and cost pairs in
`axis_cost.bin` against both directions of each axis. The six MM0
conversions for this function cover the specific input 2 and result 1.

[window](packages/mm4_observer/window.omega) takes three unsigned 8-bit
times in the order `[first, tick, last]`. The two comparisons
`first <= tick` and `tick <= last` imply that `last - first` cannot
underflow. The middle time may equal either endpoint. A time above 255
or an out-of-order triple fails the driver assertion and the circuit filter.

[Verus](src/decision.rs) checks the generated subtraction by proving
that adding the returned span to the start gives the end. The build
runs this check on all 2,829,056 ordered triples while traversing the
8-bit cube.

```rust
use omega_science::omega_window;
assert_eq!(omega_window([3, 5, 8]), (true, [5]));
assert_eq!(omega_window([7, 7, 7]), (true, [0]));
assert_eq!(omega_window([0, 255, 255]), (true, [255]));
```

[try_window](packages/mm4_observer/try_window.omega) accepts the same
three 8-bit times when `first <= tick`. The driver rejects `first > tick`
or any time above 255. If `tick <= last`, the function calls `window`.
An expired window returns `(false, [0])` without subtracting, even when
`last` precedes `first`. Check the flag to distinguish expiry from a
valid zero span.

```rust
use omega_science::omega_try_window;
assert_eq!(omega_try_window([3, 5, 8]), (true, [5]));
assert_eq!(omega_try_window([5, 5, 5]), (true, [0]));
assert_eq!(omega_try_window([0, 255, 255]), (true, [255]));
assert_eq!(omega_try_window([3, 5, 4]), (false, [0]));
assert_eq!(omega_try_window([255, 255, 0]), (false, [0]));
```

The build sends these five cases to driver function 20. During the same
cube traversal, it checks the generated Rust against the independent
[Verus formula](src/decision.rs) on all 2,829,056 live and 5,592,320
expired triples.

[margin](packages/mm4_observer/margin.omega) takes three 8-bit times
`[first, tick, last]` with `5 <= first <= tick` and `last <= 250`.
When `tick <= last`, the observation interval extends five units on
each side of `tick`. Its endpoints can reach 0 and 255. A tick from
251 through 255 is always expired and returns `(false, [0, 0])`.
The driver rejects inputs outside the stated domain.

```rust
use omega_science::omega_margin;
assert_eq!(omega_margin([5, 7, 10]), (true, [2, 12]));
assert_eq!(omega_margin([5, 5, 5]), (true, [0, 10]));
assert_eq!(omega_margin([5, 250, 250]), (true, [245, 255]));
assert_eq!(omega_margin([5, 251, 250]), (false, [0, 0]));
assert_eq!(omega_margin([255, 255, 0]), (false, [0, 0]));
```

The build sends these examples to driver function 21. In the same cube
traversal, the [Verus check](src/decision.rs) validates all 2,511,496
live intervals by checking their midpoint and width, and requires two
zeros and a false flag on all 5,426,630 expired inputs.

[cap_reading](packages/mm4_observer/cap_reading.omega) returns the smaller
of an unsigned 128-bit reading and an explicit ceiling. Each number uses
two 64-bit words, low word first. For the input `[0, 1, 1, 0]` the
reading is 2^64 and the ceiling is 1. The result is `[1, 0]`.
The comparison uses both words. It leaves the clock costs unchanged.

[spend](packages/mm4_observer/budget.omega) accepts a 128-bit budget
and a positive 128-bit cost. A zero cost is outside the input domain.
An unaffordable observation returns false and keeps the budget.
Spending one unit from `[0, 1]` succeeds with `[18446744073709551615, 0]`.

[clipped_gap](packages/mm4_observer/clipped_gap.omega) accepts every pair
of unsigned 128-bit readings and baselines, including zero. The four input
words are the reading followed by the baseline, low word first in each.
The flag means `reading >= baseline`. The two output words encode the
exact difference on success and the literal zero on failure.

```rust
use omega_science::omega_clipped_gap;
assert_eq!(omega_clipped_gap([1, 0, 2, 0]), (false, [0, 0]));
assert_eq!(omega_clipped_gap([2, 0, 2, 0]), (true, [0, 0]));
assert_eq!(omega_clipped_gap([0, 1, 1, 0]), (true, [u64::MAX, 0]));
```

Verus checks the generated Rust against an [independent integer
formula](src/decision.rs) for all inputs. The build also checks both
the native driver and the OC01 output wires on nine cases, including
opposite word orderings, a borrow and the maximum reading. All 128 fallback
bits must use the OC01 constant-zero wire. The independent
verifier checks the pinned circuit, witness and LRAT certificate. The
translation to that circuit still depends on the compiler.
The single guard compares the complete quantities before subtraction.

[Verus](src/decision.rs) checks the runtime decisions for differential counts, revision pins, signature equality, required exports and byte ranges. [Rust](src/main.rs) handles file formats, joins, external commands and I/O. The proof assumes those observations are correct. Run `cargo test --locked` for concrete parser and comparison examples.
