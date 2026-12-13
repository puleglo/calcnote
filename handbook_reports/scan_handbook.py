import json
import pathlib
import queue
import re
import subprocess
import threading
import time
from collections import Counter, defaultdict

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT_DIR = pathlib.Path(__file__).resolve().parent
VAULT = pathlib.Path(r"C:\Users\andrei\Calcnote Vault\Handbook")
MCP_EXE = ROOT / "target" / "release" / "calcnote-mcp.exe"
TIMEOUT_SEC = 15.0


class McpClient:
    def __init__(self, exe: pathlib.Path, vault: pathlib.Path):
        self.exe = exe
        self.vault = vault
        self.proc = None
        self.q = None
        self.req_id = 0
        self.start()

    def start(self):
        self.stop()
        self.proc = subprocess.Popen(
            [str(self.exe), "--vault", str(self.vault)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
        )
        self.q = queue.Queue()
        t = threading.Thread(target=self._reader, args=(self.proc.stdout, self.q), daemon=True)
        t.start()

    @staticmethod
    def _reader(pipe, q):
        try:
            for line in pipe:
                q.put(line)
        except Exception:
            pass
        finally:
            q.put(None)

    def stop(self):
        if self.proc is not None:
            try:
                self.proc.terminate()
                self.proc.wait(timeout=2)
            except Exception:
                try:
                    self.proc.kill()
                except Exception:
                    pass
            self.proc = None

    def call_read_worksheet(self, rel_path: str):
        if self.proc is None or self.proc.poll() is not None:
            self.start()
        self.req_id += 1
        req = {
            "jsonrpc": "2.0",
            "id": self.req_id,
            "method": "tools/call",
            "params": {
                "name": "read_worksheet",
                "arguments": {"path": rel_path, "include_images": False},
            },
        }
        try:
            self.proc.stdin.write(json.dumps(req, ensure_ascii=False) + "\n")
            self.proc.stdin.flush()
        except Exception as e:
            self.start()
            return "crash", {"error": f"stdin write failed: {e}"}

        deadline = time.monotonic() + TIMEOUT_SEC
        while True:
            rem = deadline - time.monotonic()
            if rem <= 0:
                self.start()
                return "timeout", {"error": f"timeout after {TIMEOUT_SEC:.0f}s"}
            try:
                line = self.q.get(timeout=rem)
            except queue.Empty:
                self.start()
                return "timeout", {"error": f"timeout after {TIMEOUT_SEC:.0f}s"}
            if line is None:
                self.start()
                return "crash", {"error": "calcnote-mcp exited unexpectedly"}
            line = line.strip()
            if not line:
                continue
            try:
                resp = json.loads(line)
            except json.JSONDecodeError:
                continue
            if resp.get("id") != self.req_id:
                continue
            if "error" in resp and resp["error"]:
                msg = resp["error"].get("message") if isinstance(resp["error"], dict) else str(resp["error"])
                return "load_error", {"error": msg}
            result = resp.get("result") or {}
            if result.get("isError"):
                content = result.get("content") or []
                msg = content[0].get("text", "unknown tool error") if content else "unknown tool error"
                return "load_error", {"error": msg}
            content = result.get("content") or []
            if not content:
                return "load_error", {"error": "empty MCP response"}
            try:
                payload = json.loads(content[0]["text"])
            except Exception as e:
                return "load_error", {"error": f"invalid JSON payload: {e}"}
            return "ok", payload


FUNC_PATTERNS = [
    re.compile(r"([A-Za-z_][A-Za-z0-9_']*)\s+is not a known function", re.I),
    re.compile(r"unknown function[:\s]+([A-Za-z_][A-Za-z0-9_']*)", re.I),
    re.compile(r"undefined function[:\s]+([A-Za-z_][A-Za-z0-9_']*)", re.I),
    re.compile(r"([A-Za-z_][A-Za-z0-9_']*)\s+is not defined", re.I),
]


def extract_symbol(err_msg: str, expr_text: str):
    for pat in FUNC_PATTERNS:
        m = pat.search(err_msg)
        if m:
            sym = m.group(1)
            # Check if it is called as a function in expr_text
            if re.search(rf"\b{re.escape(sym)}\s*\(", expr_text or ""):
                return sym, True
            return sym, False
    return None, False


def main():
    if not MCP_EXE.exists():
        raise SystemExit(f"Missing {MCP_EXE}")
    if not VAULT.exists():
        raise SystemExit(f"Missing {VAULT}")

    files = sorted(VAULT.rglob("*.xmcd"))
    client = McpClient(MCP_EXE, VAULT)

    pack_records = defaultdict(list)
    pack_stats = defaultdict(lambda: {
        "total_files": 0,
        "clean_files": 0,
        "error_files": 0,
        "load_error_files": 0,
        "timeout_files": 0,
        "crash_files": 0,
        "total_regions": 0,
        "total_errors": 0,
        "total_calc_ms": 0.0,
    })

    error_msg_counts = Counter()
    error_file_sets = defaultdict(set)
    missing_func_counts = Counter()
    missing_func_files = defaultdict(set)
    missing_func_examples = {}
    missing_var_counts = Counter()

    try:
        for idx, path in enumerate(files, 1):
            rel = path.relative_to(VAULT).as_posix()
            pack = rel.split("/")[0] if "/" in rel else "root"
            st = pack_stats[pack]
            st["total_files"] += 1

            status, data = client.call_read_worksheet(rel)
            if status != "ok":
                if status == "load_error":
                    st["load_error_files"] += 1
                elif status == "timeout":
                    st["timeout_files"] += 1
                else:
                    st["crash_files"] += 1
                err_msg = data.get("error", status)
                error_msg_counts[err_msg] += 1
                error_file_sets[err_msg].add(rel)
                pack_records[pack].append({
                    "path": rel,
                    "status": status,
                    "calc_ms": 0.0,
                    "region_count": 0,
                    "error_count": 1,
                    "errors": [{"id": None, "text": "", "error": err_msg}],
                })
                if idx % 25 == 0 or idx == len(files):
                    print(f"[{idx}/{len(files)}] {rel}: {status}", flush=True)
                continue

            regions = data.get("regions") or []
            calc_ms = float(data.get("calc_ms") or 0.0)
            st["total_regions"] += len(regions)
            st["total_calc_ms"] += calc_ms

            errs = []
            for r in regions:
                e = r.get("error")
                if e:
                    txt = (r.get("text") or "").replace("\n", " ").strip()
                    if len(txt) > 240:
                        txt = txt[:237] + "..."
                    errs.append({"id": r.get("id"), "text": txt, "error": e})

            if not errs and data.get("errors"):
                for e in data["errors"]:
                    if isinstance(e, dict):
                        errs.append({
                            "id": e.get("id"),
                            "text": (e.get("text") or "")[:240],
                            "error": e.get("error") or str(e),
                        })
                    else:
                        errs.append({"id": None, "text": "", "error": str(e)})

            if errs:
                st["error_files"] += 1
                st["total_errors"] += len(errs)
                for item in errs:
                    msg = item["error"]
                    error_msg_counts[msg] += 1
                    error_file_sets[msg].add(rel)
                    sym, is_call = extract_symbol(msg, item["text"])
                    if sym:
                        if is_call or "function" in msg.lower():
                            missing_func_counts[sym] += 1
                            missing_func_files[sym].add(rel)
                            missing_func_examples.setdefault(sym, {"file": rel, "text": item["text"], "error": msg})
                        else:
                            missing_var_counts[sym] += 1
            else:
                st["clean_files"] += 1

            pack_records[pack].append({
                "path": rel,
                "status": "ok",
                "calc_ms": round(calc_ms, 3),
                "region_count": len(regions),
                "error_count": len(errs),
                "errors": errs,
            })

            if idx % 25 == 0 or idx == len(files):
                print(f"[{idx}/{len(files)}] {rel}: ok ({len(errs)} errs, {calc_ms:.1f} ms)", flush=True)
    finally:
        client.stop()

    overall = {
        "total_files": sum(s["total_files"] for s in pack_stats.values()),
        "clean_files": sum(s["clean_files"] for s in pack_stats.values()),
        "error_files": sum(s["error_files"] for s in pack_stats.values()),
        "load_error_files": sum(s["load_error_files"] for s in pack_stats.values()),
        "timeout_files": sum(s["timeout_files"] for s in pack_stats.values()),
        "crash_files": sum(s["crash_files"] for s in pack_stats.values()),
        "total_regions": sum(s["total_regions"] for s in pack_stats.values()),
        "total_errors": sum(s["total_errors"] for s in pack_stats.values()),
    }

    top_errors = [
        {"error": msg, "regions": cnt, "files": len(error_file_sets[msg])}
        for msg, cnt in error_msg_counts.most_common(60)
    ]
    top_missing_functions = [
        {
            "name": sym,
            "regions": cnt,
            "files": len(missing_func_files[sym]),
            "example": missing_func_examples[sym],
        }
        for sym, cnt in missing_func_counts.most_common(120)
    ]
    top_missing_vars = [
        {"name": sym, "regions": cnt}
        for sym, cnt in missing_var_counts.most_common(40)
    ]

    summary = {
        "vault": str(VAULT),
        "binary": str(MCP_EXE),
        "overall": overall,
        "packs": {k: dict(v, total_calc_ms=round(v["total_calc_ms"], 2)) for k, v in sorted(pack_stats.items())},
        "top_errors": top_errors,
        "top_missing_functions": top_missing_functions,
        "top_missing_vars": top_missing_vars,
    }

    (OUT_DIR / "scan_results.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    for pack, recs in sorted(pack_records.items()):
        pack_out = {
            "pack": pack,
            "stats": pack_stats[pack],
            "files": recs,
        }
        (OUT_DIR / f"_raw_{pack}.json").write_text(json.dumps(pack_out, ensure_ascii=False, indent=2), encoding="utf-8")

    print("DONE:", json.dumps(overall, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
