# Continuous public DHT measurements

A system timer tries the next experiment every minute on the designated benchmark host. The existing exclusive file lock covers crawling and compression. A dedicated account runs the crawler. A second machine checks every ten minutes for finished and interrupted runs, verifies private backups, and pushes aggregate measurements to both repositories. Both timers operate independently of the Agent.

## Experiment plan

The pinned Phase 6.9 binary runs with the experiment disabled for baseline and with `--revisit-budget-trial` for treatment. Each profile completes two 120-second checks, 660 seconds and 30 minutes. The 30-minute floor is 22.12 unique/s. A failed gate blocks long runs pending review and the applicable source revert. Each cycle measures both profiles for five hours and for 24 hours. The following cycle reverses their order. Every process starts with a fresh deduplication cache. Date and time can affect sequential comparisons. The candidate also exports its internal paired blocks.

The collector uses differences between saved counters nearest the hour boundaries to report unique/s, new hashes/s and new share. Compare later hours at matched duration, configuration and binary. New hypotheses can be added as profiles. Qualification and coverage drive the schedule. The configuration hash changes when the plan or the pinned artifact changes.

## Operations

- Run `sudo python3 /opt/dhtrawl-lab/status.py` on the benchmark host. Use `systemctl list-timers dhtrawl-lab.timer` and `journalctl -u dhtrawl-lab.service` for scheduling and diagnostics.
- Create `/var/lib/dhtrawl-lab/PAUSE` to finish the current run and pause future work. Remove it to resume. Disable future scheduling with `sudo systemctl disable --now dhtrawl-lab.timer`.
- Each run has a UTC identifier under `/var/lib/dhtrawl-lab/runs`. The manifest captures the host, boot ID, binary digest, commit, arguments and timestamps. Interruptions preserve complete windows. A low disk reserve defers new runs. An emergency shortage sends SIGINT to the current child. After three consecutive interruptions, inspect the cause before revising the plan. For a proven irreversible performance decline, pause future work, verify process.json, executable, manifest and boot ID before signaling only the identified child, and document the cause.
- On the archive machine, inspect `systemctl --user list-timers dhtrawl-lab-collect.timer` and `journalctl --user -u dhtrawl-lab-collect.service`. Private compressed raw files under `~/.local/share/dhtrawl-lab/private/<id>/` may contain resource identifiers. Only after all hashes match and both pushes succeed does the collector remove that run's compressed copies from the benchmark host. Its checksum manifest, scheduling record and numerical result remain there. The archive volume must grow with history. Configure its location in collector.json. Offline periods accumulate pending runs until the disk reserve is reached.
- Build new candidates on the build machine. Pin their commit, artifact and flags in `/etc/dhtrawl-lab/plan.json`, retaining previous binaries for reproduction. Use `bash install-host.sh /path/to/tested-bench` on the benchmark host and `bash install-collector.sh` as the authorized archive user. Enable user lingering on that machine for operation after logout. Run offline tests with `python3 -B -m unittest discover -p 'test*.py'`.
- The [continuous archive](https://dhtrawl.github.io/page/continuous/) lists completed and interrupted runs, with hourly curves and downloadable numeric windows.

The local timer pulls again ten minutes after the previous attempt ends. It tries the last successful route first, then the configured direct, local HTTP CONNECT and SSH jump paths on transport failures. Each connection verifies the SSH host key and benchmark hostname. Edit `routes` in `~/.local/share/dhtrawl-lab/collector.json` to change authorized nodes. Jump hosts require unattended authentication. The adjacent `route.json` records the last successful collection time and route. With `import_phase69` enabled, the collector also saves the experiment progress log and completed raw files with their SHA-256 manifests. Run `bash install-collector.sh --provision-host` to install the pinned benchmark bundle on the first successful connection and check its timer.

The archive reads the Phase 6.9 stage list from the Pages repository. Verified stages include window counters, experiment blocks and source hashes. The dashboard distinguishes the latest observed start from a verified completion.

When Phase 6.9 metrics exceed the Pages size threshold, publication uses gzip with a round-trip check. The dashboard verifies the decoded size and SHA-256 before display.
