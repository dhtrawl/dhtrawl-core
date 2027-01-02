# 无人值守公网 DHT 测试

测试机的 systemd 定时器每分钟尝试领取下一轮任务。它和现有 6.9 试验使用同一个文件锁，整个测试及压缩过程持有锁。实际抓取进程使用专用账号。归档机每十分钟拉取已完成或中断的轮次，Git 写入凭据保留在归档机。两台机器均可在 Agent 离线时工作。

## 默认试验计划

`plan.json` 固定主机、二进制 SHA-256、提交、并发倍率和采样间隔。使用同一个 6.9 二进制，基线关闭实验开关，另一组打开 `--revisit-budget-trial`。每组依次取得两次 120 秒、一次 660 秒和一次 30 分钟记录。30 分钟均速至少 22.12 条/秒才进入长期循环。低于门槛时保留记录并阻止进入长测，由维护者复核代码回退。每轮 5 小时和 24 小时均跑两种配置，下一周期颠倒顺序。每次冷启动使用独立去重表，顺序对照受公网时段差异影响。6.9 的轮内随机窗口另外记录。

哈希发现份额、每秒新增、每秒去重按最接近整点的两个完整窗口的计数差计算。缺少完整小时的短测仍可下载逐窗口记录。关注同长、同配置、同二进制记录的后半程曲线。实验结果用于后续人工提出和验证策略，框架依据实测资格和均衡覆盖安排任务。

## 运维

- 测试机运行 `sudo python3 /opt/dhtrawl-lab/status.py` 查看锁、最新轮次和备份确认。也可用 `systemctl list-timers dhtrawl-lab.timer` 和 `journalctl -u dhtrawl-lab.service`。
- 在测试机执行 `sudo touch /var/lib/dhtrawl-lab/PAUSE`，本轮正常结束后暂停新任务。移除该文件后自动继续。关闭未来调度可执行 `sudo systemctl disable --now dhtrawl-lab.timer`。
- 原始记录在测试机 `/var/lib/dhtrawl-lab/runs/<UTC时间-编号>/`。保留退出码、启动参数、启动时间、系统启动编号、摘要、窗口、错误日志和校验和。可用空间不足时等待，运行中触及紧急空间底线时向本轮子进程发送 SIGINT，保留部分窗口。意外重启后不将未验证的轮次计作完成。连续三次中断时暂停该计划，检查日志并修正原因。
- 达到仓库规定的可证实持续退化条件时，先设置 PAUSE，根据 meta.json、process.json、进程可执行文件及系统启动编号核对目标，向该子进程发送 SIGINT，并记录原因。单次波动或平均速度自然下降不触发提前结束。
- 归档机使用 `systemctl --user list-timers dhtrawl-lab-collect.timer`，查看日志使用 `journalctl --user -u dhtrawl-lab-collect.service`。默认私有备份在 `~/.local/share/dhtrawl-lab/private/<编号>/`，压缩原始文件可能包含资源标识，仅限私有存储。仅在本机所有文件校验通过且两个仓库推送成功后清除测试机上该轮的三个压缩副本。测试机保留结果、计划记录和校验和。归档机离线时测试机可继续积压，直到空间保护生效。
- 归档机的 `collector.json` 可将备份目录指向更大的卷。完整历史长期保存在该卷，容量需随记录增长。发布重试沿用相同运行编号，独立 clone 用于自动推送。
- 添加配置时先在构建机编译，核实提交和二进制摘要，在测试机部署新文件并更新 `/etc/dhtrawl-lab/plan.json`。修改计划后生成新的配置指纹并重新取得资格数据。保留旧二进制以便复现。
- [持续测试页面](https://dhtrawl.github.io/page/continuous/) 展示已发布的完整及中断轮次，每轮链接包含数值窗口、实验分组和小时统计。网络端点和资源名称仅在私有记录中。
- 安装测试端时由有权限的管理员在此目录运行 `bash install-host.sh /path/to/tested-bench`；归档端使用有 SSH 访问和两个 Git 仓库推送权限的账号运行 `bash install-collector.sh`，保持用户定时器可在登出后运行。离线验证使用 `python3 -B -m unittest discover -p 'test*.py'`。

本机定时器在上一轮归档结束十分钟后再拉取。它优先复用上次成功的线路，连接故障时依次尝试配置中的直连、本地 HTTP CONNECT 代理和 SSH 跳板。每条线路都校验 SSH 主机密钥和测试机主机名。可在 `~/.local/share/dhtrawl-lab/collector.json` 的 `routes` 中调整已授权节点，跳板须支持免交互认证。最近一次成功归档的时间和线路见同目录的 `route.json`。启用 `import_phase69` 后也会保存该实验的进度日志和已完成各轮的原始文件及 SHA-256。使用 `bash install-collector.sh --provision-host` 可让首次成功连接时安装固定版本的测试端并检查其定时器。

归档程序和页面共同读取 Pages 仓库中的 Phase 6.9 轮次配置。页面展示逐窗口计数、实验分组和原始文件摘要，并区分最近一次观测到的启动和已经校验的完成记录。

单份 Phase 6.9 指标超过 Pages 配置的大小门槛时使用 gzip；上传前解压比对，页面读取后再次核对未压缩字节数及 SHA-256。
