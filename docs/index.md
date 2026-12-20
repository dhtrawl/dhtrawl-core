# dhtrawl Documentation

High-performance Rust DHT crawler and raw data core: DHT crawler, BEP 9 metadata fetching, PostgreSQL raw data storage, basic REST API, and standalone Web UI with out-of-process plugins.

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
- [Core API 契约（简体中文）](./contracts/core-api.md) — REST `/api/v1`、认证、搜索、状态与插件发现接口
- [Core API Contract (English)](./contracts/core-api.en.md) — REST `/api/v1`, auth, search, status and plugin discovery endpoints
- [插件契约（简体中文）](./contracts/plugin.md) — 进程外插件、清单发现、路由、只读数据访问
- [Plugin Contract (English)](./contracts/plugin.en.md) — out-of-process plugins, manifest discovery, routing, read-only data access
- [OpenAPI v1](./contracts/openapi.v1.yaml) — core REST API machine-readable specification
- [Plugin Manifest JSON Schema](./contracts/plugin-manifest.schema.json) — plugin manifest v1 schema

## 性能测试与优化 / Benchmarks & Optimization

- [性能测试（简体中文）](./benchmark.md) — 真实 DHT 测试条件、标准命令、120s、660s 与 5 小时长跑结果、公开数据对比
- [Performance Testing (English)](./benchmark.en.md) — real-DHT test conditions, standard commands, 120s, 660s and 5-hour long-run results, public data comparison
- [优化历程与测试脚本（简体中文）](./optimization-history.md) — 优化里程碑、无效/回退方向、bench/观测脚本用法
- [Optimization History & Benchmark Scripts (English)](./optimization-history.en.md) — optimization milestones, ineffective/rollback directions, bench and observation script usage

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

<div class="chart-grid" markdown="0">
  <div class="chart-card wide">
    <h3>优化里程碑 / Optimization milestones (torrents/s)</h3>
    <div class="chart-box"><canvas id="indexMilestoneChart"></canvas></div>
    <p class="chart-note">2.16 → 55.31 torrents/s (4h dual-stack IPv6 + 2s get_peers) on 1 vCPU / 512 MiB; details in benchmark docs.</p>
  </div>
  <div class="chart-card wide">
    <h3>660s 长跑修复前后 / 660s long-run before vs after (torrents/s)</h3>
    <div class="chart-box"><canvas id="indexLongrunChart"></canvas></div>
    <p class="chart-note">Before fix fell to 7.4 torrents/s; within the 660s window after fix stayed at 22–28 torrents/s; see the 5-hour result below for longer-term decay.</p>
  </div>
  <div class="chart-card wide">
    <h3>5 小时长跑：每 5 分钟平均吞吐 / 5-hour run: 5-minute average (torrents/s)</h3>
    <div class="chart-box"><canvas id="indexLong5hChart"></canvas></div>
    <p class="chart-note">210,421 unique torrents / 5h = 11.69 torrents/s (701/min); gradual decay from duplicate hash saturation, not sampling starvation.</p>
  </div>
