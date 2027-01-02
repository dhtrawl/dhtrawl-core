# dhtrawl Documentation

High-performance Rust DHT crawler and raw data core: DHT crawler, BEP 9 metadata fetching, PostgreSQL raw data storage, decoupled HTTP API, and standalone Web UI.

## 部署与配置 / Deployment & Configuration

- [部署、配置、构建与 LPK（简体中文）](./deployment.md) — Docker Compose、环境变量、源码构建、LPK 打包安装、WebUI/API 入口
- [Deployment, Configuration, Build & LPK (English)](./deployment.en.md) — Docker Compose, environment variables, source build, LPK packaging/installation, Web UI/API endpoints

## 契约 / Contracts (dhtrawl v1)

- [架构契约（简体中文）](./contracts/architecture.md) — 目标、组件边界、性能隔离、部署兼容性
- [Architecture Contract (English)](./contracts/architecture.en.md) — goals, component boundaries, performance isolation, deployment compatibility
- [爬虫核心契约（简体中文）](./contracts/crawler-core.md) — 公开接口、去重语义、指标与基准验证
- [Crawler Core Contract (English)](./contracts/crawler-core.en.md) — public interfaces, dedup semantics, metrics and benchmark validation
- [数据库契约（简体中文）](./contracts/database.md) — 原始表、版本化只读视图、增量消费与只读权限
- [Database Contract (English)](./contracts/database.en.md) — raw tables, versioned read-only views, incremental consumption and read-only roles
- [Core API 契约（简体中文）](./contracts/core-api.md) — REST `/api/v1`、认证（含静态 API Token）、搜索与爬虫运行控制接口
- [Core API Contract (English)](./contracts/core-api.en.md) — REST `/api/v1`, auth (including static API token), search and crawler runtime control endpoints
- [节点与请求可观测性数学定义（简体中文）](./observability-math.md) — 窗口指标、匿名节点样本、来源标签与 JSONL
- [Node and request observability (English)](./observability-math.en.md) — window metrics, anonymous node samples, source labels and JSONL
- [OpenAPI v1](./contracts/openapi.v1.yaml) — core REST API machine-readable specification

## 性能测试与优化 / Benchmarks & Optimization

- [性能测试（简体中文）](./benchmark.md) — 真实 DHT 测试条件、标准命令、120s、30 分钟、4 小时与 24 小时长跑结果、公开数据对比
- [Performance Testing (English)](./benchmark.en.md) — real-DHT test conditions, standard commands, 120s, 30-min, 4-hour and 24-hour long-run results, public data comparison
- [优化历程与测试脚本（简体中文）](./optimization-history.md) — 优化里程碑、无效/回退方向、bench/观测脚本用法
- [Optimization History & Benchmark Scripts (English)](./optimization-history.en.md) — optimization milestones, ineffective/rollback directions, bench and observation script usage
- [优化路线图（简体中文）](./roadmap.md) — 定量瓶颈诊断、四层近似最优工程模型、P0–P4 分阶段路线图与验收门槛
- [Optimization Roadmap (English)](./roadmap.en.md) — quantitative bottleneck diagnosis, four-layer near-optimal model, P0–P4 phased roadmap and validation gates
- [数学建模与工程近似最优方法（简体中文）](./math-model-and-optimization.md) — POMDP 核查、样本路径 Little 定律证明、截断更新回报定理、背包 Bandit、贝叶斯最优停止与源码映射
- [Mathematical Formulation & Near-Optimal Control (English)](./math-model-and-optimization.en.md) — POMDP proof audit, sample-path Little's Law bounds, Marginal Value Theorem, Knapsack-Bandit, Bayesian optimal stopping and code mapping

