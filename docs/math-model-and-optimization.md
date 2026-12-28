# DHT 爬虫数学建模、证明核查与工程近似最优方法

简体中文 | [English](./math-model-and-optimization.en.md)

本文系统记录 `dhtrawl-core` BitTorrent DHT 爬虫的**数学建模、理论证明、关键瓶颈的样本路径推导、四层工程近似最优控制方法**，以及与源码实现和真实公网测试数据的精确对照。配套实施进度与分阶段计划见 [roadmap.md](./roadmap.md)，观测字段定义见 [observability-math.md](./observability-math.md)，完整测试记录见 [benchmark.md](./benchmark.md)。

---

## 1. 形式化问题定义与完整 POMDP 的结构审查

### 1.1 目标函数与资源约束

在动态、部分可观测的 Kademlia DHT 网络 $G_t = (V_t, E_t)$（节点 ID 空间 $\{0,1\}^{160}$、hash 空间 $\mathcal{H}=\{0,1\}^{160}$、动态 peer 集合 $P_t$）中，给定有限期限 $T$ 与初始已收录集合 $S_0$，令 $M_{k+1}$ 为第 $k$ 个决策区间内实际完成 SHA-1 校验、通过过滤并交付输出的 `info_hash` 集合：

$$S_{k+1} = S_k \cup M_{k+1}, \qquad R_k = |M_{k+1} \setminus S_k|$$

核心优化目标为固定期限内**期望精确去重（exact unique）增量最大化**（同等 $T$ 下与最大化 `unique_torrents_per_sec` 等价）：

$$\max_{\pi \in \Pi_{\text{obs}}} J_T(\pi) = \mathbb{E}_\pi\!\left[\sum_{k=0}^{K-1} R_k\right] = \mathbb{E}_\pi\bigl[|S_K \setminus S_0|\bigr]$$

受限于硬件与协议合规约束：

- **预算软约束**：$\mathbb{E}_\pi \sum_k c_{j,k} \le B_j$，$j \in \{\text{CPU seconds},\; \text{RX/TX bytes},\; \text{socket-seconds}\}$；
- **硬容量与并发约束**：$0 \le q_k^r \le C_r$，$0 \le \sum_f n_k^{r,f} \le L_r$，$\mathrm{RSS}(t) \le M_{\max}$，$\mathrm{FD}(t) \le F_{\max}$；
- **礼貌限速与 BEP-51 重访约束**：$N_v([t, t+w]) \le \rho_v w + \sigma_v$，$t_{\text{next}}(v) \ge t_{\text{last}}(v) + \ell_v$。

#### 以一天抓到的不同种子数验收

在相同硬件和起始状态下，首要指标是 24 小时内首次交付、校验通过的不同 info_hash 数 U。用实际秒数 T 计算 U/T。CPU、内存、请求数只用于解释差异和检查约束。纯抓取 bench 从空集合开始，无法测出相对已有数据库的新增量，也不能将两轮结果直接相加。

**从日志定位掉速。** 令 Q 为成功的 `get_peers` 数，V 为过滤后仍有 Peer 的响应数，M 为完成的元数据任务数。均取同一段内的累计计数差。分母为正时，中间因子逐项约掉，得到

$$
\frac{U}{T}=\frac{Q}{T}\,\frac{V}{Q}\,\frac{M}{V}\,\frac{U}{M}.
$$

M/V 是流量比。直接宣告、重试和跨窗口完成会改变它。D 为 `metadata_duplicate_skipped`，合计查询与宣告的跳过事件，可重复计同一 Hash。D 与 V−M 口径不同。以下按最接近整点的累计快照分段，边界偏差不超过 32 秒。每行是同一轮长测的一段。

| Phase | 小时 | Q/s | V/Q | M/V | U/M | D | 新增 U | U/s |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 4.3 | 0–4 | 1,803.9 | 32.15% | 0.963 | 17.80% | 336,542 | 1,432,607 | **99.42** |
| 4.3 | 4–8 | 1,076.7 | 21.03% | 0.978 | 15.17% | 122,096 | 483,841 | **33.57** |
| 4.3 | 8–12 | 840.0 | 17.32% | 0.770 | 14.07% | 517,357 | 226,267 | **15.76** |
| 4.3 | 12–16 | 831.7 | 16.80% | 0.645 | 13.37% | 752,052 | 173,645 | **12.05** |
| 4.3 | 16–20 | 980.9 | 18.47% | 0.578 | 12.90% | 1,155,243 | 194,590 | **13.50** |
| 4.3 | 20–24 | 1,076.1 | 18.57% | 0.515 | 12.29% | 1,451,952 | 181,996 | **12.64** |
| 6 | 0–4 | 1,829.1 | 31.60% | 0.962 | 18.09% | 343,561 | 1,451,077 | **100.65** |
| 6 | 4–8 | 1,045.1 | 20.10% | 0.978 | 15.44% | 110,056 | 455,555 | **31.74** |
| 6 | 8–12 | 904.3 | 16.72% | 0.781 | 13.97% | 532,013 | 237,967 | **16.50** |
| 6 | 12–16 | 919.9 | 16.32% | 0.655 | 13.06% | 805,800 | 185,100 | **12.84** |
| 6 | 16–20 | 1,059.2 | 17.45% | 0.583 | 12.26% | 1,177,971 | 190,438 | **13.21** |
| 6 | 20–24 | 1,220.0 | 18.07% | 0.496 | 12.36% | 1,668,056 | 194,527 | **13.53** |

**下降分解。** 比较首末两段，记四个正因子为 x，速率为 R。取对数后各项相加。对任意一个因子，其占总对数下降的份额为

$$
s_i=\frac{\log(x_{i,\mathrm{first}}/x_{i,\mathrm{last}})}{\log(R_{\mathrm{first}}/R_{\mathrm{last}})},\qquad \sum_i s_i=1.
$$

按公式顺序，Phase 4.3 为 25.05%、26.62%、30.37%、17.96%，Phase 6 为 20.18%、27.85%、32.98%、18.99%。两轮最大的单项都是 M/V。合并前三项得到 M/T，两轮约 82% 和 81% 的对数降幅对应完成任务数每秒下降。这是记账恒等式。调整因子分法会改变份额，不能把份额解释为可挽回产量。

**跨轮回放验证。** 从一轮按运行时长分段，用每段总 U 除以总 M 得到系数。对另一轮每小时的实际 M 乘上匹配系数，与实际 U 比较。每小时绝对误差之和除以全日 U 为 WAPE。两轮交换角色再算一次。

| 校准 → 回放 | 全天同一系数 | 每 4 小时一组 | 每小时一组 |
|---|---:|---:|---:|
| 4.3 → 6 | 14.378% | 3.482% | 2.112% |
| 6 → 4.3 | 12.740% | 3.611% | 2.181% |

每小时分组在这两次回放中误差最低。它依赖已知的 M，只能验证时变转化模型。两轮共用同一批数据选模型，需用第三轮独立验证。不能据此预报未知策略的日产量。

**优化决策。** 先按运行小时和来源统计去重命中时该 Hash 已成功、在途、失败或状态未知，并区分新旧 Peer。优先验证减少对已成功 Hash 的重复查询能否增加首次处理的有效 Hash。单独验证失败后出现新 Peer 才额外试一次。保留对照，分别随机安排先后顺序，在同一测试机串行配对，保留 30 分钟回归检查。每对记录 24 小时全局去重数差和实际均速差，以独立运行对为样本。设实验组成功集合为 A，对照组为 B。由集合分拆可知

$$
|A|-|B|=|A\setminus B|-|B\setminus A|.
$$

只有新增超过失去的种子才有净收益。已有汇总日志可计算总数差，无法识别两侧集合差或排除公网波动。单次提升无法证明稳定收益。

[48 个累计快照](./data/yield-24h.json) · `python3 scripts/check-yield.py`

### 1.2 为什么不能直接求解全局 POMDP（对原通用建模的 6 项严谨核查）

