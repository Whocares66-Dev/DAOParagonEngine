"""Estimate broad RGB energy from a set of camera pairs, holding out the actor."""
import json,sys
from pathlib import Path
import numpy as np
from PIL import Image
root=Path(sys.argv[1])
def patches(k,mode):
    im=Image.open(root/f'{k}-{mode}'/'frame.png').convert('RGB').crop((0,50,1920,970))
    x=np.array(im.resize((16,10),Image.Resampling.BOX),dtype=np.float64)/255
    return x.reshape(-1,3)
gains={}
for shot in sorted(root.glob('*-B')):
    k=shot.name[:-2]
    if k=='hero':continue
    x,y=patches(k,'B'),patches(k,'Original')
    m=(x.mean(1)>.025)&(y.mean(1)>.025)&(x.max(1)<.96)&(y.max(1)<.96)
    if not np.any(m):raise ValueError(k)
    # Approximate transfer for estimating a single RGB scale. Do not grade a saved frame.
    log_ratio=2.2*np.log((.015+y[m])/(.015+x[m]))
    v=np.median(log_ratio,axis=0)
    gains[k]=np.exp(np.clip(.55*v+.17*v.mean(),-1.65,1.65)).round(4).tolist()
gains['hero']=gains['hall']
(root/'gains.json').write_text(json.dumps(gains,indent=2))
print(gains)
