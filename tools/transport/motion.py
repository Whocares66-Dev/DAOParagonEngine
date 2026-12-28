"""Estimate horizontal motion and static background noise from captured sequences.

Use coarse template matching on the character and off-character regions.
A moving silhouette is not a flicker measurement. All errors are reported
on the displayed 0..255 scale and include animated textures and lighting.
"""
from pathlib import Path
import csv, sys
import numpy as np
from PIL import Image

root, out = map(Path,sys.argv[1:3])
def gray(d, i):
    path = d / ('frame.png' if i == 0 else 'frame-%02d.png'%i)
    with Image.open(path) as im:
        return np.asarray(im.convert('L').resize((480,270),Image.Resampling.BOX),np.float32)

def match(a,b,region):
    x,y,w,h=region
    subject=a[y:y+h,x:x+w]
    template=b[y:y+h,x-66:x+w+66]
    # L1 is robust to fire highlights. Avoid ambiguous shifts on flat images.
    windows=np.lib.stride_tricks.sliding_window_view(template,w,axis=1)
    err=np.abs(windows-subject[:,None,:]).mean(axis=(0,2))
    return 4*(int(err.argmin())-66),float(err.min()),float(err[66])

out.mkdir(exist_ok=True,parents=True)
with (out/'Motion.csv').open('w',newline='') as stream:
    w=csv.writer(stream)
    w.writerow(['sequence','frame','torso_dx_px','torso_aligned_mae','torso_fixed_mae','wall_dx_px','wall_aligned_mae','wall_fixed_mae'])
    for seq in sorted([*root.glob('hero-camera*'), *root.glob('hero-actor*')]):
        if not (seq/'done').exists():continue
        a=gray(seq,0)
        records=[]
        for i in range(20):
            b=gray(seq,i)
            r=(*match(a,b,(210,64,30,68)),*match(a,b,(68,25,75,70)))
            records.append(r)
            w.writerow([seq.name,i,*[round(v,4) for v in r]])
        m=np.array(records)
        print(seq.name,'torso sweep px',np.ptp(m[:,0]),'wall sweep px',np.ptp(m[:,3]),'wall fixed MAE',round(m[:,5].mean(),3))
