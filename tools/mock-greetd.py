#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: GPL-3.0-or-later

"""A stand-in for greetd, to try the greeter without a login manager.

Usage: mock-greetd.py SOCKET_PATH

It speaks greetd's protocol on SOCKET_PATH, accepts the password "good" for any
user, refuses all others, and prints every request. Point the greeter at it with
GREETD_SOCK=SOCKET_PATH. It does not start sessions.
"""
import json, os, socket, struct, sys

path = sys.argv[1]
if os.path.exists(path):
    os.unlink(path)
srv = socket.socket(socket.AF_UNIX)
srv.bind(path)
srv.listen(4)

def recv(conn):
    head = conn.recv(4)
    if len(head) < 4:
        return None
    (n,) = struct.unpack("=I", head)
    data = b""
    while len(data) < n:
        data += conn.recv(n - len(data))
    return json.loads(data)

def send(conn, obj):
    data = json.dumps(obj).encode()
    conn.sendall(struct.pack("=I", len(data)) + data)

while True:
    conn, _ = srv.accept()
    print("client connected", flush=True)
    while True:
        req = recv(conn)
        if req is None:
            break
        print("request", req, flush=True)
        t = req["type"]
        if t == "create_session":
            send(conn, {"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password: "})
        elif t == "post_auth_message_response":
            if req.get("response") == "good":
                send(conn, {"type": "success"})
            else:
                send(conn, {"type": "error", "error_type": "auth_error", "description": "Authentication failed"})
        elif t == "start_session":
            send(conn, {"type": "success"})
        elif t == "cancel_session":
            send(conn, {"type": "success"})
        else:
            send(conn, {"type": "error", "error_type": "error", "description": "unknown"})
    print("client gone", flush=True)
