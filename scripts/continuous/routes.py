"""Use one authenticated SSH master for a batch; retry alternate paths on failure."""
from datetime import datetime, timezone
import contextlib
import json
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

OPTIONS = ["-o","BatchMode=yes","-o","StrictHostKeyChecking=yes","-o","ConnectTimeout=12",
           "-o","ServerAliveInterval=8","-o","ServerAliveCountMax=3","-o","ForwardAgent=no",
           "-o","ForwardX11=no","-o","ControlPersist=no"]
TUNNEL = str(Path(__file__).with_name("tunnel.py"))


def proxy_command(route):
    target = ["%h", "%p"]
    http = route.get("http")
    if route.get("jump"):
        jump = ["ssh", *OPTIONS]
        if http:
            # Escape the nested SSH substitutions when evaluated by the outer SSH.
            inner = shlex.join([sys.executable,TUNNEL,"--http",http,"%%h","%%p"])
            jump += ["-o","ProxyCommand=" + inner]
        jump += ["-W","[%h]:%p","-p",str(route.get("jump_port",22)),route["jump"]]
        return shlex.join(jump)
    if http or route.get("mss"):
        command = [sys.executable, TUNNEL]
        if http: command += ["--http",http]
        if route.get("mss"): command += ["--mss",str(route["mss"])]
        return shlex.join(command + target)
    return None


@contextlib.contextmanager
def connection(config, route):
    with tempfile.TemporaryDirectory(prefix="dht-sync-") as folder:
        ctl=str(Path(folder)/"ctl")
        dest=["-p",str(config["port"]),config["host"]]
        start=["ssh",*OPTIONS,"-M","-S",ctl,"-fN"]
        proxy=proxy_command(route)
        if proxy: start+=["-o","ProxyCommand="+proxy]
        try:
            subprocess.run(start+dest, check=True,timeout=28,stdout=subprocess.DEVNULL)
            client=["ssh",*OPTIONS,"-S",ctl,"-o","ProxyCommand=false",*dest]
            actual=subprocess.check_output(client+["hostname"],text=True,timeout=15).strip()
            if actual != config["expected_hostname"]:
                raise RuntimeError("unexpected benchmark hostname")
            yield client
        finally:
            if Path(ctl).exists():
                subprocess.run(["ssh","-S",ctl,"-O","exit",*dest],stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL,timeout=8)


def try_routes(config, action):
    state=Path(config["backup"]).parent/"route.json"
    last=json.loads(state.read_text())["last"] if state.exists() else None
    routes=sorted(config["routes"],key=lambda route:route["name"]!=last)
    for route in routes:
        try:
            with connection(config,route) as client:
                print("connected via",route["name"],flush=True)
                action(client)
            state.write_text(json.dumps({"last":route["name"], "finished":datetime.now(timezone.utc).isoformat()}))
            return
        except (subprocess.TimeoutExpired,subprocess.CalledProcessError) as error:
            # Git publication uses the archive host network. Only SSH transport
            # failures should trigger a change of path to the benchmark host.
            if error.cmd[0] != "ssh" or (isinstance(error, subprocess.CalledProcessError) and error.returncode != 255):
                raise
            print("path failed:",route["name"],flush=True)
    raise ConnectionError("all configured benchmark routes failed; timer will retry")
