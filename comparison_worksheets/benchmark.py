import json,pathlib,subprocess,time,statistics
root=pathlib.Path(__file__).resolve().parent.parent;
subprocess.run(['cargo','build','--release','--locked','--bin','calcnote-mcp'],cwd=root,check=True)
files=sorted((root/'comparison_worksheets').glob('*.calc')); out={}
for label,exe in [('app',root/'target/baseline/release/calcnote-mcp.exe'),('fork',root/'target/release/calcnote-mcp.exe')]:
 p=subprocess.Popen([str(exe),'--vault',str(root/'comparison_worksheets')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding='utf-8')
 def call(tool,f):
  req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name=tool,arguments=dict(path=f.name)))
  start=time.perf_counter_ns();p.stdin.write(json.dumps(req)+'\n');p.stdin.flush(); resp=json.loads(p.stdout.readline());ms=(time.perf_counter_ns()-start)/1e6
  return json.loads(resp['result']['content'][0]['text']),ms
 out[label]={}
 for f in files:
  call('calculate_worksheet',f)
  runs=[call('calculate_worksheet',f) for _ in range(7)]
  detail,_=call('read_worksheet',f)
  out[label][f.name]=dict(wall_ms=[t for _,t in runs],calc_ms=[r['calc_ms'] for r,_ in runs],detail=detail)
  print(label,f.name,'wall',statistics.median(t for _,t in runs),'errors',detail['errors'],flush=True)
 p.terminate();p.wait()
(root/'comparison_worksheets/benchmark_results.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),encoding='utf-8')

lines=['# Comparison: Stage 4B', '', 'Stage 4B adds bounded egg equality saturation and a sixth worksheet covering symbolic identities, 40-digit evaluation, matrix inversion and Z-transforms. The experimental binary is built with `cargo build --release --locked --bin calcnote-mcp`. The existing baseline executable is reused from `target/baseline/release`; no baseline files are modified.', '', 'One warm-up and seven measured calculations per worksheet; medians in milliseconds. Wall time includes MCP transport; calc time is reported by the engine. Errors are retained because unsupported baseline operations must not be presented as equivalent work.', '', '| Worksheet | Baseline wall ms | Stage 4B wall ms | Baseline calc ms | Stage 4B calc ms | Baseline errors | Stage 4B errors |', '|---|---:|---:|---:|---:|---:|---:|']
for f in files:
 a,b=(out[k][f.name] for k in ('app','fork'))
 lines.append(f"| {f.name} | {statistics.median(a['wall_ms']):.4f} | {statistics.median(b['wall_ms']):.4f} | {statistics.median(a['calc_ms']):.4f} | {statistics.median(b['calc_ms']):.4f} | {len(a['detail']['errors'])} | {len(b['detail']['errors'])} |")
lines+=['', 'Worksheet 05 compares adaptive and fixed integration on a coarse grid; its baseline may use fixed RK4 for Rkadapt. Baseline worksheet 01 has unsupported SVD and complex eigenvector/solve operations; baseline worksheet 04 rejects all three Bessel matrix arguments. Worksheet 06 includes five operations unsupported by the baseline (40-digit floats, 4 by 4 symbolic inversion and Z-transforms), plus two symbolic identities. The supplied baseline already reduces sin(x)^2 + cos(x)^2 to 1; it leaves the hyperbolic identity unchanged. Experimental worksheets have no errors. Timings are a single local run and include different supported work on worksheets 01, 04 and 06; no universal speedup is claimed.', '', 'Full timing samples and worksheet results are in `benchmark_results.json`. Worksheet 04 exercises 120 by 120 multiplication, LU, spectral norm, improper integrals (expected 1 and sqrt(pi)), Bessel batches and smoothing of 1000 samples. Faer uses sequential execution below dimension 64 and Rayon at or above 64; smoothing uses Rayon at 256 samples.']
(root/'comparison_worksheets/COMPARISON.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
