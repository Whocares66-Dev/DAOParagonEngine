"""A minimal client for the ghidra-dao MCP server (streamable HTTP at 127.0.0.1:8090/mcp).

Used by the orchestrator to get facts deterministically (a function's code and its callees), so no agent decides
what exists. Read-only tools only."""
import json
import urllib.request

URL = "http://127.0.0.1:8090/mcp"


class Ghidra:
    def __init__(self, url=URL):
        self.url = url
        self.session = None
        self.next_id = 1
        self._initialize()

    def _post(self, payload):
        data = json.dumps(payload).encode("utf-8")
        headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        req = urllib.request.Request(self.url, data=data, headers=headers, method="POST")
        with urllib.request.urlopen(req, timeout=300) as resp:
            sid = resp.headers.get("Mcp-Session-Id")
            if sid:
                self.session = sid
            body = resp.read().decode("utf-8")
            ctype = resp.headers.get("Content-Type", "")
        if not body.strip():
            return None
        if "text/event-stream" in ctype:
            last = None
            for line in body.splitlines():
                if line.startswith("data:"):
                    last = json.loads(line[5:].strip())
            return last
        return json.loads(body)

    def _initialize(self):
        self._post({"jsonrpc": "2.0", "id": self._id(), "method": "initialize",
                    "params": {"protocolVersion": "2025-03-26", "capabilities": {},
                               "clientInfo": {"name": "pa2-chain", "version": "0.1"}}})
        self._post({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def _id(self):
        self.next_id += 1
        return self.next_id

    def tools(self):
        r = self._post({"jsonrpc": "2.0", "id": self._id(), "method": "tools/list"})
        return [t["name"] for t in r["result"]["tools"]]

    def call(self, name, **args):
        r = self._post({"jsonrpc": "2.0", "id": self._id(), "method": "tools/call",
                        "params": {"name": name, "arguments": args}})
        if "error" in r:
            raise RuntimeError(r["error"])
        parts = r["result"].get("content", [])
        text = "".join(p.get("text", "") for p in parts if p.get("type") == "text")
        if text.startswith("Task submitted for async execution."):
            task = text.split("Task ID:")[1].split()[0]
            return self._await(task)
        return text

    def _await(self, task):
        import time
        while True:
            time.sleep(1.0)
            r = self._post({"jsonrpc": "2.0", "id": self._id(), "method": "tools/call",
                            "params": {"name": "get_task_status", "arguments": {"task_id": task}}})
            parts = r["result"].get("content", [])
            text = "".join(p.get("text", "") for p in parts if p.get("type") == "text")
            if "RUNNING" in text.split("\n", 3)[0:3].__str__() and "Result" not in text:
                continue
            return text


if __name__ == "__main__":
    g = Ghidra()
    print(g.tools())