在将理想约束 POMDP 落地到 1 vCPU / 512 MiB 工程系统前，需修正通用 POMDP 表述中的 6 处数学与结构问题：

1. **时间尺度混叠（Timescale Conflation）**：
   固定离散步长 $\Delta$（如 60s 观测窗口）上的宏观动作 $a_k$ 无法保证连续时刻 $t$ 的硬路径约束（$\mathrm{RSS}(t)$、$\mathrm{FD}(t)$、令牌桶与逐节点重访间隔）。数学上必须拆解为**分层混合控制（Hierarchical Hybrid Control）**：微秒/事件级执行层保证硬约束与逐包调度，秒/分钟级慢控制层求解影子价格与参数。
2. **关于 CMDP 强对偶性的精确边界**：
   在有限期限 CMDP 中，只要允许**随机化策略** $\pi_k(\cdot \mid \mathcal{F}_k)$，其可行占用测度集合（Occupation Measure Polytope）仍为凸集（Altman, 1999），**离散非凸动作本身并不破坏强对偶**；真正产生对偶间隙的是策略类被限制为非凸启发式参数族，以及逐样本路径硬约束/机会约束破坏信念空间线性性。
3. **聚合近似 CMDP 必须显式包含“耗尽/新颖度状态”**：
   若仅用窗口差分 $\Delta C_{k-d:k}$ 构造聚合状态 $z_k$，而遗漏**累计已见集合规模 $M_k = |D_k|$**（或 Bloom 填充率），则转移核会因物种发现耗尽效应严重非齐次（$\bar{P}_k$ 随 $k$ 漂移），单次运行不可辨识。将 $M_k$ 纳入状态后，动力学转化为近似时间齐次的自主系统。
4. **单次 12h 聚合数据即可用样本路径 Little 定律证明上游瓶颈（无需稳态假设）**：
   见第 2.1 节定理 1，无需逐请求 RTT 即可由守恒恒等式给出 `sample_sem` 超时锁死的严格下界（91.20%–98.8%）。
5. **AIMD 与本系统物理机制失配**：
   AIMD 针对共享链路的倒 U 型拥塞崩溃；而 DHT 爬虫的主要损耗来自**死节点超时占槽（截断更新回报问题）**与**三级流水线级间失配**，应采用**截断更新回报最优超时 + Kanban 需求拉动配平**。
6. **博弈论适用边界**：
   目标节点对单爬虫的固定软件限流与自然 churn 属于外生或动作依赖的随机响应核，在缺乏多方策略最优反应证据时无需引入纳什均衡或随机博弈。

---

## 2. 基于守恒律的瓶颈证明（12h 运行记录 + 源码审计）

结合 12 小时运行记录（$T=43{,}200.0015\text{ s}$、`unique=1,428,699`、均速 `33.07/s`、平均 CPU `19.0%`）与 Phase 3 源码，可严格推导出三条定量命题：

### 命题 1（Frontier 守恒与 35:1 供需失衡）
- $\text{popped\_fresh}(5{,}619{,}151) + \text{popped\_revisit}(189{,}617) = 5{,}808{,}768 = \text{sample\_dispatched\_total}$；
- $\text{enqueued}(5{,}623{,}247) - \text{popped\_fresh}(5{,}619{,}151) = 4{,}096 = C_F$（终止时满队）；
- 候选到达速率 $\lambda_{\text{in}} \approx 4{,}740\text{ /s}$，而排出速率 $\mu_S = 134.5\text{ /s}$（**35:1 超载**）。在 $\lambda_{\text{in}} \gg \mu_S$ 的有限队列中，稳态丢弃率恒为 $1 - \mu_S/\lambda_{\text{in}} \approx 97\%$，与缓冲区大小 $C_F$ 无关；且原始 `tail-drop + LIFO` 会使队列长度长期锁定在 $[4032, 4096]$，队首约 **4,032 个节点长期无法出队**，有效深度退化为单批 64。

### 命题 2（样本路径 Little 定律证明 `sample_sem` 超时锁死）
设 `sample_sem` 上限 $L_S = 200$，超时 $\tau_S = 2.0\text{ s}$。每次 `sample_fail_timeout`（$N_{\text{to}} = 3{,}939{,}771$）释放 permit 前至少占用 1 个槽位 $\tau_S$ 秒。由样本路径时间积分恒等式（边界误差 $\le L_S\tau_S/T < 0.01$，不依赖 M/M/1 或平稳假设）：

$$\bar{I}_S = \frac{1}{T}\int_0^T I_S(t)\,dt \ge \frac{N_{\text{to}}\cdot \tau_S}{T} + \frac{(N_{\text{ok}}+N_{\text{krpc}})\cdot \bar{W}_{\text{resp}}}{T} - \frac{L_S\tau_S}{T}$$

代入实测值：

$$\bar{I}_{S,\text{timeout}} \ge \frac{3{,}939{,}771 \times 2.0}{43{,}200.0015} = \mathbf{182.40\text{ / }200\text{（91.20\%）}}$$

叠加 $43.26\text{ /s}$ 响应请求（RTT $0.15\text{–}0.35\text{ s}$ 占 $6.5\text{–}15.1$ 槽），`sample_sem` 总饱和度为 **94.4%–98.8%**（终止瞬时在途残差 $187/200$ 与之吻合）。同期 `get_peers`（850 workers）利用率仅约 **32.5%**、平均 CPU 仅 **19.0%**、`backpressure_pause` 12h 仅 89 次。

### 命题 3（短跑高新颖度期的下游错配与相关性失败）
在启动前 120s 高新颖度阶段，实测暴露三类下游损耗：
1. `metadata_workers = 850` 每 worker 初始并行 race 4 路 peer，却共享仅 `850` 的 `requester.semaphore`，导致峰值约 **900 个 peer 尝试在内部信号量排队**（`metadata_peer_attempt` 达 `1,751`）；
2. IPv4 与 IPv6 的 `sample_ok` 成功率存在显著差异（12h 实测 `33.81%` vs `21.07%`）；
3. Metadata job 失败率高达 **86.13%**（且重试成功率仅 **3.38%**，约为新鲜 hash 14% 的 1/4），死种上所有 peer 呈强正相关失败。

---

## 3. 四层工程近似最优数学模型与定理证明

通过**时间尺度分解 + 拉格朗日松弛**，将高维约束 POMDP 拆解为 4 个 $O(1)$ 内存与算力开销的在线闭式求解层：

```mermaid
flowchart LR
    subgraph Slow["慢时间尺度（5s – 60s）"]
        L0["Layer 0: 三级流体瓶颈模型<br/>+ Kanban 并发配平"]
        L1["Layer 1: 截断更新回报定理<br/>分族在线求最优 tau_f*"]
    end
    subgraph Fast["快时间尺度（逐包 / 250ms 批）"]
        L2["Layer 2: 32 桶年龄门控 Ring-LIFO<br/>+ 单位槽秒 UCB Bandit + Revisit 门槛"]
        L3["Layer 3: Metadata 交错对冲<br/>+ 贝叶斯最优停止 f_max(q_M)"]
    end

    L0 -->|"L_S 目标并发"| L2
    L1 -->|"tau_v4*, tau_v6*"| L2
    L2 -->|"高性价比节点样本"| L3
    L3 -. "队列水位 / CPU / UDP 护栏" .-> L0
    L3 -. "延迟归因奖励 (verified unique)" .-> L2
```

---

### Layer 0（宏观层）：带物种发现耗尽的三级流体瓶颈模型与 Kanban 控制

#### 1. 三级串联流体上界
系统在时刻 $t$ 的有效稳态精确去重吞吐率受限于三阶段处理能力与主机硬资源中的最小项：

