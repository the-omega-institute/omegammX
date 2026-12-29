# OmegaMath 科学包

[English](README.md) · [需求](spec/catalog.json) · [开发工具](.chrono-harness/USAGE.md)

[有界加法](packages/mm1_arith/add.omega) 的两个输入各不超过 100。[单条 FRACTRAN 转移](packages/mm2_fractran/transfer.omega) 使用两个素数指数。状态和分母都是 `[1,0]`，分子为 `[0,1]` 时，返回 `(true,[0,1])`。任何分量不足，返回 false 和原状态。

## 有限有理数运算

[mediant](packages/mm1_arith/mediant.omega) 用两组 `Reg[2,8]` 计算中介分数。每组按分子、分母的顺序存放。分子取 0 到 127，分母取 1 到 127。两个分量分别相加，最大和是 254。结果保留原始分量，例如两个 1/1 得到 2/2。生成的 Rust 先检查四个 `u64` 输入字。分母为零或任一分量大于 127 时，输入断言失败，这些值也不在电路接受的范围内。

```rust
use omega_science::omega_mediant;
assert_eq!(omega_mediant([1, 3, 1, 2]), (true, [2, 5]));
assert_eq!(omega_mediant([0, 1, 0, 1]), (true, [0, 2]));
assert_eq!(omega_mediant([127; 4]), (true, [254, 254]));
```

[rescale](packages/mm1_arith/rescale.omega) 把同一对分子和分母 `[n,d]` 传给 `mm1::mediant::mediant` 的两个参数，保留翻倍后的两个分量。例如 1/3 得到 2/6。分子取 0 到 127，分母取 1 到 127。驱动拒绝零分母或任一分量超过 127 的输入。两个输出均能用 8 位表示。

构建时，[Verus](src/decision.rs) 证明生成函数返回 `[2*n,2*d]`，分母为正，且 `out[0] * d == n * out[1]`。构建还会用生成的 Rust 跑完 16,256 个合法输入。只有两个分量仍满足输入界限时，才可以再次倍扩。

```rust
use omega_science::omega_rescale;
assert_eq!(omega_rescale([1, 3]), (true, [2, 6]));
assert_eq!(omega_rescale([0, 1]), (true, [0, 2]));
assert_eq!(omega_rescale([127, 127]), (true, [254, 254]));
```

[interval_step](packages/mm1_arith/interval_step.omega) 沿用同样的两组分数，另加一个方向位。端点有序时，设 `a/b <= c/d`，中介分数为 `m = (a+c)/(b+d)`。方向 0 返回 `[a/b, m]`，方向 1 返回 `[m, c/d]`。逆序输入仍按分量计算，不作区间解释。调用者每次只指定一步，不保证得到最佳逼近。四个原始输出均不超过 127 时才可继续作为输入。方向大于 1 等非法输入会触发生成的 Rust 断言，电路也会将其排除。

```rust
use omega_science::omega_interval_step;
assert_eq!(omega_interval_step([1, 3, 1, 2, 0]), (true, [1, 3, 2, 5]));
assert_eq!(omega_interval_step([1, 3, 1, 2, 1]), (true, [2, 5, 1, 2]));
```

`build` 用 Verus 对每组合法输入证明生成函数符合[独立整数公式](src/decision.rs)。两个相邻行列式 `b*(a+c) - a*(b+d)` 和 `(b+d)*c - (a+c)*d` 均等于 `b*c - a*d`。该值为正时，中介分数严格位于两端之间。该值为零时，三个分数相等。构建还用四组输入逐一核对原生函数的两个方向。独立验证器检查锁定的电路、见证和 LRAT 证书。源码到电路的翻译仍依赖编译器。

[rat_step](packages/mm1_arith/rat_step.omega) 实现一次带条件的减法。构建时使用生成的 Rust 跑完 8 位非负被除数和非零除数的全部 65,280 对组合。`rat_step.bin` 中第 `255*x + d - 1` 行的两个字节记录执行标志和新被除数。独立验证器逐行复核后才使用这张表。

[运算实现](src/decision.rs) 处理 1 至 8 位的非负有理数。除法每次减小余数，连分数每次减小除数，素数整除每次减小正整数。12/8 的连分数是 [1, 2]，2 进赋值为 -1。零没有有限赋值，合数底数会被拒绝。穷举表覆盖这个有限输入域，MM0 证书只核验编译器记录的具体转换。

