"""Read-only scheduler status, including any earlier run holding the shared lock."""
import fcntl
import json
from pathlib import Path

root = Path("/var/lib/dhtrawl-lab")
lock = Path("/var/tmp/dhtrawl-bench.lock")
with lock.open("rb") as handle:
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        busy=False
    except BlockingIOError:
        busy=True
print("host benchmark lock:", "busy" if busy else "free")
print("new runs:", "paused" if (root/"PAUSE").exists() else "enabled")
folders=sorted((root/"runs").glob("*/meta.json"))
print("framework runs:",len(folders))
if folders:
    folder=folders[-1].parent
    print("latest:",folder.name)
    print((folder/"meta.json").read_text())
    if (folder/"schedule.json").exists(): print((folder/"schedule.json").read_text())
    else:
        print("started; finalization pending")
    print("public copy and private backup:", "acknowledged" if (folder/"backed-up").exists() else "pending")