</div>
<script src="https://cdn.jsdelivr.net/npm/chart.js"></script>
<script>
(function () {
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';
  new Chart(document.getElementById('indexMilestoneChart'), {
    type: 'line',
    data: {
      labels: ['2.16 original','5.74 send_hash/concurrency','6.18 sample semaphore/dedup','13.44 full concurrency','17.00 concurrency 850','17.45 peer filter','19.61 cache/sample/NODES_K320','23.87 metadata retry','28.13 UDP rcvbuf 8MB','31.25 NODES_K640','32.95 120s run','46.66 Phase 2 30m','54.92 Phase 2.5 30m','50.91 Phase 2.5 4h','55.31 Phase 3 Step 1 4h'],
      datasets: [{ label: 'torrents/s', data: [2.16,5.74,6.18,13.44,17.00,17.45,19.61,23.87,28.13,31.25,32.95,46.66,54.92,50.91,55.31], borderColor: '#38bdf8', backgroundColor: 'rgba(56,189,248,0.18)', pointBackgroundColor: '#38bdf8', pointRadius: 4, tension: 0.25, fill: false }]
    },
    options: {
      responsive: true, maintainAspectRatio: false,
      plugins: { legend: { labels: { color: text } }, tooltip: { callbacks: { label: function (ctx) { return ctx.parsed.y.toFixed(2) + ' torrents/s'; } } } },
      scales: { x: { ticks: { color: text, maxRotation: 45 }, grid: { color: grid } }, y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } } }
    }
  });
  new Chart(document.getElementById('indexLongrunChart'), {
    type: 'line',
    data: {
      labels: ['60s','120s','180s','240s','300s','360s','420s','480s','540s','600s'],
      datasets: [
        { label: 'Before fix', data: [31.5,33.1,32.0,22.1,19.9,13.2,11.9,11.0,10.0,7.4], borderColor: '#f87171', backgroundColor: 'rgba(248,113,113,0.15)', pointBackgroundColor: '#f87171', pointRadius: 3, tension: 0.25, fill: false },
        { label: 'After fix', data: [29.8,31.7,38.7,30.6,29.4,27.4,27.3,22.7,23.2,27.7], borderColor: '#34d399', backgroundColor: 'rgba(52,211,153,0.15)', pointBackgroundColor: '#34d399', pointRadius: 3, tension: 0.25, fill: false }
      ]
    },
    options: {
      responsive: true, maintainAspectRatio: false,
      plugins: { legend: { labels: { color: text } }, tooltip: { callbacks: { label: function (ctx) { return ctx.dataset.label + ': ' + ctx.parsed.y.toFixed(1) + ' torrents/s'; } } } },
      scales: { x: { title: { display: true, text: 'Bucket', color: text }, ticks: { color: text }, grid: { color: grid } }, y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } } }
    }
  });
  new Chart(document.getElementById('indexLong5hChart'), {
    type: 'line',
    data: {
      datasets: [{
        label: 'torrents/s (5-minute average)',
        data: [34.3,36.5,18.4,18.0,14.7,11.7,14.5,15.6,15.1,12.2,11.2,13.4,13.2,12.1,12.7,11.1,12.5,12.1,11.1,12.0,10.9,10.8,10.8,11.5,10.8,10.2,11.8,11.0,10.6,10.7,10.1,11.0,10.5,9.8,9.8,9.2,9.6,9.5,11.1,9.9,10.4,8.8,9.8,9.2,10.5,9.5,9.1,7.6,9.7,10.1,8.2,9.5,7.3,9.1,8.7,8.6,8.9,8.7,8.7,7.0].map(function (v, i) { return { x: (i + 1) * 5, y: v }; }),
        borderColor: '#fbbf24',
        backgroundColor: 'rgba(251,191,36,0.15)',
        pointBackgroundColor: '#fbbf24',
        pointRadius: 1.5,
        borderWidth: 2,
        tension: 0.2,
        fill: false
      }]
    },
    options: {
      responsive: true, maintainAspectRatio: false,
      plugins: { legend: { labels: { color: text } }, tooltip: { callbacks: { title: function (items) { return 'Minute ' + items[0].parsed.x; }, label: function (ctx) { return ctx.parsed.y.toFixed(2) + ' torrents/s'; } } } },
      scales: { x: { type: 'linear', min: 0, max: 300, title: { display: true, text: 'Time (minutes)', color: text }, ticks: { color: text, stepSize: 30 }, grid: { color: grid } }, y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } } }
    }
  });
})();
</script>

## Repository / 仓库

- [GitHub Repository](https://github.com/zerokaze420/bitmagnet-rs)
- [Upstream bitmagnet](https://github.com/bitmagnet-io/bitmagnet)
- [bitmagnet FAQ](https://bitmagnet.io/faq.html)

---

_docs published to GitHub Pages via GitHub Actions_