$$
\Theta(t) = \min\!\Big(
\underbrace{\mu_{S,\text{ok}}(L_S,\tau_S)\cdot Y_S \cdot \nu(M_t) \cdot q_G \cdot q_M}_{\text{Stage S：发现与采样供给}},
\;\;
\underbrace{\frac{L_G}{\bar{W}_G(\tau_G)}\cdot \frac{q_G q_M}{r_G}}_{\text{Stage G：get\_peers 能力}},
\;\;
\underbrace{\frac{L_{\text{tcp}}}{\bar{W}_{\text{job}}(K, f_{\max})}\cdot q_M(K, f_{\max})}_{\text{Stage M：Metadata 能力}},
\;\;
\underbrace{\frac{C_{\text{cpu}}^{\max}}{\sum_r \alpha_r c_r^{\text{cpu}}}}_{\text{CPU 约束}},
\;\;
\underbrace{\frac{B_{\text{udp}}^{\max}}{\sum_r \alpha_r}}_{\text{UDP/FD 约束}}
\Big)
$$

其中**物种发现耗尽函数**（Gamma-Poisson 流行度混合 + Churn 稳态新发底噪）满足：

$$\nu(M_t) = \nu_\infty + (1 - \nu_\infty)\left(1 + \frac{M_t}{\kappa}\right)^{-\alpha}$$

#### 2. 最优流体配平与 Kanban 控制律
- **结构配平**：当 Stage M 与 Stage S 解封后，需按各阶段槽位吞吐比对齐工作池规模——`requester.semaphore` 扩容至 `160*scaling`（1,600）以匹配 850 个 `metadata_workers` 的交错对冲并发，共享单 UDP socket 的 `get_peers_workers` 扩容至 `140*scaling`（1,400）以承接上游新 hash 供给。
- **动态 Kanban 控制律**（每 5s 更新 `sample` 并发目标 $L_S \in [L_{\min}, L_{\max}]=[100, 800]$；Phase 4.1 升级为主机内核 UDP 丢包率护栏 $\text{udp\_overloaded} \equiv (\Delta\text{raw\_drop} > 0) \lor (\Delta\text{rcvbuf} \ge 25 \land \frac{\Delta\text{rcvbuf}}{\Delta\text{pkts}} > 0.5\%)$，Phase 4.2b 增加新鲜队列供给门控 $u_F \ge 0.25$ 防止抽干存活池）：

$$
L_S \leftarrow \begin{cases}
\min(L_{\max},\; L_S + \Delta_+) & u_h < 0.15 \land u_m < 0.25 \land u_F \ge 0.25 \land \text{CPU} \le 78\% \land \neg\text{udp\_overloaded} \land I_S \ge 0.50\,L_S \\
\max(L_{\min},\; \lfloor 0.85\,L_S \rfloor) & \text{udp\_overloaded} \lor \text{CPU} > 85\% \lor u_h > 0.55 \lor u_m > 0.65 \\
L_S & \text{死区保持}
\end{cases}
$$

---

### Layer 1（超时层）：截断更新回报定理（Marginal Value Theorem）

对地址族 $f \in \{\text{v4}, \text{v6}\}$，设采样响应时间的**子分布函数**为 $F_f(t) = \Pr(T \le t)$（失活/丢包节点在 $+\infty$ 处具有质量 $1 - p_f$，$p_f = \lim_{t\to\infty} F_f(t)$），密度为 $f_f(t)$。给定超时阈值 $\tau$，单次请求的截断槽占用时间为 $\min(T, \tau)$，期望占用时间为：

$$W_f(\tau) = \mathbb{E}[\min(T, \tau)] = \int_0^\tau \bigl(1 - F_f(t)\bigr)\,dt$$

由更新回报定理（Renewal-Reward Theorem），计入单包 CPU/UDP 固定开销折算的等效槽秒 $c_{\text{overhead}}$（对应拉格朗日资源影子价格），单位槽秒的有效响应率为：

$$\Phi_f(\tau) = \frac{F_f(\tau)}{\int_0^\tau \bigl(1 - F_f(t)\bigr)\,dt + c_{\text{overhead}}}$$

**定理 1（最优采样超时一阶充要条件）**：
对 $\Phi_f(\tau)$ 关于 $\tau$ 求导并令 $\Phi_f'(\tau_f^*) = 0$，得：

$$f_f(\tau_f^*)\!\left(\int_0^{\tau_f^*}(1 - F_f(t))\,dt + c_{\text{overhead}}\right) = F_f(\tau_f^*)\bigl(1 - F_f(\tau_f^*)\bigr)$$

整理为条件风险率（hazard rate）$h_f(\tau) = \frac{f_f(\tau)}{1 - F_f(\tau)}$ 的闭式形式：

$$\boxed{h_f(\tau_f^*) = \Phi_f(\tau_f^*)}$$

**证明与单峰性**：
- 物理意义即 Charnov 边际价值定理：继续等待当前未响应节点在下一瞬间回包的条件概率速率 $h_f(\tau)$，必须不低于放弃该槽并转向新节点的长期平均产出率 $\Phi_f(\tau^*)$；
- 公网存活节点的 RTT 呈对数正态/伽马型单峰分布，与点质量 $1 - p_f$ 在 $+\infty$ 混合后，超过主体 RTT 后 $h_f(t)$ 严格单调递减趋于 $0$，因此 $h_f(\tau) = \Phi_f(\tau)$ 具有**唯一全局极大值** $\tau_f^*$。

**工程离散在线求解**：
直接读取 `LiveObservations::sample_rtt` 的 35 桶对数直方图与 `SAMPLE_RPC` 完成计数，每 15s 离散遍历候选桶 $b_k \in [768\text{ms}, 2500\text{ms}]$：

$$\tau_{f,\text{raw}}^* = \arg\max_{b_k} \frac{\hat{F}_f(b_k)}{\frac{1}{N}\sum_{i\le k} c_i m_i + (1 - \hat{F}_f(b_k)) b_k + c_{\text{overhead}}}, \qquad \tau_f \leftarrow (1-\alpha)\tau_f + \alpha \tau_{f,\text{raw}}^*$$

---

### Layer 2（Frontier 与节点调度层）：年龄门控分层 Ring-LIFO + 背包 Bandit + Revisit 门槛

#### 1. 年龄门控 Drop-Oldest Ring-LIFO（消除栈底饿死且零锁内风暴）
- 满桶时检查队首最老条目年龄：若 `< 5s`，说明整桶新鲜，直接 $O(1)$ 快路径拒绝（避免对每秒上万到达候选做 Bloom/HashSet 哈希导致单核 CPU 飙升）；若 $\ge 5\text{ s}$，淘汰最老队首并入队新候选；
- 入队时仅只读检查 `visited_ips.contains(ip)` 与有界 `queued_ips`，直到 `pop_batch` 真正派发时才执行 `visited_ips.test_and_add(ip)`——被淘汰的候选永不被误烧进 6h Bloom Filter。

#### 2. 32 桶上下文背包 Bandit（Discounted Bang-per-Buck UCB）
将候选节点映射到 32 个低维上下文桶（总容量 $32 \times 128 = 4{,}096$，严格不溢出 `DEFAULT_FRONTIER_QUEUE_CAP`；仅占 ~3 KB L1 缓存）：

$$c = \bigl(\text{source\_class} \in \{\text{Sample}, \text{Other}\},\;\; \text{family} \in \{\text{v4}, \text{v6}\},\;\; \text{id\_prefix\_3bit} \in \{0..7\}\bigr)$$

每桶以折扣因子 $\gamma = 0.995$ 维护非平稳 EWMA 有效拉取次数 $n_c^{\text{eff}}$、奖励 $R_c$ 与槽秒消耗 $W_c$：
- 上游采样回报：$R_c \leftarrow \gamma R_c + \text{new\_hashes}$，$W_c \leftarrow \gamma W_c + \text{elapsed\_secs}$；
- **P4 延迟信用分配**：当 `SourceObservations` 将下游通过 SHA-1 校验与过滤的**首次 verified unique metadata** 归因到来源桶 $c$ 时，追加终端奖励 $R_c \leftarrow R_c + B_{\text{verified}}$（$B_{\text{verified}} = 10.0$），且不重复计入槽秒成本；
- **调度策略**：保留 **5% 强制探索份额**（每 20 次出队选 $n_c^{\text{eff}}$ 最小的非空桶，防局部 keyspace 锁定与 v6 饿死），其余 **95%** 按单位槽秒 UCB 指数（Badanidiyuru et al., *Bandits with Knapsacks*）选桶：

