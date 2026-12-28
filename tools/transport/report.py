"""Collect verified transport shots without altering their pixels."""
import csv,json,sys,shutil,re,statistics,subprocess
from pathlib import Path
import numpy as np
from PIL import Image
root,out=map(Path,sys.argv[1:3])
frames=out/'Frames'
subprocess.run([sys.executable, str(Path(__file__).with_name('motion.py')), str(root), str(out)],check=True)
frames.mkdir(parents=True,exist_ok=True)
scenes=dict(royal='Orzammar Royal Palace',hall='Hall of Heroes',hero='Hall of Heroes / character',chantry='Chantry',library2='Circle Tower',lake='Lake Calenhad Docks',wood='Brecilian Forest',castle='Castle Cousland',bazaar='Denerim Market',campfire='Dalish Camp')
modes={'Original':'Paragon RT + PT off','A':'Local visibility','B':'Independent reference','C':'Calibrated transport','D':'Sparse irradiance atlas','E':'Directional atlas + probes','F':'Frequency separation','G':'Fitted environment'}
def read(p):
    with Image.open(p) as img:
        assert img.size==(1920,1080),p
        return np.array(img.crop((0,50,1920,970)).convert('RGB'),np.float32)
def luma(im):
    return im[:,:,0]*.2126+im[:,:,1]*.7152+im[:,:,2]*.0722
def med(s):
    return round(statistics.median(s),3) if s else None
def record(d):
    key,label=d.name.split('-',1)
    meta=(d/'done').read_text(encoding='utf-8-sig').split()
    count=int(meta[4])
    log=(d/'frame.err').read_text(encoding='utf-8-sig',errors='replace')
    assert 'panicked' not in log and ' ERROR ' not in log
    before=log.split('Saving a floating point screenshot')[0]
    if meta[1] not in ['Original','Relief']:assert 'Transport frame=8 ' in before,d
    grade=next((x for x in log.splitlines() if 'grade:' in x),'')
    if meta[1]=='Original':assert 'ray_lighting=' not in log and 'NRD: lighting dispatch' not in log
    for i in range(count if count>3 else 1):
        tail='frame'+(f'-{i:02}' if i else '')+'.png'
        src=d/tail
        dst=frames/(d.name+'-'+tail)
        if not dst.exists() or dst.stat().st_mtime!=src.stat().st_mtime:shutil.copy2(src,dst)
    if label not in modes and label not in ('Short','Long'):return dict(count=count if count>3 else 1,grade=grade)
    cache=d/'measure.json'
    if cache.exists():return json.loads(cache.read_text())
    lines=[x for x in log.splitlines() if 'GPU passes' in x]
    if label=='Original':lines=lines[1:]
    else:lines=[x for x in lines if re.search(r'ray_lighting=[\d.]+ms \(1\.0x\)',x)]
    groups=[{k:float(v) for k,v in re.findall(r'(\w+)=([\d.]+)ms',line)} for line in lines[-3:]]
    mem=(d/'mem.csv').read_text().strip().split(',') if (d/'mem.csv').exists() else ['','']
    ram,vram=[round(int(x)/1048576,1) if x and int(x)>0 else None for x in mem]
    a=read(d/'frame.png')
    l=luma(a)
    ref=read(root/f'{key}-Original'/'frame.png') if (root/f'{key}-Original'/'frame.png').exists() else None
    diff=np.abs(a-ref).mean(2) if ref is not None else None
    b=read(d/'frame-02.png')
    data=dict(count=1,grade=grade,
        span_ms=med([g['span'] for g in groups]),ray_ms=med([g.get('ray_lighting',0) for g in groups]),
        resolve_ms=med([g.get('water_reflection',0) for g in groups]),groups=len(groups),
        vram_mib=vram,ram_mib=ram,luma=round(float(l.mean()),2),contrast=round(float(l.std()/max(l.mean(),.01)),3),
        dark_pct=round(float((l<10).mean()*100),2),clip_pct=round(float((l>=254).mean()*100),3),
        changed_pct=round(float((diff>8).mean()*100),2) if ref is not None else None,
        temporal=round(float(abs(b-a).mean()),4),
        gradient=round(float(abs(np.diff(l,axis=1)).mean()),3),
        clock=max([int(x) for x in re.findall('Transport frame=([0-9]+)',before)] or [0]),
        nrd='NRD: lighting dispatch' in log, reused='Reused transport atlas' in log)
    if data['span_ms'] is None or not vram:print('Incomplete timing or memory',d.name)
    cache.write_text(json.dumps(data))
    return data
shots={}
rows=[]
for k in scenes:
    shots[k]={}
    for d in sorted(root.glob(k+'-*')):
        if not (d/'done').exists():continue
        label=d.name.split('-',1)[1]
        a=record(d)
        shots[k][label]=a
        if label in modes:rows.append(dict(scene=k,variant=label,**a))
    if len(set(i['grade'] for i in shots[k].values()))>1:raise ValueError('Grade mismatch '+k)
with (out/'Measurements.csv').open('w',encoding='utf-8-sig',newline='') as f:
    if rows:
        w=csv.DictWriter(f,fieldnames=rows[0])
        w.writeheader()
        w.writerows(rows)
data=dict(shots=shots,scenes=scenes,modes=modes)
t=Path(__file__).with_name('compare.html').read_text(encoding='utf-8-sig')
(out/'Compare.html').write_text(t.replace('INSERT_DATA',json.dumps(data)),encoding='utf8')
shutil.copy2(Path(__file__).resolve().parents[2]/'docs'/'transport.md',out/'Investigation.md')
print(len(rows),'main shots,',sum(map(len,shots.values())),'total tests')
for m in modes:
    group=[r for r in rows if r['variant']==m]
    print(m,*[med([i[k] for i in group if i[k]!=None]) for k in ['span_ms','ray_ms','resolve_ms','vram_mib','ram_mib','luma','contrast','dark_pct','clip_pct','changed_pct','temporal']])
