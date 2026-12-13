# OmegaMath 科学包

[English](README.md) · [需求](spec/catalog.json) · [开发工具](.chrono-harness/USAGE.md)

[有界加法](packages/mm1_arith/add.omega) 的两个输入各不超过 100。[单条 FRACTRAN 转移](packages/mm2_fractran/transfer.omega) 使用两个素数指数。状态和分母都是 `[1,0]`，分子为 `[0,1]` 时，返回 `(true,[0,1])`。任何分量不足，返回 false 和原状态。

## 本地复核

内核采用零公理。每条公开声明都以预期观测为前提，核对某个见证或轨迹步骤的定义展开。`_sound` 只覆盖该实例。程序的静态检查和差分样本是独立证据，不能推出所有输入下的全称定理。

Linux 环境需安装 Git、支持 Rust 2024 的工具链及 GCC，并能访问 GitHub 和 Cargo。进入仓库根目录执行以下命令。

```sh
cargo run --locked --release -- build
cargo run --locked --release -- verify
cargo run --locked --release -- history theorem_dag.json
```

[Omega.toml](Omega.toml) 锁定开发候选版本，正式冻结由内核维护者决定。采用结果前需独立核对认可的创世文件摘要。

[验收工作流](.github/workflows/supreme_court.yml) 依清单顺序合并源码，执行每个函数 5000 组差分，并编译导出的 `target_universe/cargo_ws/`。干净作业仅接收 `universe.mm0` 和 `universe.mmb`，从固定源码构建内核与官方 C 校验器，对同一文件对执行含见证的内核校验和独立证明校验。

历史检查从已验收的规格读取签名，从二进制证明提取依赖边并展开局部辅助定理。只规范化空白和行注释，禁止历史定理删除和签名修改。新增定理时，最后一条命令会在核对旧签名后写入 `target_universe/theorem_dag.json`。审查新图，更新[跟踪文件](theorem_dag.json)并再次比较。CI 采用事件固定的基线，只有空模板起点允许缺少历史图。产物保留一天。

[后续算术](https://github.com/the-omega-institute/omegammX/issues/2)、[首匹配和轨迹重放](https://github.com/the-omega-institute/omegammX/issues/3)、[几何和有限观测](https://github.com/the-omega-institute/omegammX/issues/4) 分别跟踪。

[Verus](src/decision.rs) 验证差分计数、提交号、签名相等、必需导出和字节边界等判断。[Rust](src/main.rs) 负责格式解析、数据关联、外部命令和输入输出。证明依赖这些观测正确。运行 `cargo test --locked` 检查解析和比较实例。