$$I_c = \frac{R_c + 2.0}{W_c + 0.5} + \beta \sqrt{\frac{\ln(N_{\text{total}}^{\text{eff}} + 2)}{n_c^{\text{eff}} + 1.0}} \qquad (\beta = 1.0)$$

#### 3. Revisit 机会成本准入门槛
对返回 $m$ 个样本、$k$ 个新 hash、声称总存量 $N$（`res.num`）、重访间隔 $\ell_v$、实测耗时 $r_v$ 的节点：
- 若 $N \le m$，说明首次采样已抽干该节点，直接拒绝复采；
- 否则以收缩新颖度 $\hat{\nu}_v = \frac{k+1}{m+2}$、剩余可采量 $\min(m, N-m)$ 与存活率衰减 $\hat{p}_{\text{stay}}(\ell_v) = e^{-\ell_v / 3600}$ 估算预期复采单位槽秒收益，仅当不低于新鲜节点基线 $\Phi_{\text{fresh}}$ 的 85% 时入堆：

$$\frac{\min(m, N-m)\cdot \frac{k+1}{m+2}\cdot \hat{p}_{\text{stay}}(\ell_v)}{\hat{p}_{\text{stay}}(\ell_v)\,r_v + \bigl(1 - \hat{p}_{\text{stay}}(\ell_v)\bigr)\tau_f} \ge 0.85\,\Phi_{\text{fresh}}$$

---

### Layer 3（Metadata 竞速层）：交错对冲 + 分层 Beta-Bernoulli 最优停止

#### 1. 分层 Beta-Bernoulli 隐活性模型与最优停止
将单个 `info_hash` 的真实可得性建模为零膨胀混合先验 $\theta_h \sim \pi_0 \delta_0 + (1 - \pi_0)\mathrm{Beta}(\alpha, \beta)$（其中 $\pi_0$ 为死种/假种概率）。连续 $f$ 次 peer 尝试均失败后，第 $f+1$ 个 peer 的后验成功概率严格单调递减：

$$p(f) = \mathbb{E}[\theta_h \mid f \text{ failures}] = \frac{(1-\pi_0)\frac{\alpha}{\alpha+\beta+f}\prod_{j=0}^{f-1}\frac{\beta+j}{\alpha+\beta+j}}{\pi_0 + (1-\pi_0)\prod_{j=0}^{f-1}\frac{\beta+j}{\alpha+\beta+j}}$$

由拉格朗日影子价格 $\lambda_M(q_M)$（随 `metadata_queue` 占用率 $u_m$ 单调递增），一旦边际期望收益低于新 hash 的机会成本：

$$p(f) < \lambda_M(u_m)\cdot \bar{w}_{\text{peer}} \implies \text{停止尝试当前 hash，释放槽位服务 } f=0 \text{ 的新鲜 hash}$$

同时当 `get_peers` 或 `metadata_queue` 非空闲时（$u_h \ge 0.15 \lor u_m \ge 0.15$），门控屏蔽仅 3.4% 成功率的低收益 `alt_nodes` 重试，防止挤占 14%+ 收益的新鲜 hash。

#### 2. 交错对冲（Staggered Hedging）
将 $t=0$ 齐发 4 路 TCP 连接改为：初始发起 $K_0 \in \{1, 2\}$ 路，仅在 $\delta_h = 200\text{ ms}$（约正常握手 p50）未果或发生快速 `Io` 失败时才补发至 $K_{\max} \in \{2, 4\}$。快速成功的种子（实测前 2 个 peer 贡献 77.5% 成功）可节省 50%–75% 冗余 TCP 握手与 FD，而慢/死 peer 仅增加 $\le 200\text{ ms}$ 对冲延迟。

---

## 4. 数学模型与源码实现映射表

