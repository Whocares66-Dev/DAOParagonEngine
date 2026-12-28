from pathlib import Path
import numpy as np,json,sys
from PIL import Image
root=Path(sys.argv[1])
def image(key,i=0):
    suffix=f'-{i:02}' if i else ''
    return np.asarray(Image.open(root/key/('frame'+suffix+'.png')).convert('RGB').crop((0,50,1920,970)),np.float32)
def mae(a,b):return round(float(abs(a-b).mean()),4)
def ready(key):return (root/key/'done').exists()
if ready('royal-checkFinal'):
    ref=image('royal-checkFinal')
    for d in sorted(root.glob('royal-*')):
        if not ready(d.name) or not d.name.startswith(('royal-check','royal-minus')):continue
        a=image(d.name)
        print(d.name,round(float(a.mean()),3),round(float(a.std()),3),mae(a,ref),a.mean((0,1)).round(1))
    for f,g in [('ForceMatte','ForceMetal'),('Raw','Denoised'),('Bounce1','Bounce2'),('Bounce2','Bounce3')]:
        if ready('royal-check'+g):print(f,g,mae(image('royal-check'+f),image('royal-check'+g)))
    if ready('royal-checkSweep'):print('light movement',mae(image('royal-checkSweep'),image('royal-checkSweep',11)))
    if ready('royal-checkCoverage'):
        a=image('royal-checkCoverage')
        print('coverage dominant RGB channel %',np.bincount(a.argmax(2).flatten())/a.shape[0]/a.shape[1]*100)
for key in ['Short','Long']:
    if ready('hall-'+key):
        a=image('hall-'+key)
        b=image('hall-'+key,2)
        print('hall '+key,'temporal MAE',mae(a,b),'floor MAE',mae(a[720:900,410:1450],b[720:900,410:1450]))
for k in ['camera','actor']:
    for m in ['Original','Calibrated','Directional']:
        key='hero-'+k+m
        if ready(key):
            a,b=image(key),image(key,19)
            print(key,mae(a,b),'character region',mae(a[200:850,630:1290],b[200:850,630:1290]),'wall',mae(a[:400,:500],b[:400,:500]))
for f in sorted((root/'cache').glob('*.bin')):
    c=np.fromfile(f,dtype='<u4').reshape(-1,8)
    c=c[c[:,1]>=2]
    if len(c):print(f.name,len(c),'valid cells, mean RGB',np.round((c[:,2:5]/(65536.*c[:,1,None])).mean(0),4))

# A partial run is useful while developing. Pass --complete for a release study.
if '--complete' in sys.argv:
    scenes = ('royal','hall','hero','chantry','library2','lake','wood','castle','bazaar','campfire')
    def inspect(key, n):
        d = root/key
        if not ready(key): raise ValueError('Missing capture '+key)
        for i in range(n):
            f = d/('frame.png' if i==0 else f'frame-{i:02}.png')
            with Image.open(f) as im:
                if im.size != (1920,1080): raise ValueError(str(f))
        log = (d/'frame.err').read_text(encoding='utf-8-sig',errors='replace')
        before = log.split('Saving a floating point screenshot')[0]
        if ' ERROR ' in log or 'panicked' in log: raise ValueError(key)
        if key.endswith('Original'):
            if 'ray_lighting=' in log or 'NRD: lighting dispatch' in log: raise ValueError(key)
        else:
            if key.endswith('-A'):
                if 'resolving material' not in before: raise ValueError(key)
            elif 'Transport frame=8 ' not in before: raise ValueError(key)
            if ('NRD: lighting dispatch choice=6' in log)==key.endswith('-B'): raise ValueError(key)
        return next(line for line in log.splitlines() if 'grade:' in line)
    for k in scenes:
        grades = {inspect(k+'-'+m,3) for m in ['Original',*'ABCDEFG']}
        if k!='hero':
            grades.update(inspect('basis/'+k+'-'+m,3) for m in ('base','fill','min'))
        if len(grades)!=1: raise ValueError('Grade mismatch '+k)
    for kind in ('actor','camera'):
        for mode in ('Original','Calibrated','Directional','-G'):
            inspect('hero-'+kind+mode,20)
    fit=json.loads((root/'environment.json').read_text())
    if fit['hero']!=fit['hall']: raise ValueError('Actor must use held-out fit')
    print('Verified 80 matched stills, 27 calibration runs and 8 movement sequences')