## Chrono Harness

本次 [Chrono Harness 升级](https://github.com/the-omega-institute/omegamm0/issues/23) 仅涉及三个仓库。本仓 `omegammX` 提供科学包，[omegalang](https://github.com/the-omega-institute/omegalang) 编译这些包，[omegamm0](https://github.com/the-omega-institute/omegamm0) 独立核验证书。[工具配置](.chrono-harness/template-answers.yml) 为本地和 CI 检查固定了 Copier 0.2.0 和 Runner 0.1.51。[Omega.toml](Omega.toml) 中的编译器和内核版本保持不变。

## 本地复核

内核采用零公理。每条公开 MM0 声明都以预期观测为前提，核对某个见证或轨迹步骤的定义展开。`_sound` 只覆盖该实例。程序的静态检查和差分样本是独立证据，不能推出所有输入下的全称定理。

每个公开函数还在 `target_universe/finite/` 中生成一份 `.ocirc` 电路、`.witness` 见证和 `.lrat` 证明。L0 求值确认至少有一个输入满足前提，再验证该电路的前提与违规输出无法同时成立。结论覆盖电路编码的全部有限输入。源码翻译和机器码与电路的一致性仍需结合审查、Verus 和差分测试判断。

[finite.toml](finite.toml) 按函数固定整个包文件和电路的 SHA-256 摘要，并按声明顺序展开寄存器中的输入。每个输入字占八个小端字节。隔离作业从基线提交取历史清单，禁止修改或删除已有记录。首次迁移时核对清单整体摘要。此后新增函数要用独立源文件，核对前提、违规输出和见证后再追加记录。同一电路允许换用另一份有效的 LRAT 推导。独立作业通过 `omegamm0-cli finite` 验证全部有限电路证书，无需安装 omegalang 或求解器。

每条记录也固定已验收归档中的公开接线。摘要覆盖依次包含 `input_bits`、`active`、`result` 和 `fallback` 的紧凑 JSON，保留各槽和位的原顺序。生产和隔离验证都对照 `report.json` 核对每个函数。交换成功和回退的接线可能通过电路与证书本身的检查，因此独立作业也接收并核对输出报告。

对 `rescale`，隔离作业还会核对 `finite.toml` 固定的原电路和替换证据。`finite/rescale.outputs.json` 保存编译报告中简化前后的线号。`omegamm0-cli substitute` 核验共用的 `xor-self` 规则、两张电路图和 OS01 替换表。科研仓再按表逐位核对分支标志、结果和回退输出。结论从已审阅的原图及输出开始，源码到原图的翻译仍依赖编译器。

Linux 环境需安装 Git、支持 Rust 2024 的工具链、GCC、curl、tar、sha256sum、unzip，并能访问 GitHub 和 Cargo。若 PATH 缺少 Bitwuzla，编译器自举脚本可在支持的平台上自行下载。进入仓库根目录执行以下命令。

```sh
sh .chrono-harness/ci/bootstrap.sh
cargo run --locked --release -- build
cargo run --locked --release -- verify finite.toml
cargo run --locked --release -- history theorem_dag.json
```

若要一起生成四包和长短轨迹，将上述构建命令换成 `cargo run --locked --release -- build-all`。CI 在原有的 30 分钟构建预算内使用这一进程。单独运行 `build` 生成四包和短轨迹，单独运行 `checkpoints` 生成十亿步轨迹。

每次构建都在新检出的固定编译器版本根目录执行一次 `sh verify.sh --bootstrap ABSOLUTE_DEST`。脚本比较两轮重建的编译器 B 与 C，一致后才把 C 交付到私有临时目录下的新路径。可将日志中 C 的 SHA-256 与每次执行前核对的摘要逐一比较。联合构建依次用它编译四包、交换中介数输入的探针、短轨迹和长轨迹。自举失败、缺少可执行文件或摘要变化都会中止构建。进程结束后释放临时文件，独立复验不运行编译器。

本地复现使用当前检出的清单。验收新改动时，将已验收的旧清单路径传给 `verify`。[Omega.toml](Omega.toml) 锁定编译器和 v1.0.0 内核。采用结果前需独立核对认可的创世文件摘要。

[验收工作流](.github/workflows/supreme_court.yml) 依清单顺序合并源码，执行每个函数 5000 组差分，并编译导出的 `target_universe/cargo_ws/`。干净作业接收规格、证书、各函数的电路文件、轨迹记录、`axis_cost.bin` 和 `rat_step.bin`，从固定源码构建内核与官方 C 校验器，分别验证全库和每一段轨迹。

构建阶段对生成的 Rust 库执行 Verus 契约验证。命令行和外部 Rust 程序可以调用同一份库。将 `target_universe/cargo_ws/` 添加为名为 `omega_science` 的路径依赖后，即可在满足 `src/lib.rs` 前置条件时调用算子。

```rust
use omega_science::omega_rat_step;
assert_eq!(omega_rat_step([12, 8]), (true, [4]));
```

独立复验仅处理数据，不执行提交的库文件。

历史检查从已验收的规格读取签名，从二进制证明提取依赖边并展开局部辅助定理。只规范化空白和行注释，禁止历史定理删除和签名修改。新增定理时，最后一条命令会在核对旧签名后写入 `target_universe/theorem_dag.json`。审查新图，更新[跟踪文件](theorem_dag.json)并再次比较。CI 采用事件固定的基线，只有空模板起点允许缺少历史图。产物保留一天。

独立的[重放流程](src/trace.rs)从清单读取 `[时刻, e2, e3, e5]` 检查点。按顺序尝试 5/2、5/3。从 `[4,6,0]` 出发，前四步选第一条，后六步先验证第一条失败再选第二条。到 `[0,0,10]` 后两条均失败。18 次尝试生成 207 条带前提的定义转换。

[指数汇总](packages/mm2_fractran/exponent_total.omega) 用 `fold` 累加八槽指数。有限证书覆盖每槽 0 到 65,535 的求和。构建时给起点和每次命中的原生状态补五个零槽，调用生成库，逐行比对独立计算的三槽之和与起点总量。规则 5/2、5/3 都将一个单位从前两槽之一转到第三槽，因此从 `[4,6,0]` 出发的 11 个状态总量均为 10。未命中的尝试不产生新状态。其他程序可以改变指数总量，例如 5/4 消耗两个单位并增加一个。

构建阶段还从起点启动生成的 Rust 程序，每次直接用返回的状态作下一次输入。命中后从首条重新开始，失败则尝试下一条，两条均失败时停机。每次返回按 `[规则下标, 是否命中, [e2, e3, e5]]` 记录在 `native_trace.json` 中。第五次为 `[0, false, [0, 6, 4]]`，第六次为 `[1, true, [0, 5, 5]]`。原生记录和电路输出各自从起点接受核验。每次命中都必须按对应分数更新三个寄存器，失败则保持原状态。只有两条规则连续失败才可结束。从 `[a,b,c]` 出发共有 `a + 2b + 2` 次尝试，其中最后两次确认停机。进程、传输和 JSON 解析仍属于外部接口。

编译器用 `--finite --replay` 编译一次三槽函数。解释器、电路和生成的 Rust 除了比对 5,000 组采样，还要比对每次尝试。覆盖报告在 `target_universe/discovery_trace.json`。每 256 次尝试一段，`discovery_trace/` 目录下按该段首次尝试的全局编号命名，第一段为 `0.mm0`、`0.mm1`、`0.mmb`，第二段从 256 开始。每次尝试最多 15 条转换，加上初始 24 条声明，一段最多使用内核 4,096 个名额中的 3,864 个。

独立任务逐个核对文件名，检查总数并打开所有必需文件，缺少或多出一项就拒绝。逐段重建含全局编号的 MM0 声明和 MM1 操作数，核对策略摘要，再由 Rust 和 C 分别验算。Verus 检查段长、每个检查点的时刻和三个寄存器、尝试顺序、状态和停机条件。指数总和上限为 10,000。文件编码和读写仍由 Rust 负责。

验证器每次读取一条原生记录。从 `[a,b,c]` 起步，尝试编号 `i` 从零开始。前 `a` 次试规则 0，之后试规则 `(i - a) % 2`。例如从 `[1,127,0]` 起步，第一段在编号 255 处尝试规则 0 失败。第二段的首条记录必须在状态 `[0,0,128]` 上尝试规则 1。重置为规则 0 会重复上一次失败，验证器会拒绝。

构建时每核对一条原生回复，就将它写入 JSON 数组。起点和每次命中的状态经核对指数总和后写入驱动的临时输入文件。构建程序随后为每个状态核对一条驱动回复，再逐行检查并写入算术表。两个驱动均须成功退出，每行回复上限为 128 字节。临时输入文件、归档记录和证书仍随运行规模增长。

另有 `discovery_trace.ocirc`、`.witness`、`.lrat`。所有尝试共用一份三槽电路。隔离端核对 `Omega.toml` 中的电路摘要和按 `active`、`result`、`fallback` 顺序紧凑序列化的 JSON 输出线摘要。L0 验证证明和首个输入。隔离端从初态开始逐门求值，用输出决定下一次输入，再与独立重建的输入比较，最后检查两次停机失败。Verus 验证与非门求值、引用顺序和解码后的每次状态转移。摘要选定、文件解码和线路到寄存器的映射仍需审查。

## 十亿次转移

长轨迹与四包构建共用构建环境。在仓库根目录运行以下命令，失败时返回非零退出码。

```sh
cargo run --locked --release -- checkpoints
cargo run --locked --release -- verify-checkpoints
```

生成端用锁定的编译器编译 `transfer3.omega`，用 Verus 核对生成的 Rust 模块。每次尝试实际调用一次该函数，按回复决定下一次输入。从 [400000003,599999997,0] 起步，先试 5/2，失败才试 5/3。第 400000000 次命中后第一槽还剩 3，接下来一万次命中需要 19997 次尝试。末尾两次失败都保持 [0,0,1000000000]。

独立复验需要 `target/checkpoints/` 下六个文件。`checkpoints.bin` 依次保存 100001 条 [时间,e2,e3,e5]，从零到十亿，每一万次命中记录一次。随后两条 [规则下标,命中标记,e2,e3,e5] 记录停机失败，最后一项记录尝试总数。所有字段均为小端 u64。缺失、篡改或多余字节均被拒绝。其余文件为 `transfer3.omega`、`transfer3.ocirc`、`transfer3.witness`、`transfer3.lrat` 和保存 active、result、fallback 线号的 `outputs.json`。

复验端构建锁定的 L0 校验器，无需 omegalang 或求解器。先核对源码、锁定的摘要和九个输入字，验算单步电路的一份 LRAT 证书，再从固定初态按优先级逐次重放并比对检查点和停机记录。另一路将最多 64 个输入放在一个字中，对每个输入求值全部 NAND 门。五组依次为首条命中 400000003 次、次条命中前首条失败 599999997 次、次条命中 599999997 次和最后两条各失败一次。每个有效位都要满足输入条件、违例位为零，命中位与全部输出位均须相符。

Verus 覆盖有序转移、区间计数和总量守恒、停机守卫、门引用和各位独立性。源码生成、编译器、文件读写、摘要计算、位打包、分组覆盖和线程调度仍在这些证明之外。检查点无法证明生成端曾运行某个特定程序。长轨迹不逐次出具 MMB 或 LRAT。原 `build` 与 `verify` 保留 10000 上限和分段证明。

[#91](https://github.com/the-omega-institute/omegammX/issues/91) 本地 release 两次实测的六个文件逐字节一致，未压缩共 3269024 字节。下表分别记录各阶段用时。电路核对使用 12 个线程，对 1599999999 次尝试各求值 9162 个门。

| 运行 | 原生含写盘（秒） | 顺序重放（秒） | 电路核对（秒） |
| --- | ---: | ---: | ---: |
| 首轮 | 10.706 | 6.375 | 27.169 |
| 定稿 | 22.210 | 9.268 | 50.816 |

## 几何与有限观测

[三轴循环](packages/mm3_octarcon/cycle_axes.omega) 接收三个 8 位坐标，按第 2、3、1 槽的顺序返回 `[y,z,x]`。分别输入正基向量 X、Y、Z 时，输出依次为 Z、X、Y。按基向量像编码即为[已有 48 个带符号置换](tests/court.rs)中的 `[3,1,2]`。

[逆旋转](packages/mm3_octarcon/uncycle_axes.omega) 连续调用两次 `mm3::octarcon::cycle_axes`，契约直接规定输出为 `[z,x,y]`。独立模块保留了原文件摘要和原有驱动编号。正向编号为 11，逆向为 17。构建逐一核对两个函数各自的 192 个输出引脚和内联前提数，正向为零条，逆向为三条。每份有限证书覆盖一个函数。新增的六条 MM0 转换核对具体见证 `[1,2,3]` 的界限。

[Verus](src/decision.rs) 对照两套坐标公式检查生成函数，证明两种复合顺序都恢复输入。构建还会原生遍历全部 256³ 个点并执行同一检查。任一坐标超过 255 时，电路会过滤输入，原生驱动会触发断言。这些检查只覆盖该旋转及其逆旋转。

```rust
use omega_science::{omega_cycle_axes, omega_uncycle_axes};
assert_eq!(omega_cycle_axes([1, 2, 3]), (true, [2, 3, 1]));
assert_eq!(omega_cycle_axes([1, 0, 0]), (true, [0, 0, 1]));
assert_eq!(omega_uncycle_axes([1, 2, 3]), (true, [3, 1, 2]));
assert_eq!(omega_uncycle_axes([2, 3, 1]), (true, [1, 2, 3]));
assert_eq!(omega_cycle_axes([3, 1, 2]), (true, [1, 2, 3]));
```

[coordinate](packages/mm3_octarcon/coordinate.omega) 用 `p[axis]` 读取八位三轴点的一个分量。驱动的 22 号函数按 `[x, y, z, axis]` 接收输入，轴号 0、1、2 依次选取 X、Y、Z。轴号超过 2 或任一坐标超过 255 时，驱动拒绝输入，即使越界的是未选中的坐标。

```rust
use omega_science::omega_coordinate;
assert_eq!(omega_coordinate([3, 5, 8, 0]), (true, [3]));
assert_eq!(omega_coordinate([3, 5, 8, 1]), (true, [5]));
assert_eq!(omega_coordinate([3, 5, 8, 2]), (true, [8]));
```

构建复用上述 256³ 个点的遍历，在每一点调用生成函数读取三个轴。[Verus 公式](src/decision.rs)逐一核对返回标志和对应的 X、Y、Z 分量。

[三轴对称变换](packages/mm3_octarcon/symmetry.omega) 作用于步长 1/4 的 729 个格点。每个槽 `v` 取 0 至 8，表示 `(v - 4)/4`。驱动 23 号函数按 `[x, y, z, fx, fy, fz, order]` 接收输入。反射位为 1 时，将对应的**输入轴**槽值替换为 `8 - v`，为 0 时保持原值。再按编号 0 至 5 分别以 `xyz`、`xzy`、`yxz`、`yzx`、`zxy`、`zyx` 的顺序取出反射后的分量。坐标、反射位或编号越界时驱动拒绝输入。

```rust
use omega_science::omega_symmetry;
// 反射 X、Z 得到 [5, 5, 0]，再按 Y、Z、X 取值。
assert_eq!(omega_symmetry([3, 5, 8, 1, 0, 1, 3]), (true, [5, 0, 5]));
```

构建核对锁定电路的 448 个输入位、编号为 2 的命中线、空回退线表和三组 64 位输出线。三组输出的起始线号分别为 8824、9144、9464，相邻位的线号相差 5。

有限证书覆盖单次变换。构建用生成库遍历全部 34,992 组格点与动作，[Verus 公式](src/decision.rs)先还原排列，再核对每对反射前后的槽值之和为 8。[Rust 测试](tests/court.rs)用带符号的基向量像对照同一公式，在每个点上验证全部 2,304 个复合，核对每个动作的双侧逆，以及每对邻点变换后仍恰好相距一步（1/4）。

驱动 24 号函数 [chamber](packages/mm3_octarcon/chamber.omega) 给出格点所在轨道的代表点。它把各槽 `t` 换成 `min(t, 8 - t)`，再按升序排列，保留重复值。任一槽超过 8 时驱动拒绝输入。每个输入格点通过反射和排列都可到达其代表点。同一轨道上的所有点都得到相同的代表，因此 `0..=4` 内的 35 个非降三元组恰好区分 35 条轨道。

```rust
use omega_science::omega_chamber;
assert_eq!(omega_chamber([3, 5, 8]), (true, [0, 3, 3]));
```

契约逐槽指定输出，函数体用三次比较成对交换。构建核对锁定电路的 192 个输入位、编号为 2 的命中线和空回退线表。三组 64 位输出线分别从 6025、6345、5195 开始，组内相邻位的线号相差 5。[Verus 公式](src/decision.rs) 独立计算 `4 - abs(t - 4)`，核对顺序、最小值、最大值和总和。构建在全部 729 个格点、各自的代表点和 34,992 个对称像上运行生成函数，核对每组结果都等于对应的代表点。

[格点平移](packages/mm3_octarcon/translation.omega) 用多个 64 位字表示一个坐标，最低有效字在前。先给出起点的所有字，再给出位移的所有字。见证中每个字占八个小端字节。`Nat` 内的进位和借位会跨字传递，`Reg` 各槽仍然独立。

`translate` 将两个小于 2^127 的自然数相加，结果最大为 2^128 − 2。`retreat` 要求起点至少为 2^192，位移小于 2^192，所以后移后的坐标始终为正。即使某些其他输入对也能算出有效结果，接口只接受上述范围。

```rust
use omega_science::{omega_translate, omega_retreat};
let m = u64::MAX;
assert_eq!(omega_translate([m, 0, 1, 0]), (true, [0, 1]));
assert_eq!(omega_retreat([0, 0, 0, 1, 1, 0, 0, 0]), (true, [m, m, m, 0]));
```

[格点反射](packages/mm3_octarcon/reflect.omega) 将闭区间 `[0, span]` 上的格点 `x` 映到 `span - x`。两个实例共用源文件和见证 `[3, 10]`，各有独立的有限电路证书和 Rust 函数。8 位跨度最大为 255，16 位最大为 65,535。Rust 对两个输入字执行位宽检查并要求 `x <= span`。

```rust
use omega_science::{omega_reflect_b8, omega_reflect_b16};
assert_eq!(omega_reflect_b8([3, 10]), (true, [7]));
assert_eq!(omega_reflect_b8([7, 10]), (true, [3]));
assert_eq!(omega_reflect_b16([3, 256]), (true, [253]));
```

电路核验单次反射。用原生库检查两次反射时，保持跨度不变，将前一次的输出坐标作为下一次的输入坐标。反射应交换端点，跨度为零时唯一的格点保持不变。

有理格点分母取 4，±1、±2、±3 表示三个轴的六个单位方向。[三段单位路径](packages/mm3_octarcon/arc.omega) 的图距离长度为 3/4。镜像沿用 OmegaMath 的 [swapXY](https://github.com/the-omega-institute/omegamath/blob/2fa25f5ccbfbe3297bab86362421975c0f83e365/src/OmegaMath/Geometry/OctantEdgeSum.lean)。

有限观测采用 [archiveSynchronizedEdge、row 和 paths](https://github.com/the-omega-institute/omegamath/blob/2fa25f5ccbfbe3297bab86362421975c0f83e365/src/OmegaMath/Computability/ArchiveClockSignedTables.lean) 的一个实例。样例将 X、Y、Z 轴成本分别取为 3、1、2，单位边读数相同才允许同步。XYZ 和 YXZ 的[成本差](packages/mm4_observer/clock.omega)为 +2、-2、0。计入每个顶点的空路径后，视域 3 的四行区间为 [0,2]、[-2,0]、[0,0]、[0,0]，视域 4 再次计算保持不变。历史验收将十四条具体运算转换与样例绑定，枚举、行递推和条件转换各自提供不同证据。

[Verus](src/decision.rs) 验证差分计数、提交号、签名相等、必需导出和字节边界等判断。[Rust](src/main.rs) 负责格式解析、数据关联、外部命令和输入输出。证明依赖这些观测正确。运行 `cargo test --locked` 检查解析和比较实例。

[axis_cost](packages/mm4_observer/clock.omega) 用无符号条件选择计算轴成本。构建时执行生成的 Rust 库，输入依次为 1、2、3。隔离作业读取 `axis_cost.bin` 的三组执行标记和成本，分别与各轴正负两个方向的读数比较。该函数的六条 MM0 转换只覆盖输入 2、输出 1 的实例。

[window](packages/mm4_observer/window.omega) 按 `[first,tick,last]` 接收三个 8 位无符号时刻。仅凭 `first <= tick` 和 `tick <= last` 就能推出 `last - first` 不会下溢。中间时刻可以等于任一端点。时刻超过 255 或次序错误会触发驱动断言，也会被电路过滤。

[Verus](src/decision.rs) 独立核对生成函数的减法，证明起点加上返回的跨度恰好等于终点。构建遍历三个 8 位坐标时，会对全部 2,829,056 个有序三元组执行这项检查。

```rust
use omega_science::omega_window;
assert_eq!(omega_window([3, 5, 8]), (true, [5]));
assert_eq!(omega_window([7, 7, 7]), (true, [0]));
assert_eq!(omega_window([0, 255, 255]), (true, [255]));
```

[try_window](packages/mm4_observer/try_window.omega) 接收相同的三个 8 位时刻，只要求 `first <= tick`。驱动拒绝 `first > tick` 或任一时刻超过 255 的输入。`tick <= last` 时调用 `window`。窗口过期时直接返回 `(false, [0])`，即使终点早于起点也不会执行减法。返回的标志能区分过期窗口和跨度为零的有效窗口。

```rust
use omega_science::omega_try_window;
assert_eq!(omega_try_window([3, 5, 8]), (true, [5]));
assert_eq!(omega_try_window([5, 5, 5]), (true, [0]));
assert_eq!(omega_try_window([0, 255, 255]), (true, [255]));
assert_eq!(omega_try_window([3, 5, 4]), (false, [0]));
assert_eq!(omega_try_window([255, 255, 0]), (false, [0]));
```

构建将这五组输入交给驱动的 20 号函数。遍历同一个立方体时，还会用[独立的 Verus 公式](src/decision.rs)逐一核对生成的 Rust 函数，覆盖 2,829,056 个有效窗口和 5,592,320 个过期窗口。

[margin](packages/mm4_observer/margin.omega) 接收三个 8 位时刻 `[first, tick, last]`，要求 `5 <= first <= tick` 且 `last <= 250`。`tick <= last` 时，观测区间以 `tick` 为中心，两边各延伸 5 个单位，端点可达 0 和 255。当前时刻为 251 至 255 时，窗口必然过期，返回 `(false, [0, 0])`。违反输入前提或超出 8 位的读数由驱动拒绝。

```rust
use omega_science::omega_margin;
assert_eq!(omega_margin([5, 7, 10]), (true, [2, 12]));
assert_eq!(omega_margin([5, 5, 5]), (true, [0, 10]));
assert_eq!(omega_margin([5, 250, 250]), (true, [245, 255]));
assert_eq!(omega_margin([5, 251, 250]), (false, [0, 0]));
assert_eq!(omega_margin([255, 255, 0]), (false, [0, 0]));
```

构建将这些样例交给驱动的 21 号函数。在同一次立方体遍历中，[Verus 公式](src/decision.rs)逐一核对 2,511,496 个有效区间的中点和宽度，并检查 5,426,630 组过期输入都返回 false 和两个零。

[clipped_gap](packages/mm4_observer/clipped_gap.omega) 接受任意两个 128 位无符号数，包括零。输入依次为读数低字、读数高字、基准低字、基准高字。读数不小于基准时返回 true 和精确差值，否则返回 false 和常量零。输出也按低字在前排列。

```rust
use omega_science::omega_clipped_gap;
assert_eq!(omega_clipped_gap([1, 0, 2, 0]), (false, [0, 0]));
assert_eq!(omega_clipped_gap([2, 0, 2, 0]), (true, [0, 0]));
assert_eq!(omega_clipped_gap([0, 1, 1, 0]), (true, [u64::MAX, 0]));
```

Verus 对所有输入核对生成 Rust 与[独立整数公式](src/decision.rs)。构建还对九组输入分别核对原生驱动与 OC01 电路的标志和两字结果，覆盖高低字大小关系相反、跨字借位和最大读数。失败分支的 128 位必须全部连接到 OC01 常量零线。独立验证器检查锁定的电路、见证和 LRAT 证书。源码到电路的翻译仍依赖编译器。