<style>
.chart-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:16px;margin:20px 0}
.chart-card{background:#0b1220;border:1px solid #26344a;border-radius:12px;padding:14px 14px 10px;box-shadow:0 8px 24px rgba(0,0,0,.28)}
.chart-card.wide{grid-column:1/-1}
.chart-card h3{margin:0 0 10px;color:#e2e8f0;font-size:15px;font-weight:600}
.chart-box{position:relative;height:320px;width:100%}
.chart-note{color:#94a3b8;font-size:12px;margin:8px 8px 0 0}
@media(max-width:640px){.chart-box{height:260px}}
</style>
## 可视化总览 / Charts

[完整窗口、对照分组和离线下载 / Full windows, trial strata and offline dashboard](https://dhtrawl.github.io/page/#phase62-24h)

<div class="chart-grid" markdown="0">
  <div class="chart-card wide"><h3>持续实测 / Continuous benchmarks</h3><a href="https://dhtrawl.github.io/page/continuous/">运行历史与逐小时曲线 / Runs and hourly curves</a></div>
  <div class="chart-card wide"><h3>6.9 · 120 s × 2 · 660 s</h3><div class="chart-box"><canvas id="phase69"></canvas></div><a href="https://dhtrawl.github.io/page/#phase69-120-r2">数据 / Data</a></div>
  <div class="chart-card wide"><h3>6.8 · 6h</h3><div class="chart-box"><canvas id="phase68six"></canvas></div><a href="https://dhtrawl.github.io/page/#phase68-21600">数据 / Data</a></div>
  <div class="chart-card wide"><h3>6.8 · 660 / 1800s</h3><div class="chart-box"><canvas id="phase68medium"></canvas></div><a href="https://dhtrawl.github.io/page/#phase68-1800">数据 / Data</a></div>
  <div class="chart-card wide"><h3>6.8 · 120s × 2</h3><div class="chart-box"><canvas id="phase68"></canvas></div><a href="https://dhtrawl.github.io/page/#phase68-120-r2">数据 / Data</a></div>
  <div class="chart-card wide">
    <h3>Phase 6.7 · 660 s · B → A</h3>
    <div class="chart-box"><canvas id="phase67660"></canvas></div>
    <p class="chart-note">115.19 → 114.11/s · -0.94% · 单轮 / Single pair · <a href="https://dhtrawl.github.io/page/#phase67-660-r2">数据 / Data</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.7 · ABBA · 120 s</h3>
    <div class="chart-box"><canvas id="phase67"></canvas></div>
    <p class="chart-note">99.43 → 99.71/s · +0.28% · 仅短测 / Short runs only · <a href="https://dhtrawl.github.io/page/#phase67-120-r4">数据 / Data</a></p>
  </div>
  <div class="chart-card wide">
    <h3>香港机资源诊断 / HK diagnostic · CPU 40%</h3>
    <div class="chart-box"><canvas id="pr2diag"></canvas></div>
    <p class="chart-note">39.02% CPU · 345 samples · 0 service OOM kills · <a href="https://dhtrawl.github.io/page/#pr2diag-1800">数据 / Data</a></p>
  </div>
  <div class="chart-card wide">
    <h3>PR #2 · 原基准机 / Original benchmark host · 30 min</h3>
    <div class="chart-box"><canvas id="pr2main"></canvas></div>
    <p class="chart-note">A main 114.10/s · B PR 112.88/s · -1.07% · <a href="https://dhtrawl.github.io/page/#pr2main-1800-r2">数据 / Data</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.2 · 24h · 提前查询结果 / Early lookup outcomes</h3>
    <div class="chart-box"><canvas id="phase62day"></canvas></div>
    <p class="chart-note">30 分钟随访 / 30 min follow-up · 实验组 / Treatment 50/5,454 (0.92%) · 对照组 / Control 0/5,454 (0.00%) · <a href="https://dhtrawl.github.io/page/#phase62-24h">全天数据 / Full day</a></p>
  </div>
  <div class="chart-card wide">
    <h3>PR #2 · 正常抓取 / Normal crawling</h3>
    <div class="chart-box"><canvas id="pr2hk"></canvas></div>
    <p class="chart-note">HK · 120s +9.17% · 660s +17.58% · 1800s B 62.24/s · <a href="https://dhtrawl.github.io/page/#pr2hk-120-r2">数据 / Data</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.6 · 30 分钟独立复验 / Replication</h3>
    <div class="chart-box"><canvas id="phase66rep"></canvas></div>
    <p class="chart-note">29 对 / pairs · 每段后 15 秒 / final 15 s per block · A 57.15/s · B 60.93/s · +6.61% · p = 0.0529921 · <a href="https://dhtrawl.github.io/page/#phase66hk-1800">数据 / Data</a> · <a href="family-switchback.html">复验分析</a> · <a href="family-switchback.en.html">Analysis</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.6 · 每分钟随机交替 / Randomized minute pairs</h3>
    <div class="chart-box"><canvas id="phase66hk"></canvas></div>
    <p class="chart-note">660s · 每段后 15 秒 / final 15 s per block · A 50.17/s · B 60.82/s · +21.22% · p = 0.00195 · <a href="https://dhtrawl.github.io/page/#phase66hk-660">数据 / Data</a> · <a href="family-switchback.html">时长推导</a> · <a href="family-switchback.en.html">Duration model</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.5 · HK 同机对照 / Same-host ABBA</h3>
    <div class="chart-box"><canvas id="phase65hk"></canvas></div>
    <p class="chart-note">A 基线 / baseline · B 配对实验 / paired trial · 24184 对 / pairs · 仅实验成功 / treatment only 4425 · 仅对照成功 / control only 4359 · <a href="https://dhtrawl.github.io/page/#phase65hk-120-r2">数据 / Data</a> · <a href="adaptive-peers.html">推导</a> · <a href="adaptive-peers.en.html">Proof</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.4 · HK 同机对照 / Same-host ABBA</h3>
    <div class="chart-box"><canvas id="phase64hk"></canvas></div>
    <p class="chart-note">A 基线 / baseline · B 配对实验 / paired trial · 466 对 / pairs · 仅实验成功 / treatment only 18 · 仅对照成功 / control only 0 · <a href="https://dhtrawl.github.io/page/#phase64hk-120-r2">数据 / Data</a> · <a href="peer-merge.html">推导</a> · <a href="peer-merge.en.html">Proof</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.3 · HK 加速验证 / Accelerated checks</h3>
    <div class="chart-box"><canvas id="phase63hk"></canvas></div>
    <p class="chart-note">首次失败后第 20、40 秒主动复查，随访 60 秒。Checks at 20 and 40 seconds with 60 seconds of follow-up. <a href="https://dhtrawl.github.io/page/#phase63hk-120-r1">数据 / Data</a></p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.2 · 5h · 提前查询结果 / Early lookup outcomes</h3>
    <div class="chart-box"><canvas id="phase62LookupChart"></canvas></div>
    <p class="chart-note">30 分钟随访 / 30-minute follow-up · 实验组 / Treatment 14/2223 (0.63%) · 对照组 / Control 0/2222 (0.00%) · 预算拒绝 / Budget denials 1,115</p>
  </div>
  <div class="chart-card wide">
    <h3>优化里程碑（按相同测试时长分线对比） / Optimization milestones by duration (torrents/s)</h3>
    <div class="chart-box"><canvas id="indexMilestoneChart"></canvas></div>
    <p class="chart-note">相同测试时长严格分线展示（120s 短测 / 30min 回归 / 4h 长跑），不再混画；点击图例可单独隐藏或对比任意时长。120s 曲线取同阶段连续两次实测均值；Phase 4.2 4h（90.69/s）为中间态，已由 Phase 4.2b 修复。</p>
  </div>
  <div class="chart-card wide">
    <h3>最新 4 小时长跑对比（15 分钟滑动平均） / Latest 4-hour long-run comparison (15-min MA, torrents/s)</h3>
    <div class="chart-box"><canvas id="indexLong4hChart"></canvas></div>
    <p class="chart-note">Phase 2 (39.35/s) → Phase 2.5 (50.91/s) → Phase 3 Step 1 (55.31/s) → Phase 4 (66.66/s) → Phase 4.1 (95.73/s) → Phase 4.2b (98.36/s) → Phase 4.3 (99.51/s, 1,433,024 unique, last 5m 69.50/s); loaded live from docs/data/*.json.</p>
  </div>
  <div class="chart-card wide">
    <h3>24 小时长跑对比：每小时平均吞吐 / 24-hour long-run comparison: hourly average (torrents/s)</h3>
    <div class="chart-box"><canvas id="indexLong24hChart"></canvas></div>
    <p class="chart-note">Phase 6 · 2,714,664 unique · 31.42/s · 0 duplicates · peak RSS 463.86 MiB. 按最接近整点的报告边界计算区间均速。 Rates use elapsed time between reports nearest each hour.</p>
  </div>
  <div class="chart-card wide">
    <h3>每秒完成的元数据任务与新增种子 / Metadata completions and distinct torrents per second</h3>
    <div class="chart-box"><canvas id="indexYieldChart"></canvas></div>
    <p class="chart-note">Phase 6 · 首末约 4 小时，新增种子从 100.65/s 降至 13.53/s。 Hourly rates use actual snapshot intervals. Both series share the same scale.</p>
  </div>
  <div class="chart-card wide">
    <h3>首次失败后被去重拦截的 Hash / Distinct hashes blocked after failure</h3>
    <div class="chart-box"><canvas id="indexRecoveryChart"></canvas></div>
    <p class="chart-note">第 12 小时累计 340 个，结束时为 2,840 个。候选可能包含旧 Peer。 Counts include possible repeat peers. Phase 6.1 measured recovery separately below.</p>
  </div>
  <div class="chart-card wide">
    <h3>Phase 6.1 · 30 分钟恢复率 / Recovery within 30 minutes</h3>
    <div class="chart-box"><canvas id="phase61RecoveryRate"></canvas></div>
    <p class="chart-note">分组时段按进程运行小时计，包含所有来源。实验组 61/957，对照组 0/963。 All sources by enrollment hour, complete follow-up only. First two treatment groups contain 1 and 0 observations.</p>
  </div>
</div>
<script src="https://cdn.jsdelivr.net/npm/chart.js"></script>
<script>
(function () {
  if (typeof Chart === 'undefined') return;
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';

  new Chart(document.getElementById('phase69'), {"type": "bar", "data": {"labels": ["R1", "R2", "660 s"], "datasets": [{"label": "Unique/s", "data": [99.063, 104.963, 117.708]}]}, "options": {"maintainAspectRatio": false}});
  new Chart(document.getElementById('phase68six'), {"type": "bar", "data": {"labels": ["6 h"], "datasets": [{"label": "Control unique/s", "data": [78.24962962962962]}, {"label": "Candidate unique/s", "data": [76.74722222222222]}]}, "options": {"maintainAspectRatio": false}});
  new Chart(document.getElementById('phase68medium'), {"type": "bar", "data": {"labels": ["660 s", "1800 s"], "datasets": [{"label": "Control unique/s", "data": [117.02727272727273, 119.42111111111112]}, {"label": "Candidate unique/s", "data": [116.16363636363636, 118.87777777777778]}]}, "options": {"maintainAspectRatio": false}});
  new Chart(document.getElementById('phase68'), {"type": "bar", "data": {"labels": ["R1", "R2"], "datasets": [{"label": "Control unique/s", "data": [95.05, 92.95]}, {"label": "Candidate unique/s", "data": [105.05, 109.41666666666667]}]}, "options": {"maintainAspectRatio": false}});
  new Chart(document.getElementById('pr2diag'), {"type": "line", "data": {"labels": [0, 0, 5, 10, 16, 21, 26, 31, 37, 42, 47, 52, 58, 63, 68, 73, 79, 84, 89, 94, 99, 105, 110, 115, 120, 126, 131, 136, 141, 147, 152, 157, 162, 168, 173, 178, 183, 189, 194, 199, 204, 209, 215, 220, 225, 230, 236, 241, 246, 251, 257, 262, 267, 272, 278, 283, 288, 293, 299, 304, 310, 315, 320, 325, 330, 336, 341, 346, 352, 357, 362, 367, 373, 378, 383, 388, 394, 399, 404, 410, 415, 420, 425, 431, 436, 441, 446, 451, 457, 462, 467, 472, 477, 483, 488, 493, 498, 504, 509, 514, 519, 525, 530, 535, 540, 546, 551, 556, 561, 567, 572, 577, 582, 588, 593, 598, 603, 609, 614, 620, 625, 630, 635, 641, 646, 651, 657, 662, 667, 672, 677, 683, 688, 693, 699, 704, 709, 714, 720, 725, 730, 736, 741, 746, 751, 757, 762, 767, 772, 777, 783, 788, 793, 798, 804, 809, 814, 819, 825, 830, 835, 841, 846, 851, 857, 862, 867, 872, 878, 883, 888, 893, 899, 904, 909, 914, 920, 925, 931, 936, 941, 946, 952, 957, 962, 967, 973, 978, 983, 989, 994, 999, 1004, 1010, 1015, 1020, 1025, 1031, 1036, 1041, 1047, 1052, 1057, 1063, 1068, 1073, 1078, 1084, 1089, 1094, 1099, 1105, 1110, 1115, 1120, 1126, 1131, 1136, 1141, 1146, 1152, 1157, 1163, 1168, 1173, 1178, 1183, 1189, 1194, 1199, 1205, 1211, 1216, 1221, 1226, 1231, 1237, 1242, 1247, 1252, 1258, 1263, 1268, 1273, 1279, 1284, 1289, 1294, 1300, 1305, 1310, 1315, 1320, 1326, 1331, 1336, 1342, 1347, 1352, 1358, 1363, 1368, 1374, 1379, 1384, 1390, 1395, 1400, 1406, 1411, 1416, 1421, 1427, 1432, 1437, 1443, 1448, 1453, 1459, 1464, 1469, 1475, 1480, 1485, 1490, 1495, 1501, 1506, 1511, 1516, 1522, 1527, 1532, 1537, 1543, 1548, 1553, 1558, 1564, 1569, 1574, 1579, 1585, 1590, 1596, 1601, 1606, 1612, 1617, 1623, 1628, 1633, 1638, 1644, 1649, 1654, 1659, 1665, 1670, 1675, 1681, 1686, 1691, 1696, 1702, 1707, 1712, 1718, 1723, 1728, 1733, 1739, 1744, 1749, 1754, 1760, 1765, 1770, 1775, 1781, 1786, 1791, 1796, 1802, 1807], "datasets": [{"label": "服务内存 / Service MiB · s", "data": [1.79, 3.14, 86.33, 106.57, 115.17, 121.36, 127.07, 143.99, 160.32, 164.57, 164.59, 164.52, 166.6, 164.98, 168.79, 169.02, 167.84, 175.36, 175.03, 164.89, 168.41, 171.4, 172.11, 171.03, 173.34, 172.09, 173.1, 170.32, 173.6, 173.12, 174.76, 171.99, 180.86, 179.35, 180.87, 179.0, 178.86, 180.07, 178.59, 182.35, 181.12, 180.26, 178.44, 178.11, 182.8, 182.45, 181.56, 181.81, 179.77, 179.03, 182.1, 178.88, 182.71, 182.02, 179.46, 180.88, 183.45, 180.94, 184.67, 180.16, 181.95, 184.47, 182.45, 185.62, 183.02, 185.9, 185.59, 184.82, 185.7, 184.18, 185.7, 187.0, 191.08, 189.92, 187.55, 190.76, 188.75, 184.93, 190.81, 189.21, 191.85, 192.19, 190.63, 189.82, 191.16, 192.18, 191.71, 190.95, 193.98, 194.88, 189.57, 194.05, 191.74, 191.94, 192.64, 193.56, 190.3, 195.01, 191.47, 192.34, 192.16, 194.07, 193.73, 192.88, 193.41, 193.49, 193.56, 191.96, 196.13, 192.45, 193.05, 193.48, 193.76, 196.21, 195.09, 193.62, 192.87, 197.48, 192.07, 197.28, 198.17, 197.05, 197.58, 195.49, 199.48, 197.08, 194.91, 199.56, 199.12, 198.93, 199.86, 199.12, 198.41, 199.23, 199.86, 198.95, 199.25, 200.05, 200.46, 196.4, 201.42, 198.29, 199.24, 198.1, 202.31, 199.04, 203.09, 203.31, 203.17, 203.66, 203.68, 203.17, 203.68, 203.96, 204.89, 205.75, 204.49, 202.94, 204.39, 204.7, 203.64, 204.79, 204.61, 205.48, 206.69, 203.73, 206.44, 206.11, 206.32, 206.48, 205.59, 204.55, 206.15, 202.7, 204.47, 204.39, 202.69, 206.54, 206.03, 207.0, 206.42, 206.5, 208.2, 208.86, 207.58, 207.86, 208.82, 207.8, 206.54, 208.9, 207.41, 208.64, 208.7, 206.28, 207.55, 211.14, 205.07, 205.8, 208.78, 205.41, 212.36, 210.22, 210.59, 209.29, 207.27, 208.41, 210.21, 210.7, 209.26, 212.61, 210.71, 210.51, 212.71, 212.3, 210.63, 210.7, 212.57, 209.93, 212.03, 209.03, 210.07, 212.99, 209.45, 209.92, 212.05, 209.63, 210.83, 211.58, 210.92, 212.59, 211.17, 215.12, 216.28, 216.37, 214.97, 219.03, 218.79, 217.34, 216.29, 218.29, 215.89, 219.65, 217.3, 218.11, 217.79, 221.26, 218.96, 219.86, 219.61, 219.74, 218.28, 216.98, 219.42, 217.89, 219.74, 222.36, 223.26, 221.09, 222.55, 224.46, 222.83, 222.36, 224.05, 220.56, 221.82, 225.12, 225.18, 223.57, 223.86, 222.38, 222.72, 224.96, 224.46, 224.75, 224.26, 224.65, 225.21, 224.73, 224.97, 227.22, 222.98, 224.89, 226.52, 225.69, 228.34, 224.75, 223.42, 226.79, 223.85, 224.08, 227.54, 224.38, 225.29, 227.48, 227.22, 227.96, 226.9, 226.32, 228.71, 228.2, 226.25, 227.6, 226.91, 226.91, 227.83, 226.04, 225.75, 229.55, 227.4, 226.43, 228.75, 227.58, 228.93, 228.45, 230.15, 226.66, 227.7, 228.88, 229.49, 231.91, 230.66, 228.88, 230.68, 230.46, 232.89, 227.4, 230.38, 230.31, 229.94, 230.63, 230.0, 231.65, 229.14, 229.4, 231.25, 232.39, 230.79, 232.12, 229.95, 232.62, 232.71, 232.39, 231.69, 230.43, 43.6], "pointRadius": 0, "borderColor": "#2dd4bf", "backgroundColor": "#2dd4bf"}]}, "options": {"responsive": true, "maintainAspectRatio": false, "scales": {"y": {"beginAtZero": true}}}});

  new Chart(document.getElementById('phase67'), {"type": "bar", "data": {"labels": ["A · main", "B · 6.7", "B · 6.7", "A · main"], "datasets": [{"label": "去重每秒 / Unique per s", "data": [102.197, 94.666, 104.745, 96.653], "pointRadius": 0, "borderColor": "#2dd4bf", "backgroundColor": ["#60a5fa", "#2dd4bf", "#2dd4bf", "#60a5fa"]}]}, "options": {"responsive": true, "maintainAspectRatio": false, "scales": {"y": {"beginAtZero": true}}}});

  new Chart(document.getElementById('phase67660'), {"type": "bar", "data": {"labels": ["A · main", "B · 6.7"], "datasets": [{"label": "去重每秒 / Unique per s", "data": [115.189, 114.108], "pointRadius": 0, "borderColor": "#2dd4bf", "backgroundColor": ["#60a5fa", "#2dd4bf"]}]}, "options": {"responsive": true, "maintainAspectRatio": false, "scales": {"y": {"beginAtZero": true}}}});

  new Chart(document.getElementById('pr2main'), {
    type:'bar',data:{labels:['A · main','B · PR #2'],
      datasets:[{label:'去重每秒 / Unique per s',data:[114.104, 112.883],
        backgroundColor:['#60a5fa','#2dd4bf']}]},
    options:{responsive:true,maintainAspectRatio:false,scales:{y:{beginAtZero:true}}}
  });

  new Chart(document.getElementById('pr2hk'), {
    type:'bar',data:{labels:['R1 · A','R2 · B','R3 · B','R4 · A','660 · B','660 · A','1800 · B' ],
      datasets:[{label:'去重每秒 / Unique per s',data:[55.353, 59.712, 78.202, 70.975, 67.698, 57.574, 62.244],
        backgroundColor:['#60a5fa','#2dd4bf','#2dd4bf','#60a5fa','#2dd4bf','#60a5fa','#2dd4bf']}]},
    options:{responsive:true,maintainAspectRatio:false,scales:{y:{beginAtZero:true}}}
  });

  new Chart(document.getElementById('phase66rep'), {
    type:'bar',data:{labels:Array.from({length:29},(_,i)=>i+1),
      datasets:[{label:'B − A 每秒差 / Difference per s',data:[11.067, 33.267, 26.333, 11.067, -8.533, 6.2, -1.533, -10.8, 5.333, -5.933, 9.4, -4.467, 4.133, 4.2, -7.4, 2.6, 14.4, 8.333, 8.333, 0.6, 10.333, -9.6, -7.333, -0.4, -4.8, 8.067, -0.867, -1.467, 9.067],
        backgroundColor:ctx=>ctx.raw<0?'#60a5fa':'#2dd4bf'}]},
    options:{responsive:true,maintainAspectRatio:false,scales:{y:{beginAtZero:true}}}
  });

  new Chart(document.getElementById('phase66hk'), {
    type:'bar',data:{labels:['1','2','3','4','5','6','7','8','9','10'],
      datasets:[{label:'A 原调度 / Original per s',data:[43.467, 43.733, 43.467, 38.6, 48.733, 52.6, 55.333, 47.467, 65.667, 62.667],backgroundColor:'#60a5fa'},
        {label:'B 自适应 / Adaptive per s',data:[73.133, 54.933, 49.133, 56.0, 49.4, 66.8, 60.333, 62.0, 66.333, 70.133],backgroundColor:'#2dd4bf'}]},
    options:{responsive:true,maintainAspectRatio:false,scales:{y:{beginAtZero:true}}}
  });

  new Chart(document.getElementById('phase65hk'), {
    type:'bar',data:{labels:['A · R1','B · R2','B · R3','A · R4'],
      datasets:[{label:'唯一产出 / Unique per second',data:[53.836, 61.892, 60.369, 75.693],
        backgroundColor:['#60a5fa','#2dd4bf','#2dd4bf','#60a5fa']}]},
    options:{responsive:true,maintainAspectRatio:false,scales:{y:{beginAtZero:true}}}
  });

  new Chart(document.getElementById('phase64hk'), {
    type:'bar',data:{labels:['A · R1','B · R2','B · R3','A · R4'],
      datasets:[{label:'唯一产出 / Unique per second',data:[49.225, 46.173, 42.947, 63.776],
        backgroundColor:['#60a5fa','#2dd4bf','#2dd4bf','#60a5fa']}]},
    options:{responsive:true,maintainAspectRatio:false,scales:{y:{beginAtZero:true}}}
  });

  new Chart(document.getElementById('phase63hk'), {
    type:'bar',data:{labels:['入组 / Assigned','拒绝 / Denied','定时查询 / Timed','定时 TCP / TCP','定时成功 / Verified'], datasets:[{"label": "R1", "data": [19, 16, 0, 0, 0], "backgroundColor": "#2dd4bf"}, {"label": "R2", "data": [28, 21, 0, 0, 0], "backgroundColor": "#60a5fa"}, {"label": "R3", "data": [5, 0, 5, 0, 0], "backgroundColor": "#fbbf24"}, {"label": "R4", "data": [11, 0, 7, 1, 0], "backgroundColor": "#c084fc"}]},
    options:{indexAxis:'y',responsive:true,maintainAspectRatio:false,scales:{x:{beginAtZero:true,ticks:{precision:0}}}}
  });

  new Chart(document.getElementById('phase62day'), {
    type:'bar', data:{labels:["额外查询 / Lookups", "收到回复 / Replies", "可用 Peer / Usable", "未尝试 / Untried", "TCP", "校验成功 / Verified"], datasets:[{label:'次数 / Count', data:[3934, 3866, 2455, 1035, 1026, 50], backgroundColor:'#2dd4bf'}]},
    options:{indexAxis:'y',responsive:true,maintainAspectRatio:false,
      scales:{x:{beginAtZero:true,ticks:{precision:0}}},plugins:{legend:{display:false}}}
  });

  new Chart(document.getElementById('phase62LookupChart'), {
    type:'bar', data:{labels:["额外查询 / Lookups", "收到回复 / Replies", "可用 Peer / Usable", "未尝试 / Untried", "TCP", "校验成功 / Verified"], datasets:[{label:'次数 / Count', data:[1267, 1247, 784, 342, 330, 17], backgroundColor:'#2dd4bf'}]},
    options:{indexAxis:'y',responsive:true,maintainAspectRatio:false,
      scales:{x:{beginAtZero:true,ticks:{precision:0}}},plugins:{legend:{display:false}}}
  });

  const recoveryArms = [
    {label:'实验组 / Treatment', color:'#2dd4bf', recovered:[0,0,8,14,19,20], followed:[1,0,94,210,297,355]},
    {label:'对照组 / Control', color:'#fbbf24', recovered:[0,0,0,0,0,0], followed:[1,1,95,211,298,357]}
  ];
  new Chart(document.getElementById('phase61RecoveryRate'), {
    type: 'line',
    data: {labels:['0–4h','4–8h','8–12h','12–16h','16–20h','20–24h'],
      datasets: recoveryArms.map(a => ({label:a.label, borderColor:a.color, backgroundColor:a.color,
        data:a.followed.map((n,i) => n ? 100*a.recovered[i]/n : null), pointRadius:4}))},
    options: {responsive:true, maintainAspectRatio:false, interaction:{mode:'index',intersect:false},
      scales:{y:{beginAtZero:true, ticks:{callback:v=>v+'%'}}},
      plugins:{tooltip:{callbacks:{label:ctx=>{
        const a=recoveryArms[ctx.datasetIndex], i=ctx.dataIndex;
        return a.label+' '+a.recovered[i]+'/'+a.followed[i]+' ('+ctx.parsed.y.toFixed(2)+'%)';
      }}}}}
  });

  new Chart(document.getElementById('indexMilestoneChart'), {
    type: 'line',
    data: {
      labels: ['Original', 'v0.2.x Opt', 'b57dc31 / v0.2.12', 'Phase 1b-v2', 'Phase 2', 'Phase 2.5', 'Phase 3 Step 1', 'Phase 4', 'Phase 4.1', 'Phase 4.2', 'Phase 4.2b', 'Phase 4.3', 'Phase 6', 'Phase 6.1', 'Phase 6.2'],
      datasets: [
        {
          label: '30min (1800s)',
          data: [null, null, 22.12, 23.90, 46.66, 54.92, null, 117.95, 122.17, 124.82, 118.96, 121.53, null, 117.84, 116.73],
          borderColor: '#38bdf8',
          backgroundColor: 'rgba(56,189,248,0.18)',
          pointBackgroundColor: '#38bdf8',
          pointRadius: 4,
          borderWidth: 2.5,
          spanGaps: true,
          tension: 0.2,
          fill: false
        },
        {
          label: '4h (14400s)',
          data: [null, null, 12.83, null, 39.35, 50.91, 55.31, 66.66, 95.73, 90.69, 98.36, 99.51, null, null, null],
          borderColor: '#f59e0b',
          backgroundColor: 'rgba(245,158,11,0.18)',
          pointBackgroundColor: '#f59e0b',
          pointRadius: 4,
          borderWidth: 2.5,
          spanGaps: true,
          tension: 0.2,
          fill: false
        },
        {
          label: '120s (short run)',
          data: [2.16, 32.95, null, 37.57, 42.61, 50.06, 49.89, 101.42, 112.46, 104.66, 103.81, 104.44, 106.25, 87.54, 100.68],
          borderColor: '#34d399',
          backgroundColor: 'rgba(52,211,153,0.15)',
          pointBackgroundColor: '#34d399',
          pointRadius: 3.5,
          borderWidth: 2,
          borderDash: [5, 4],
          spanGaps: true,
          tension: 0.2,
          fill: false
        }
      ]
    },
    options: {
      responsive: true, maintainAspectRatio: false,
      interaction: { mode: 'index', intersect: false },
      plugins: { legend: { labels: { color: text } }, tooltip: { callbacks: { label: function (ctx) { return ctx.parsed.y === null ? null : ctx.dataset.label + ': ' + ctx.parsed.y.toFixed(2) + ' torrents/s'; } } } },
      scales: { x: { ticks: { color: text, maxRotation: 35 }, grid: { color: grid } }, y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } } }
    }
  });

  function movingAverage(samples, windowSecs) {
    const out = [];
    let left = 0;
    let sum = 0;
    for (let i = 0; i < samples.length; i++) {
      sum += samples[i].interval_torrents_per_sec;
      while (samples[i].elapsed_s - samples[left].elapsed_s > windowSecs) {
        sum -= samples[left].interval_torrents_per_sec;
        left++;
      }
      out.push({ x: +(samples[i].elapsed_s / 3600).toFixed(4), y: +(sum / (i - left + 1)).toFixed(2) });
    }
    return out;
  }

  function hourlyRates(samples, hours) {
    const totals = new Array(hours).fill(0);
    for (const s of samples) {
      const h = Math.min(hours - 1, Math.max(0, Math.floor(s.elapsed_s / 3600)));
      totals[h] += s.interval_torrents;
    }
    return totals.map(function (v) { return +(v / 3600).toFixed(2); });
  }

  async function fetchJson(url) {
    const resp = await fetch(url);
    if (!resp.ok) throw new Error('HTTP ' + resp.status + ' for ' + url);
    return resp.json();
  }

  (async function () {
    try {
      const [p2, p25, s1, p4, p41, p42b, p43] = await Promise.all([
        fetchJson('./data/phase2-4h.json'),
        fetchJson('./data/phase25-4h.json'),
        fetchJson('./data/step1-v6-4h.json'),
        fetchJson('./data/phase4-4h.json'),
        fetchJson('./data/phase41-4h.json'),
        fetchJson('./data/phase42b-4h.json'),
        fetchJson('./data/phase43-4h.json')
      ]);
      const p43Samples = p43.samples || [];
      const p42bSamples = p42b.samples || [];
      const p41Samples = p41.samples || [];
      const p4Samples = p4.samples || [];
      const s1Samples = s1.samples || [];
      const p25Samples = p25.samples || [];
      const p2Samples = p2.samples || [];
      new Chart(document.getElementById('indexLong4hChart'), {
        type: 'line',
        data: {
          datasets: [
            {
              label: 'Phase 4.3 passive get_peers+Stage G (avg 99.51/s, 15m MA)',
              data: movingAverage(p43Samples, 900),
              borderColor: '#f59e0b',
              backgroundColor: 'rgba(245,158,11,0.16)',
              borderWidth: 3,
              pointRadius: 0,
              tension: 0.2,
              fill: false
            },
            {
              label: 'Phase 4.3 (1m raw)',
              data: p43Samples.map(function (s) { return { x: +(s.elapsed_s / 3600).toFixed(4), y: s.interval_torrents_per_sec }; }),
              borderColor: 'rgba(245,158,11,0.22)',
              borderWidth: 1,
              pointRadius: 0,
              tension: 0,
              fill: false
            },
            {
              label: 'Phase 4.2b 100ms+15m cooldown (avg 98.36/s, 15m MA)',
              data: movingAverage(p42bSamples, 900),
              borderColor: '#22d3ee',
              backgroundColor: 'rgba(34,211,238,0.16)',
              borderWidth: 2.2,
              pointRadius: 0,
              tension: 0.2,
              fill: false
            },
            {
              label: 'Phase 4.1 anti-decay (avg 95.73/s, 15m MA)',
              data: movingAverage(p41Samples, 900),
              borderColor: '#a78bfa',
              backgroundColor: 'rgba(167,139,250,0.16)',
              borderWidth: 2.2,
              pointRadius: 0,
              tension: 0.2,
              fill: false
            },
            {
              label: 'Phase 4 4-layer control (avg 66.66/s, 15m MA)',
              data: movingAverage(p4Samples, 900),
              borderColor: '#f472b6',
              backgroundColor: 'rgba(244,114,182,0.16)',
              borderWidth: 2.2,
              pointRadius: 0,
              tension: 0.2,
              fill: false
            },
            {
              label: 'Phase 3 Step 1 IPv6+gp2s (avg 55.31/s, 15m MA)',
              data: movingAverage(s1Samples, 900),
              borderColor: '#34d399',
              backgroundColor: 'rgba(52,211,153,0.15)',
              borderWidth: 2,
              pointRadius: 0,
              tension: 0.2,
              fill: false
            },
            {
              label: 'Phase 2.5 (avg 50.91/s, 15m MA)',
              data: movingAverage(p25Samples, 900),
              borderColor: '#38bdf8',
              backgroundColor: 'rgba(56,189,248,0.15)',
              borderWidth: 2,
              pointRadius: 0,
              tension: 0.2,
              fill: false
            },
            {
              label: 'Phase 2 (avg 39.35/s, 15m MA)',
              data: movingAverage(p2Samples, 900),
              borderColor: '#fbbf24',
              backgroundColor: 'rgba(251,191,36,0.15)',
              borderWidth: 2,
              pointRadius: 0,
              tension: 0.2,
              fill: false
            }
          ]
        },
        options: {
          responsive: true, maintainAspectRatio: false,
          animation: false,
          interaction: { mode: 'nearest', axis: 'x', intersect: false },
          plugins: {
            legend: { labels: { color: text } },
            tooltip: {
              callbacks: {
                title: function (items) { return 'Elapsed ' + Number(items[0].parsed.x).toFixed(2) + ' h'; },
                label: function (ctx) { return ctx.dataset.label + ': ' + Number(ctx.parsed.y).toFixed(2) + ' torrents/s'; }
              }
            }
          },
          scales: {
            x: { type: 'linear', min: 0, max: 4, title: { display: true, text: 'Time (hours)', color: text }, ticks: { color: text, stepSize: 0.5 }, grid: { color: grid } },
            y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } }
          }
        }
      });
    } catch (err) {
      console.error('index 4h chart load failed', err);
    }
  })();

  (async function () {
    try {
      const runs = await fetchJson('./data/yield-24h.json');
      const rows = runs.phase6.snapshots;
      function rates(key) {
        return rows.map(function (row, i) {
          const prev = rows[i - 1];
          const count = row[key] - (prev ? prev[key] : 0);
          const elapsed = row.elapsed_s - (prev ? prev.elapsed_s : 0);
          return Math.round(100 * count / elapsed) / 100;
        });
      }
      new Chart(document.getElementById('indexYieldChart'), {
        type: 'line',
        data: {
          labels: rows.map(row => 'h' + row.hour),
          datasets: [
            {label: '新增种子 / Unique per second', data: rates('unique_torrents'), borderColor: '#34d399'},
            {label: '完成任务 / Completions per second', data: rates('metadata_processed'), borderColor: '#38bdf8'}
          ]
        },
        options: {
          responsive: true, maintainAspectRatio: false,
          interaction: { mode: 'index', intersect: false },
          scales: { y: { beginAtZero: true } }
        }
      });
    } catch (err) {
      console.error('Yield chart load failed', err);
    }
  })();

  (async function () {
    try {
      const [phase6, p43_24h, p2_24h, base24h] = await Promise.all([
        fetchJson('./data/phase6.json'),
        fetchJson('./data/phase43-24h.json'),
        fetchJson('./data/phase2-24h.json'),
        fetchJson('./data/long24h.json')
      ]);
      const labels = Array.from({ length: 24 }, function (_, i) { return 'h' + String(i).padStart(2, '0'); });
      const hours = phase6.runs['24h'].hourly;
      new Chart(document.getElementById('indexRecoveryChart'), {
        type: 'line',
        data: {
          labels: labels,
          datasets: [{
            label: '累计候选 / Cumulative blocked hashes',
            data: hours.map(h => h.cumulative.recovery_blocked),
            borderColor: '#e879f9',
            pointRadius: 3
          }]
        },
        options: {
          responsive: true, maintainAspectRatio: false,
          scales: { y: { beginAtZero: true, ticks: { precision: 0 } } }
        }
      });
      new Chart(document.getElementById('indexLong24hChart'), {
        type: 'line',
        data: {
          labels: labels,
          datasets: [
            {
              label: 'Phase 6 24h (avg 31.42/s, 2.71M unique)',
              data: hours.map(h => h.rate),
              borderColor: '#e879f9',
              borderWidth: 2.5,
              pointRadius: 3,
              fill: false
            },
            {
              label: 'Phase 4.3 24h (avg 31.17/s, 2.69M unique)',
              data: (p43_24h.hourly || []).map(function (h) { return h.rate; }),
              borderColor: '#34d399',
              backgroundColor: 'rgba(52,211,153,0.16)',
              pointBackgroundColor: '#34d399',
              pointRadius: 3.5,
              borderWidth: 2.8,
              tension: 0.2,
              fill: false
            },
            {
              label: 'Phase 2 24h (avg 19.75/s, 1.71M unique)',
              data: hourlyRates(p2_24h.samples || [], 24),
              borderColor: '#38bdf8',
              backgroundColor: 'rgba(56,189,248,0.16)',
              pointBackgroundColor: '#38bdf8',
              pointRadius: 3,
              borderWidth: 2.2,
              tension: 0.2,
              fill: false
            },
            {
              label: 'v0.2.9 baseline 24h (avg 6.78/s, 586k unique)',
              data: hourlyRates(base24h.samples || [], 24),
              borderColor: '#f87171',
              backgroundColor: 'rgba(248,113,113,0.15)',
              pointBackgroundColor: '#f87171',
              pointRadius: 2.5,
              borderWidth: 2,
              borderDash: [5, 4],
              tension: 0.2,
              fill: false
            }
          ]
        },
        options: {
          responsive: true, maintainAspectRatio: false,
          interaction: { mode: 'index', intersect: false },
          plugins: {
            legend: { labels: { color: text } },
            tooltip: {
              callbacks: {
                title: function (items) { return items[0].label; },
                label: function (ctx) { return ctx.dataset.label + ': ' + Number(ctx.parsed.y).toFixed(2) + ' torrents/s'; }
              }
            }
          },
          scales: {
            x: { title: { display: true, text: 'Hour', color: text }, ticks: { color: text, maxRotation: 45 }, grid: { color: grid } },
            y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } }
          }
        }
      });
    } catch (err) {
      console.error('index 24h chart load failed', err);
    }
  })();
})();
</script>

## Repository / 仓库

- [GitHub Repository](https://github.com/dhtrawl/dhtrawl-core)
- [Upstream bitmagnet](https://github.com/bitmagnet-io/bitmagnet)
- [bitmagnet FAQ](https://bitmagnet.io/faq.html)

---

_docs published to GitHub Pages via GitHub Actions_
