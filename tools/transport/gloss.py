"""Create a camera-matched comparison using recorded PNGs only."""
from pathlib import Path
import csv,json,re,statistics,sys,shutil
from PIL import Image
import numpy as np
previous,root,out=map(Path,sys.argv[1:4])
scenes={'hall':'Hall of Heroes','hero':'Hall of Heroes · Character','royal':'Orzammar Royal Palace','chantry':'Chantry','library2':'Circle Tower','lake':'Lake Calenhad Docks','wood':'Brecilian Forest','castle':'Castle Cousland','bazaar':'Denerim Market','campfire':'Dalish Camp'}
out.mkdir(parents=True,exist_ok=True)
def crop(src):
    with Image.open(src) as im:
        return np.asarray(im.convert('RGB').crop((400,700,1520,925)),dtype=np.float32)
def spike(src):
    a=crop(src)
    window=np.lib.stride_tricks.sliding_window_view(a,(3,3),axis=(0,1))
    difference=(a[1:-1,1:-1]-np.median(window,axis=(-1,-2))).max(2)
    return int((difference>64).sum())
def source(k,m):
    return {'Original':previous/(k+'-Original'),'Before':previous/(k+'-G'),'After':root/(k+'-G')}[m]
for tag in ('Warm','Key'):
    shutil.copy2(root/f'hero-{tag}'/'frame.png',out/f'hero-{tag}.png')
for k in scenes:
    grades=set()
    for m in ('Original','Before','After'):
        folder=source(k,m)
        assert (folder/'done').exists(),folder
        log=(folder/'frame.err').read_text(encoding='utf-8-sig',errors='replace')
        grades.add(next(line for line in log.splitlines() if 'grade:' in line))
        if m=='Original':assert 'ray_lighting=' not in log
        else:assert 'Transport frame=8 ' in log and 'NRD: lighting dispatch choice=6' in log
        dst=out/f'{k}-{m}.png'
        shutil.copy2(folder/'frame.png',dst)
        with Image.open(dst) as im:assert im.size==(1920,1080)
    assert len(grades)==1,k
a,b=[spike(out/f'hall-{m}.png') for m in ('Before','After')]
raw=spike(root/'hall-Unfiltered/frame.png')
print('Floor spikes, previous/raw/filtered:',a,raw,b)
if not b<raw:raise ValueError('No reduction in bright outliers')
def timing(folder):
    log=(folder/'frame.err').read_text(encoding='utf8',errors='replace')
    spans=[float(re.search(r'span=([0-9.]+)ms',line)[1]) for line in log.splitlines()
           if 'GPU passes' in line and re.search(r'ray_lighting=[0-9.]+ms \(1\.0x\)',line)]
    return round(statistics.median(spans[-3:]),2) if spans else None

with (out/'Floor.csv').open('w',newline='') as file:
    writer=csv.writer(file)
    writer.writerow(['Hall lighting','Frame','Spikes','GPU instrumented span ms'])
    for tag,folder,n in [('Original',previous/'hall-Original',3),('Previous G',previous/'hall-G',3),
                         ('Raw',root/'hall-Unfiltered',3),('Filtered',root/'hall-G',3),
                         ('Raw pan',root/'hall-RawPan',12),('Filtered pan',root/'hall-Pan',12)]:
        span=timing(folder)
        counts=[]
        for i in range(n):
            frame=folder/('frame.png' if not i else 'frame-%02d.png'%i)
            num=spike(frame)
            counts.append(num)
            writer.writerow([tag,i,num,span])
        print(tag,'median spikes',statistics.median(counts),'GPU span',span)
template=Path(__file__).with_name('gloss.html').read_text(encoding='utf8')
(out/'Compare.html').write_text(template.replace('SCENEDATA',json.dumps(scenes)).replace('BEFORECOUNT',f'{a:,}').replace('AFTERCOUNT',f'{b:,}'),encoding='utf8')
