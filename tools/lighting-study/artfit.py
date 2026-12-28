from pathlib import Path
import numpy as np, json,sys
from PIL import Image
import os
root=Path(os.environ['PARAGON_STUDY_DIR'])
scenes='royal hall chantry bazaar hero library2 lake campfire wood castle'.split()
def tiles(k,m):
 # Fit broad lighting zones in output space. No image transformations at runtime.
 a=np.array(Image.open(root/f'{k}-{m}'/'frame.png').convert('RGB').crop((0,50,1920,970)),dtype=np.float32)/255
 return np.log(.025+np.mean(a.reshape(10,92,16,120,3),axis=(1,3)))
def fit(k):
 ref,normal,probe=(tiles(k,m) for m in ['Original','Material','Probe'])
 slope=(normal-probe)/.45
 # Bounded secant fit with Huber-like weights. Avoid solving for
 # colour or modifying the frame. The result scales physical emitters.
 e=normal-ref
 w=1/(1+(e/.22)**2)
 delta=-float((w*slope*e).sum()/((w*slope*slope).sum()+.35))
 result=round(max(.55,min(1.45,1+delta)),3)
 return result
if __name__=='__main__':
 data={k:fit(k) for k in scenes if (root/f'{k}-Probe'/'done').exists()}
 # The close-up is a held-out view of the same area.
 if 'hero' in data:data['hero']=data['hall']
 (root/'fits.json').write_text(json.dumps(data,indent=2))
 print(data)
