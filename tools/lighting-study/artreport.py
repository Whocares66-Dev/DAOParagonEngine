from artfit import *
import csv,statistics,re,shutil
out=root/'Report'
frames=out/'Frames'
frames.mkdir(exist_ok=True,parents=True)
titles=dict(zip(scenes,['Orzammar Royal Palace','Hall of Heroes','Chantry','Denerim Market','Hall of Heroes · Character','Circle Tower','Lake Calenhad Docks','Dalish Camp','Brecilian Forest','Castle Cousland']))
modes='Original Hybrid Selective Guided Residual Full Material Fitted Relief'.split()
def md(seq):
 return round(statistics.median(seq),2) if seq else None
def get(k,m):
 d=root/f'{k}-{m}'
 t=(d/'frame.err').read_text(encoding='utf-8-sig',errors='replace')
 assert ' ERROR ' not in t and 'panicked' not in t
 assert 'DisableBakedLighting = False' in (d/'Settings/paragon.ini').read_text()
 if m=='Original':assert 'ray_lighting=' not in t and 'NRD: lighting dispatch' not in t
 else:assert 'path tracing=true' in t and 'NRD: lighting dispatch choice=6' in t,(k,m)
 logs=[x for x in t.splitlines() if 'GPU passes' in x and ('ray_lighting=' in x or m=='Original')]
 if m=='Original':
  logs=logs[1:] or logs
 else:
  valid=[x for x in logs if re.search(r'ray_lighting=[.0-9]+ms \(1\.0x\)',x)]
  logs=valid or logs[-1:]
 logs=logs[-3:]
 spans=[];cost=[]
 for line in logs:
  vals=dict(re.findall(r'(\w+)=([\d.]+)ms',line))
  spans.append(float(vals['span']))
  cost.append(sum(float(vals.get(p,0)) for p in ['ray_lighting','water_reflection','gtao_composite']))
 mem=(d/'mem.csv').read_text().strip().split(',') if (d/'mem.csv').exists() else ['','']
 ram,vram=[round(int(v)/1048576,1) if v and int(v)>0 else None for v in mem]
 def read(name):
  im=Image.open(d/name)
  assert im.size==(1920,1080)
  return np.array(im.crop((0,50,1920,970)).convert('RGB'),dtype=np.float32)
 a=read('frame.png')
 l=a[:,:,0]*.2126+a[:,:,1]*.7152+a[:,:,2]*.0722
 grade=next((x for x in t.splitlines() if "grade:" in x),'')
 stats=[md(spans),md(cost),vram,ram,round(float(l.mean()),2),round(float(l.std()/max(0.00001,l.mean())),3)]
 extra=[round(float(np.mean(l<10)*100),3),round(float(np.mean(l>=254)*100),3),round(float(abs(read('frame-02.png')-a).mean()),3),round(float(abs(np.diff(l,axis=1)).mean()),3),len(logs),grade]
 reference=np.array(Image.open(root/f'{k}-Original'/'frame.png').crop((0,50,1920,970)).convert('RGB'),dtype=np.float32)
 diff=np.abs(a-reference).mean(axis=2)
 return stats,extra+[round(float(diff.mean()),3),round(float(np.mean(diff>8)*100),2),round(float((a.max(2)-a.min(2)).mean()),2)]
if __name__=='__main__':
 fits=json.loads((root/'fits.json').read_text()) if (root/'fits.json').exists() else {}
 shutil.copy2(Path(__file__).resolve().parents[2]/'docs'/'lighting-study.md',out/'Study.md')
 results={};rows=[]
 for k in scenes:
  item={'title':titles[k],'fit':fits.get(k),'rows':{},'views':[]}
  for m in modes+'Direct Open Indirect Baked Emission Visibility Roughness Metallic Volume Ambient noDirect noIndirect noBaked noEmission noShadows noSpecular noPatches noVolume noAmbient'.split():
   d=root/f'{k}-{m}'
   if not (d/'done').exists():continue
   target=frames/f'{k}-{m}.png'
   if not target.exists() or target.stat().st_mtime!=(d/'frame.png').stat().st_mtime:shutil.copy2(d/'frame.png',target)
   if m not in modes:item['views'].append(m);continue
   vals,more=get(k,m)
   if None in vals:print('Missing measurement',k,m,vals)
   item['rows'][m]=vals
   rows.append([k,m,*vals,*more,round(float(abs(tiles(k,m)-tiles(k,'Original')).mean()),4),fits.get(k,1) if m=='Fitted' else 1])
  if 'Open' in item['views']:item['views'].insert(0,'ShadowDelta')
  if item['rows']:results[k]=item
 (out/'Compare.html').write_text(Path(__file__).with_name('arttemplate.html').read_text(encoding='utf-8-sig').replace('DATA_HERE',json.dumps(results)),encoding='utf8')
 with (out/'Measurements.csv').open('w',encoding='utf-8-sig',newline='') as f:
  w=csv.writer(f)
  w.writerow('scene mode gpu_span_ms ray_resolve_ms dedicated_mib working_mib luma rms_contrast black_pct clip_pct temporal_mae gradient sample_groups regional_grade rgb_mae changed_pct chroma tile_error fit'.split())
  w.writerows(rows)
 print(len(rows),'rows',sum(len(v['views']) for v in results.values()),'debug')
 for mode in modes:
  group=[row for row in rows if row[1]==mode]
  print(mode,*[md([r[i] for r in group if r[i] is not None]) for i in [2,3,4,5,6,7,11,14,15,17]])
