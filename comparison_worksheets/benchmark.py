import json,pathlib,subprocess,time,statistics
root=pathlib.Path.cwd(); files=sorted((root/'comparison_worksheets').glob('*.calc')); out={}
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
(root/'target/comparison_results.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),encoding='utf-8')