| 数学层 / 算法模块 | 核心公式 / 参数 | 源码位置 | 可选 A/B 开关 |
|---|---|---|---|
| **Layer 0**：Kanban 动态采样并发 | $L_S \in [100, 800]$，5s 周期，UDP 丢包率护栏 + $u_F \ge 0.25$ 供给门控 | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`KanbanSampleController`)、[crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-kanban-sample` |
| **Layer 0**：三阶段流体并发配平 + 低水位 `find_node` | `requester=1600`，`get_peers_workers=1400`，`100ms` 补槽，低水位 `48/96/s` 补给 | [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) (`Crawler::bind`, `find_node_loop`) | `--scaling-factor` |
| **Layer 1**：双阶段截断更新回报最优超时 | Stage S $[768, 2500]\text{ ms}$（收敛 `769ms`）+ Stage G $[800, 2000]\text{ ms}$（收敛 `1025ms`） | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`AdaptiveSampleTimeout`, `solve_optimal_timeout_ms`) | `--no-adaptive-sample-timeout`、`--get-peers-timeout-ms` |
| **Layer 2**：32 桶 Ring-LIFO + 非对称 IP 冷却 + 200k 双堆 Revisit | 5s 老化淘汰、`visited_ips` `15m/1M` vs `dead_ips` `6h/4M`、60% 复采份额上限 | [frontier.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/frontier.rs) (`SampleFrontier`) | `--frontier-fifo`、`--frontier-queue-cap` |
| **Layer 2**：32 桶 Knapsack-Bandit + P4 延迟归因 | $\gamma=0.995$，$\beta=1.0$，5% 探索，$B_{\text{verified}}=10.0$ | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`BanditScheduler`)、[observation.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/observation.rs) (`SourceObservations::success`) | `--no-bandit` |
| **Layer 2**：Revisit 机会成本门槛 + 大户 1-Strike 宽限 | $\text{revisit\_yield} \ge 0.85\,\Phi_{\text{fresh}}$；确认大户（$N\ge 200$）首次 0-new 按 $0.5/(m+2)$ 宽限 | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`revisit_expected_yield_with_grace`)、[crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-revisit-gate` |
| **Layer 3**：Stage G 死 Peer 前置滤波 + 被动 `get_peers` 补给 + 交错对冲与最优停止 | 前置过滤 `failed_peers` 立即 depth-1 下探；低水位旁听入站 `get_peers`；$K_0=1\text{–}2\to K_{\max}=2\text{–}4$，重试门槛 $\le 10\%$ & `attempts<=3` | [responder.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/protocol/dht/responder.rs)、[control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`metadata_race_plan`)、[crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-metadata-adaptive-race`、`--no-scrape` |

---

## 5. 公网实测验证与理论预测核对

在远端测试机（`107.172.148.221`，1 vCPU / Debian 13，`scaling_factor=10`，`--allow-ipv6 --get-peers-timeout-ms 2000`）上验证了上述四层模型（全部单测 `120/120` 通过，详见 [benchmark.md](./benchmark.md) 与 [roadmap.md](./roadmap.md)）：

1. **Layer 1 定理 1 实测印证**：基线实测 `sample_rtt` p50=192ms、p95=384ms（99.5% $\le 512\text{ ms}$）；启用在线求解器后，$\tau_{\text{v4}}^*, \tau_{\text{v6}}^*$ 自动从 `2000ms` 平稳收敛至 **`769ms / 769ms`**，且 `sample_ok` 率不降反升（配合 Bandit 从 50.0% 升至 **55.92%**）。
2. **Layer 2 实测印证**：5s 年龄门控 32 桶 Ring-LIFO 将 `fresh_wait` 压至 **p50=24ms / p95=128ms**，30 分钟内干净淘汰 992,349 条老化队首而不误烧 Bloom；Bandit + 延迟归因使 30 分钟 `sample_hashes_new` 新率维持在 **82.81%**（1,923,380 / 2,322,544），Revisit 门槛过滤了 4,604 个低产出重访节点。
3. **Layer 3 贝叶斯递减曲线实测印证**：4 小时 959,927 条成功 metadata 按 peer 尝试序号的真实分布为：

   $$[603{,}942,\; 200{,}888,\; 79{,}915,\; 47{,}064,\; 27{,}501,\; 18{,}844,\; 12{,}790,\; 22{,}113\text{ (8+)}]$$

   第 1 次尝试贡献 **59.6%**，前 2 次合计贡献 **79.4%**，前 4 次贡献 **92.0%**，与分层 Beta-Bernoulli 递减模型高度吻合；全程 `peer_busy = 0`、`backpressure_pause = 0`、`early_stop = 127,625`。
4. **端到端吞吐与长跑验证**：
   - **120s ×2**：基线 `64.26 /s` → **`102.46 /s` & `100.38 /s`**（+56%–59%）；
   - **30 分钟（1800s）**：**`117.95 条/s`**（`212,319 unique`，`dup=0`，**5.33×** `b57dc31` 22.12 回归门槛，**2.15×** Phase 2.5 54.92），六个 5 分钟分桶全程无衰减（`114.3→121.6→115.4→119.9→121.9→112.8`），CPU 均值 63.18% / 峰 78.44%，峰值 RSS 273.0 MiB；
   - **4 小时（14400s）**：**`66.66 条/s`**（`959,927 unique`，`dup=0`，**+20.5%** vs Phase 3 Step 1 `55.31/s`，**5.20×** v0.2.12），逐小时 `102.8→59.1→54.7→50.8`，末 5 分钟 **`51.84 /s`**（+18.7% vs Phase 3 Step 1 `43.68/s`），CPU 均值仅 **35.24%**（单位 CPU 产出 2.6×），峰值 RSS 312.3 MiB；随物种耗尽 $\nu(M_t)$ 下降，Kanban 按理论预测自动将 `sample` 并发从 `100 → 130 → 170 → 210` 上移；
   - **Phase 4.1（`ff64fe2`，抗衰减修复）**：将主机内核 UDP 退避改为丢包率门限（`>= 25 & > 0.5%`，进程内 `raw_udp_drops > 0` 仍立即退避）、Revisit 池扩至 200k 价值感知双堆（60% 份额上限）并拆分非对称存活/死节点 IP 冷却（45m / 6h）；实测 120s ×2 升至 **`116.17 / 108.74 条/s`**，30 分钟创下 **`122.17 条/s`**（`219,920 unique`），**4 小时头对头实测跃升至 `95.73 条/s`（`1,378,592 unique`，`dup=0`，+43.6% vs Phase 4 `66.66/s`，逐小时 `112.1→97.3→96.4→77.1`，末 5 分钟 `64.68/s`，Kanban 平滑爬升 `103→578`，CPU 均值 `53.04%`，峰值 RSS `360.1 MiB`）**；
   - **Phase 4.2 → 4.2b（`e5774a1`、`5af6fa3`，细粒度补槽与存活冷却对齐）**：Frontier 补槽周期 `250ms → 100ms`、低水位 `find_node` 分级补给、`metadata_seen` 对齐 `16M / 0.5%`（`meta_rot=0`）；初版 `L_max=1000` 叠加 `45m` 冷却在 30m 创 **`124.82 条/s`**、前 2h 达 `119.8/110.0` 后，于第 4h 触发 `fq→0` 锯齿饥饿（`90.69 条/s`）。Phase 4.2b 将存活冷却改为 **`15m/1M`**（`dead_ips` 保持 `6h/4M`）并设 Kanban `L_max=800` + `fq>=25%` 护栏后，4 小时达到 **`98.36 条/s`（`1,416,380 unique`，`dup=0`）**；
   - **Phase 4.3（`c00cfff`，当前 `main` 4h & 24h 全历史最佳纪录）**：引入低水位被动 `inbound_get_peers` 补给、Stage G `failed_peers` 前置过滤与自适应 $\tau_{\text{gp}}^*$（收敛至 `1025ms`）、Stage M 重试门槛收紧（$\le 10\%$ & `attempts<=3`）及大户 1-strike 宽限重访。30 分钟达 **`121.53 条/s`**（`218,779 unique`，`meta_ok/proc = 18.79%`）；**4 小时达 `99.51 条/s`（`1,433,024 unique`，`dup=0`，7.76× v0.2.12，末 5m `69.50/s`）**；**24 小时实测刷新全历史纪录至 `31.17 条/s`（`2,692,946 unique`，`dup=0`，+57.8% vs Phase 2 `19.75/s`，4.60× v0.2.9）**，前 4h 复现 `99.49/s`（误差 `0.02%`），H09–H24 稳定于 `9.3–18.7/s` 出生率平台（末 6h `13.07/s`），被动 `in_gp_enq = 14.01M`，平均 CPU `36.72%`，峰值 RSS `463.1 MiB`（H09–H24 恒定 `429.7–432.5 MiB` 零泄漏）。
   - **Phase 5 实验分支（`feat/phase5-multi-id-passive-dht`，已归档证伪，未合入 `main`）**：探索多分区虚拟 NodeID + 无锁批处理 Responder。5a（常开 16-bit）证实有效 `announce_peer` 可放大 **50×**（`1.9 → 97/s`）但 90s 即打满单核；5b/5c 引入闭环 `passive_promote` 温控与无锁批处理 Responder 后实现 **`q_drop=0`** 与低内存（`363–391 MiB`），但 5c 的 4h 实测（`95.24 条/s`）暴露出 XOR 重排 `res_nodes` 导致 `gp_fail +75.7%` 的对抗性拓扑效应；5d 撤销 XOR 重排后 `gp_fail` 回落至 `15.0%`，但 4h 实测仅 **`86.01 条/s`（1,238,518 unique，-13.50/s vs Phase 4.3）**，严格证伪了“1 vCPU / `212 KiB rmem_max` 单 socket 与主动爬虫共用虚拟 NodeID”的正收益假设（净 ROI `-54:1`）。

---

## 6. 实证经验驱动的数学模型修订（v2：六条工程边界与反直觉定理）

经过 Phase 4 → 4.1 → 4.2 → 4.2b → 4.3 → 5d 共计超过 40 小时真实公网 DHT 对照实验，我们发现了原四层理论模型中 **6 处未显式刻画的真实物理边界与对抗性拓扑效应**，据此将数学模型完善至 v2 版本：

### 修订 1：有限存活节点池的冷却稳定性不等式（消除锯齿饥饿）

原 Layer 0 流体模型隐含“新鲜 BEP-51 节点无限供给”假设。公网实测表明，全球可直达的 BEP-51 存活节点池规模 $N_{\text{alive}}$ 为有限值（约 $3\times 10^5\text{–}5\times 10^5$ 活跃 IP）。设存活节点消耗速率为 $\mu_{S,\text{alive}}(L_S)$，去重冷却窗口为 $T_{\text{alive}}$，则无饥饿稳态的必要条件为：

$$\mu_{S,\text{alive}}(L_S)\cdot T_{\text{alive}} \lesssim N_{\text{alive}} \qquad \land \qquad T_{\text{dead}} \gg T_{\text{alive}}$$

- **反例证伪（Phase 4.2 `e5774a1`）**：当 $L_{\max}=1000$ 而 $T_{\text{alive}}=45\text{ min}$ 时，左式超过 $N_{\text{alive}}$，节点池在 6–10 分钟内被抽干，随后陷入长达 30 分钟的 `fq → 0` 离散轮换锯齿饥饿，导致第 4 小时暴跌至 `42.2/s`（整体回落至 `90.69/s`）。
- **稳定解（Phase 4.2b `5af6fa3`）**：将 IP 冷却严格拆分为**非对称双过滤器**——存活 IP 冷却缩短至 $T_{\text{alive}}=15\text{ min}$（1M 容量）以匹配 $L_{\max}=800$ 的消耗率，死 IP 保持 $T_{\text{dead}}=6\text{ h}$（4M 容量）持续隔离防火墙/NAT 死节点，并在 Kanban 增容律加入新鲜供给护栏 $u_F \ge 0.25$，第 4 小时立即回升 **+71.7%** 至 `72.5/s`。

### 修订 2：双阶段更新回报定理与 Stage G 死 Peer 前置滤波

Layer 1 定理 1（$h_f(\tau^*) = \Phi_f(\tau^*)$）不仅适用于 Stage S，同样严格适用于 **Stage G（`get_peers`）**。记 Stage G 响应时间子分布为 $F_{G,f}(t)$，则最优 `get_peers` 超时同样满足：

$$h_{G,f}(\tau_{G,f}^*) = \Phi_{G,f}(\tau_{G,f}^*) = \frac{F_{G,f}(\tau_{G,f}^*)}{\int_0^{\tau_{G,f}^*} (1 - F_{G,f}(t))\,dt + c_{G,\text{overhead}}}$$

- **实测印证（Phase 4.3 `c00cfff`）**：在线求解器将 $\tau_{\text{gp}}^*$ 从固定 `2000ms` 收敛至 **`1025ms`**，使 4 小时 `get_peers_ok` 吞吐大增 **+18.3%**（`21.85M → 25.85M`）。
- **前置滤波守恒**：若仅在 Stage M 过滤 `failed_peers`，全死 peer 集合会错误消耗 `metadata_seen` 与 Stage M worker 调度（Phase 4.2b 产生 `289.5 万` 次 `metadata_no_peers` 空转）；将死 peer 过滤与去重前移至 Stage G 内部后，全死 depth-0 响应直接转化为 depth-1 续查，4 小时前置拦截 **873 万**死 peer、`metadata_no_peers` 暴跌 **-99.44%**（`2.89M → 16.3k`）、Stage M 转化率 $q_M$ 从 `13.18%` 跃升至 **`17.93%`（+36.0% 相对提升）**。

### 修订 3：双源逆周期供给方程（主动存量探索 + 被动实时流）

纯主动 BEP-51 采样受限于全局存量物种耗尽曲线 $\nu(M_t)$，长跑 3–4 小时后必然出现下游饥饿。将 Layer 0 供给方程升级为**双源叠加模型**：

$$\Lambda_{\text{supply}}(t) = \underbrace{\mu_{S,\text{ok}}(L_S,\tau_S)\,Y_S\,\nu(M_t)}_{\text{主动 BEP-51 存量采样（随 } M_t \text{ 衰减）}} + \underbrace{\mathbf{1}_{\text{starved}}(u_h, u_m)\Bigl(\lambda_{\text{ann}}(t)\,\nu_{\text{ann}}(t) + \lambda_{\text{gp}}(t)\,\nu_{\text{gp}}(t)\Bigr)}_{\text{被动入站实时流（外生新发底噪，逆周期放大）}}$$

- **逆周期效应实证（Phase 4.3 `c00cfff`）**：被动 `inbound_get_peers` 4 小时累计贡献 `123.1 万` 条未见活跃 hash，且随下游逐步腾空呈强逆周期放大（`H1 141k → H2 +215k → H3 +389k → H4 +487k`，第 4 小时等价零 Stage S 成本注入 **135 条/s**），将第 4 小时均速推升至 **`79.45/s`**、末 5 分钟翻倍至 **`69.50/s`**（Phase 4.2b 仅 `34.14/s`）。
- **饥饿门控必要性（Phase 5b → 5c）**：入站 `get_peers` 需从 2k KTable 多跳寻址（命中率低于 BEP-51 持有人），入站 `announce_peer` 仅带 1 个 peer（家庭 NAT 占比 ~85%，单 peer 直连率约 `11.6%` 低于多 peer 主动抓取的 `18.8%`）。因此必须用严格的**真饥饿指示函数** $\mathbf{1}_{\text{starved}}$（`hash_len < hash_low/8 && meta_len < metadata_low/8`）隔离第 1 小时高新颖度满载期，防止低转化被动查询抢占单核 CPU 与 Stage M 槽位（实测收紧门槛后 30m 从 `117.38/s` 升至 `122.10/s`，CPU 降 `4 pp`）。

### 修订 4：低新颖度区间的贝叶斯大户 1-Strike 宽限

当长跑后期局部新颖度跌至 $\nu \approx 0.10$ 时，一个高存量 BEP-51 大户（$N \ge 200$，单次抽样 $m = 8$）仅因二项抽样噪声就会以 $(1 - \nu)^m \approx 43\%$ 的概率抽到 $k = 0$ 条新 hash。原规则对 $k=0$ 一律淘汰会误杀大量高价值大户。修订后的收缩估计为：

$$\hat{\nu}_v = \begin{cases} \frac{k + 1}{m + 2} & k \ge 1 \\ \frac{0.5}{m + 2} & k = 0 \land \text{zero\_streak}=0 \land N \ge 200 \\ 0 & \text{其他} \end{cases}$$

该项仍须通过机会成本门槛 $\hat{\Phi}_{\text{rev}} \ge 0.85\,\Phi_{\text{fresh}}$，从而自动形成**双态切换**：前 30 分钟 $\Phi_{\text{fresh}} \approx 12\text{/s}$ 时触发 **`0` 次**（零污染）；第 3–4 小时 $\Phi_{\text{fresh}} \to 1\text{/s}$ 时自动唤醒 **`1,433` 次**，平稳托举 `revisit_queue` 增长至 `167.6k/200k`。

### 修订 5：公网对抗性拓扑下的“活性优先 > 几何 XOR 优先”反直觉定理

理想 Kademlia 路由理论假设所有节点均匀在线，因此从 `get_peers` 返回的 `res_nodes` 中按几何距离 $d_{\text{XOR}}(n.\text{id}, h) = n.\text{id} \oplus h$ 排序可最小化跳数。但在真实公网 DHT 中，大量 Sybil 节点、蜜罐与无响应爬虫会刻意伪造贴近热门 `info_hash` 的前缀 ID，而正常客户端（如 libtorrent）返回 `res_nodes` 时已隐含**近期活跃度优先序**。因此单跳期望进展应为**活性加权进展**：

$$n^* = \arg\max_{n \in \text{res\_nodes}} \; p_{\text{alive}}(n)\cdot \Delta d_{\text{XOR}}(n, h) \;\;\neq\;\; \arg\min_{n} \; d_{\text{XOR}}(n, h)$$

- **严格对照证伪（Phase 5c vs Phase 4.3 & 5d）**：仅在 `get_peers_request` 中加入 `res_nodes.sort_unstable_by_key(|n| n.id.xor(&req.info_hash))`，即导致 4 小时 `get_peers_fail` 暴涨 **+75.7%**（`4.26M → 7.48M`，失败率从 `14.1%` 飙升至 `24.4%`），损失 `271 万` 次 `gp_ok`（同步切断了 `SampleFrontier` 的新节点补给），拖累 4h 均速从 `99.51` 跌至 `95.24 条/s`；Phase 5d 仅撤销该 XOR 重排后，120s/30m 的 `gp_fail` 失败率立即回落至 **`16.6%–17.2%`**。

### 修订 6：单 Socket UDP 缓冲零和 ROI 定律（分区虚拟 NodeID 证伪与边界）

在单 UDP 端口上使用 $k$-bit 分区虚拟 NodeID（`id = base_id.with_prefix_from(target, k)`，$k=16$ 即 65,536 个确定性分区）可打破单 ID 覆盖极限，但会引入**路由表自激正反馈**与**单核内核 UDP 接收缓冲零和竞争**：

1. **执行面无锁批处理（独立正收益）**：单任务 `recv_many(32)` + `try_send_to` 快路径 Responder、原始 IP 字节单轮 SHA-256 token、以及 `KTable::put_hash` 满表 1/16 降频写入，实测在 `1,106 万` 入站 `get_peers`（2.44× Phase 4.3）下依然保持 **`query_queue_dropped = 0`** 且峰值 RSS 下降 `35 MiB`（`398.0 → 363.1 MiB`）；
2. **闭环温控开关 $u_{\text{virt}}(t) \in \{0, 1\}$**（每 5s 更新）虽可将入站流量压回单核安全区，但 **Phase 5d 4h 实测严格证伪了其在单 socket 下的净收益**：

$$\text{ROI}_{\text{virt}} = \frac{\Delta \Theta_{\text{passive}}}{\Delta \Theta_{\text{active\_lost}}} = \frac{+0.25\text{ /s}}{-13.50\text{ /s}} \approx \mathbf{-54 : 1}$$

- **机理量化（Phase 5d 4h `86.01/s` vs Phase 4.3 `99.51/s`）**：仅 `7/238` 窗口脉冲开启虚拟 ID，即招来 **`+760 万` 额外入站 UDP 包**（`in_gp` `4.53M → 11.06M`、`valid_ann` `27.7k → 144.9k`）；在主机 `rmem_max = 212 KiB` 的单 UDP socket 上，这把内核 `udp_rcvbuf_errors` 推高 **`+41%`**（`568k → 802k`），反复触发 Kanban 丢包率护栏将 H2–H3 主动 BEP-51 并发 `Ls` **腰斩**（`306→153`、`663→290`），净损失 **`-170 万` 主动新 hash（`-194,506` 条种子）**，而 `14.5 万` 条有效 `announce_peer` 仅多产出 `+3,549` 条直连种子（`+0.25/s`）。
- **工程边界结论**：在 `rmem_max` 受限的单核单端口机器上，**主动 BEP-51 爬虫与虚拟 ID 被动监听存在强负耦合（UDP 缓冲零和）**；分区虚拟 ID 仅应部署在**独立 UDP 端口 / 独立多核被动监听节点**上，不可与主动采样共享同一内核接收队列。

---

### Phase 6 的恢复机会与可识别边界

[24 小时样本](./data/phase6.json)来自 `e57edb3` 的被动探针。下表取最接近整点的累计报告。同一 Hash 只在首次达到条件时计入受阻集合，后续成功仍保留其受阻记录。

| 约经过时间 | 首次失败 | 至少 300 秒后受阻 | 首败后成功（含即时重试） |
|---|---:|---:|---:|
| 4 h | 5,748 | 5 | 100 |
| 8 h | 7,920 | 11 | 123 |
| 12 h | 9,203 | 340 | 129 |
| 18 h | 10,960 | 1,376 | 144 |
| 24 h | 12,651 | 2,840 | 158 |

**计数证明。** 设查询、宣告受阻集合分别为 V 和 A，总集合 B 为二者并集。容斥给出交集大小 2,802 + 42 − 2,840 = 4。因此仅查询 2,798 个，仅宣告 38 个。第 12 小时采样点之后新增 2,500 个，占最终受阻集合的 88.03%。该差分记录首次受阻时间，无法确定从首败到受阻的等待时间。累计样本相互重叠，不能当成独立重复实验。

**收益边界。** 固定这 2,840 个 Hash 和原截止时间，令每个 Hash 的结果为是否成功（0 或 1）。原策略受阻后成功数为 0。若只计算这组 Hash 自身，一次额外尝试策略下的新增唯一成功数介于 0 与 2,840 之间。证明是逐项求和。所有额外请求都失败、或都成功，均与未发起请求的观测相容，故仅凭这些计数无法缩小区间。该界限不包含挤占其他请求的损失，也不能乘以采样分母外推。

**下轮验证。** 优先在查询来源区分新旧 Peer。按首个触发来源和入组时段分层，在各层内随机等分 Hash（奇数时两组人数差一），保持分组不变。记录首败到受阻的时延、是否在途、预算拒绝、实际尝试、成功、CPU 时间和流量，仅导出聚合量。预留 30 分钟随访，截止前不足 30 分钟的新入组单列。各层按原分组计算成功率差，预算拒绝仍计入分母。

$$
\widehat{\Delta}=\sum_h \frac{N_h}{N}
\left(\frac{S_{h,1}}{N_{h,1}}-\frac{S_{h,0}}{N_{h,0}}\right).
$$

每层 h 的 N 计完整随访的分组人数，S 计成功数，1 组允许一次额外尝试，0 组沿用原策略。两组都须有样本。若随机分组且互不干扰，各 Hash 等概率入组，故组均值对该层相应潜在结果均值无偏。共享 CPU 和带宽可能破坏无干扰假设。需随机安排串行开关顺序，重复配对比较 unique/s、CPU/unique、UDP 丢包和峰值 RSS，按独立运行对报告不确定性。第 7.4 节的 CPU 上限依赖单位成本与利用率假设，不能证明全局最优。

## 7. 系统物理边界与渐近最优性证明（v2.1 补充）

在 Section 6 完成 4 小时以内动力学与对抗拓扑的实证修订后，本节补全四个决定**24 小时超长跑极限、内存预算、内核丢包阈值与单核绝对上限**的物理边界模型，使整个理论框架闭合。

### 7.1 24h+ 双态渐近守恒上界（存量挖掘 vs. 新种出生率）

前文 $\nu(M_t)$ 刻画了有限存量下的物种发现耗尽过程，但在 24 小时及更长周期中，公网 DHT 同时存在**存量种子池**（规模 $N_{\text{stock}}$）与**外生新种发布流**（出生率 $\lambda_{\text{birth}}$，含新发布 torrent 与长期离线后重新做种的回流）。任意策略在时长 $T$ 内可获得的精确去重累计总量满足双态守恒上界：

$$\int_0^T \Theta(t)\,dt \;\le\; N_{\text{stock}}\bigl(1 - e^{-\mathrm{cov}(T)}\bigr) + \lambda_{\text{birth}}\cdot T$$

其中 $\mathrm{cov}(T) \ge 0$ 为爬虫在 $[0, T]$ 内对存量池的累计有效覆盖度。对 $T$ 求导可得瞬时去重吞吐率上界：

$$\Theta(T) \;\le\; N_{\text{stock}}\,e^{-\mathrm{cov}(T)}\,\frac{d\,\mathrm{cov}(T)}{dT} + \lambda_{\text{birth}}$$

由此推出**长周期双态切换定理**：

1. **存量挖掘期（Stock-Mining Regime，如前 0–4h）**：$e^{-\mathrm{cov}(T)}$ 仍显著为正，吞吐由主动 BEP-51 覆盖速度 $\frac{d\,\mathrm{cov}}{dT}$ 主导，受单核 CPU 与 `SampleFrontier` / Stage G / Stage M 流水线效率约束（Phase 4.3 4h 实测 `115.2 → 108.6 → 95.2 → 79.5 条/s`，4 小时累计采集 `1,433,024 unique`）；
2. **新种追踪渐近态（Birth-Tracking Asymptote，$T \to \infty$）**：当 $\mathrm{cov}(T)$ 足够大、存量边际趋近于零时，任何单机或集群的稳态精确去重速率必然收敛到外生出生率上界：

$$\lim_{T \to \infty} \Theta(T) \;\le\; \lambda_{\text{birth}}$$

这从数学上严格解释了长跑后期新颖度平台 $\nu_\infty$ 的物理起源：它并非爬虫退化，而是系统从“挖掘存量”过渡到“追踪全网实时新种出生”的必然相变。**Phase 4.3 24 小时实测（`2026-12-27`，`2,692,946 unique` / `31.17 条/s`，`dup=0`）完整印证了这一双态相变**：
- **H01–H04（存量挖掘期）**：`115.3 → 106.9 → 97.0 → 78.7 条/s`（前 4 小时即贡献 `1,432,607 unique`，占全天 `53.2%`）；
- **H05–H08（耗尽过渡期）**：`47.7 → 38.0 → 27.8 → 21.0 条/s`（新颖度 `new%` 由 `10.0%` 降至 `3.3%`）；
- **H09–H24（外生出生/回流平台）**：稳定在 **`9.3–18.7 条/s`** 的昼夜波动带（末 6h 均值 **`13.07 条/s`**、末 1h `10.38 条/s`），由此首次直接实测标定当前公网 DHT 单机可达的外生新种出生/重做种平台 $\lambda_{\text{birth}} \approx \mathbf{10\text{–}15\text{ unique/s}}$（约 `0.9–1.3M` 条/天），且 H13–H24 被动入站 `inbound_get_peers` 稳定提供 `157–240/s` 零 Stage S 成本补给（全天累计 `14.01M`）。

### 7.2 双代轮转布隆滤波器的内存–误判–轮转耦合律

`dhtrawl-core` 在 `IgnoreHashes`（`16M / 0.5% / 24h`）与 `metadata_seen`（`16M / 0.5% / 24h`）上采用**双代轮转布隆过滤器（current + previous）**，以在 `512 MiB` 内存预算内实现千万级去重且避免单代清空造成的去重失忆。其内存、误判率与无早轮转容量满足三条耦合方程：

$$M_{\text{bloom}} = 2 \cdot \frac{-C_B \ln p_{\text{fp}}}{8\,(\ln 2)^2}\text{ bytes}, \qquad p_{\text{fp,eff}} = 1 - (1 - p_{\text{fp}})^2 \approx 2\,p_{\text{fp}}$$

$$C_B \;\ge\; \lambda_{\text{insert}} \cdot T_{\text{rot}} \qquad \text{（零容量触发早轮转条件）}$$

- **工程参数精确标定**：代入当前生产配置 $C_B = 16\times 10^6$、$p_{\text{fp}} = 0.005$、$T_{\text{rot}} = 24\text{ h}$：
  - 单代每元素约需 $-\ln(0.005)/(\ln 2)^2 \approx 11.03\text{ bits}$，单代容量约 `21.03 MiB`，双代满配内存 $M_{\text{bloom}} \approx \mathbf{42.1\text{ MiB}}$（`IgnoreHashes` + `metadata_seen` 合计约 `84.1 MiB`）；
  - 双代查询的有效误判率（静默漏抓上界）为 $p_{\text{fp,eff}} \approx \mathbf{1.0\%}$（精确值 `0.9975%`）；
  - **实证对照（4h & 24h）**：Phase 4.1 曾因 `metadata_seen` 容量偏小（`4M`）触发中途早轮转（`meta_rot > 0`）；对齐至 `16M / 0.5%` 后，4h 实现 `meta_rot = 0`、`ig_rot = 0`、`dup = 0`。而在 **Phase 4.3 24h 实测**中，该不等式得到了更精细的定量验证：`IgnoreHashes` 全天累计写入 `sample_hashes_new (31.96M) + inbound_get_peers_new (14.01M) = 45.97M`，超过单代 `16M` 上限而按预期触发 **`ig_rot = 5`**（H06/H09/H14/H18/H22），随后 `metadata_seen` 在 H01–H23 保持 **`m_rot = 0`**（仅于 H24 触发 1 次时间轮转）并精准拦截 `4.34M` 重复 hash，最终实现全程 **`dup = 0`** 且 RSS 自 H09 起恒定在 `429.7–432.5 MiB`（峰值 `463.1 MiB`）。

### 7.3 单核内核 UDP 缓冲区的调度抖动突发丢包不等式

在 Linux 单 UDP socket 上，内核实际接收缓冲上限受 `SO_RCVBUF` 与 `net.core.rmem_max` 约束（内核按 `2 × rmem_max` 计入 `skb->truesize`；`bench-host` 默认 `rmem_max = 212,992 B`，即 $B_{\text{rcvbuf}} \approx 416\text{ KiB}$）。设总入站包率为 $\lambda_{\text{udp}}$、单包内核 `skb` 真实占位均值为 $\bar{S}_{\text{skb}}$（含 `sk_buff` 元数据通常约 `768–1024 B`）、单 vCPU 调度抢占或事件循环最长停顿为 $\Delta t_{\text{sched}}$、突发聚集因子为 $\kappa_{\text{burst}} \ge 1$，则内核零 `udp_rcvbuf_errors` 的必要条件为：

$$\lambda_{\text{udp}} \cdot \bar{S}_{\text{skb}} \cdot \Delta t_{\text{sched}} \cdot \kappa_{\text{burst}} \;\le\; B_{\text{rcvbuf}} = 2\,\text{rmem\_max}$$

- **非线性丢包放大机理**：在 1 vCPU 上，入站包率 $\lambda_{\text{udp}}$ 上升会同步推高 CPU 占用并拉长调度尾延迟 $\Delta t_{\text{sched}}$，导致不等式左侧呈**超线性（乘积）增长**。这精确解释了 Phase 5d 4h 的实测现象：总入站 UDP 包量仅增加 `+7.6M`（约 `+17%`），却将 `udp_rcvbuf_errors` 推高 **`+41%`**（`568k → 802k`），反复触发 Kanban 丢包率护栏将主动并发 `Ls` 腰斩，最终净损 `-13.50 条/s`；
- **算法极限 vs. OS 参数边界分离**：即使应用层实现 `query_queue_dropped = 0`（如 Phase 5d 无锁批处理 Responder），只要 `rmem_max = 212 KiB` 未调大，单 socket 仍无法承受虚拟 ID 带来的突发入站流量。若在有权限的主机上将 `rmem_max` 提升至 `8 MiB`，$B_{\text{rcvbuf}}$ 将扩大 **`~38×`**，但该增益属于 OS 缓冲边界而非算法控制律本身。

### 7.4 单核吞吐的条件上界

记运行秒数为 T，进程 CPU 秒数为 C，校验通过的去重数为 N（均为正）。令利用率 U = C/T、单位成本 c = C/N，约分即得吞吐 N/T = U/c。若 U 不超过给定预算，且 c 不低于给定正下界，则相除得到下式。此处以观测均值作为假设成本下界，78%–80% 为调度预算。

$$\Theta_{\text{ceil,1vCPU}} = \frac{U_{\text{safe}}}{\bar{c}_{\text{unit}}}$$

- **直接由 Phase 4.3 4h 实测标定（`c00cfff`，`bench-host` 1 vCPU）**：
  - 4 小时（`14,400 s`）平均 CPU `61.53%`，总消耗 CPU 时间 $14{,}400 \times 0.6153 = \mathbf{8{,}860.3\text{ CPU-s}}$；
  - 总精确去重产出 $\mathbf{1{,}433{,}024\text{ unique}}$（`dup = 0`）；
  - 实测单位种子 CPU 成本：

$$\bar{c}_{\text{unit,4h}} = \frac{8{,}860.3\text{ s}}{1{,}433{,}024} \approx \mathbf{6.18\text{ ms CPU / unique torrent}}$$

  - 代入安全 CPU 区间 $U_{\text{safe}} = 78\%\text{–}80\%$，可得上述假设下的吞吐上界：

$$\Theta_{\text{ceil,1vCPU}} = \frac{0.78\text{–}0.80}{0.00618\text{ s}} \approx \mathbf{126.2\text{–}129.4\text{ 条/s}}$$

**跨时长核对。** 24 小时 Phase 4.3 的 CPU 为 36.72%，均速 31.17/s（11.78 ms/unique）。Phase 6 的 CPU 为 37.88%，均速 31.42/s（12.06 ms/unique）。4 小时均值无法证明所有时长的成本下界，因此不能由 30 分钟的 121.53/s 和 124.82/s 确定剩余提升空间。可分别验证以下两项。

  1. **降低 $\bar{c}_{\text{unit}}$ 本身**（执行面零拷贝 bencode、批量 `recvmmsg`/`sendmmsg`、合入 Phase 5 经实测验证的无锁批处理 Responder 等纯执行面减负，不开启单口虚拟 ID）；
  2. **放宽物理宿主机边界**（增大内核 `rmem_max`、多 vCPU 并行，或将主动 BEP-51 爬虫与被动分区虚拟 ID 监听物理拆分至独立 socket / 独立核心）。
