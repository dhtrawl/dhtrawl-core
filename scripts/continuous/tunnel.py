"""Open an SSH stdio tunnel, optionally through a configured HTTP CONNECT proxy."""
import argparse
import os
import socket
import sys
import threading


def connect(host, port, proxy, mss):
    endpoint = tuple(proxy.rsplit(":", 1)) if proxy else (host, port)
    addresses = socket.getaddrinfo(endpoint[0], int(endpoint[1]), type=socket.SOCK_STREAM)
    for family, kind, proto, _, addr in addresses:
        stream = socket.socket(family, kind, proto)
        stream.settimeout(12)
        try:
            if mss:
                stream.setsockopt(socket.IPPROTO_TCP, socket.TCP_MAXSEG, mss)
            stream.connect(addr)
            break
        except OSError:
            stream.close()
    else:
        raise OSError("configured endpoint unreachable")
    if proxy:
        authority = f"[{host}]:{port}" if ":" in host else f"{host}:{port}"
        stream.sendall(f"CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n".encode("ascii"))
        header = bytearray()
        while not header.endswith(b"\r\n\r\n"):
            part = stream.recv(1)
            if not part or len(header) > 16384:
                raise OSError("invalid proxy response")
            header.extend(part)
        if header.split(b"\r\n",1)[0].split()[1:2] != [b"200"]:
            raise OSError("proxy declined CONNECT")
    stream.settimeout(None)
    return stream


def relay(stream):
    def send():
        try:
            while buf := os.read(0, 65536):
                stream.sendall(buf)
            stream.shutdown(socket.SHUT_WR)
        except OSError:
            pass
    threading.Thread(target=send, daemon=True).start()
    while buf := stream.recv(65536):
        sys.stdout.buffer.write(buf)
        sys.stdout.buffer.flush()


if __name__ == "__main__":
    p=argparse.ArgumentParser()
    p.add_argument("host")
    p.add_argument("port", type=int)
    p.add_argument("--http")
    p.add_argument("--mss",type=int,default=0)
    args=p.parse_args()
    with connect(args.host,args.port,args.http,args.mss) as stream:
        relay(stream)
