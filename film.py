import os, json, subprocess as sp, time, signal
from pathlib import Path
from PIL import ImageGrab
sleep=time.sleep
root=Path('Field Notes').resolve()
chapters={
'Coast':'Open Ocean|Blue Whales|Whale Song|Coral Reefs|Trade Winds|Tides|Sea Ice|Kelp Forests|Deep Currents|Sea Turtles|Plankton|Driftwood',
'Forest':'Old Growth|Tree Rings|Redwoods|River Birch|Canopy|Fern Beds|Moss|Root Networks|Lichens|Fungi|Pine Needles|Wild Garlic',
'Night Sky':'Milky Way|Star Trails|North Star|Orion|Moonlight|Eclipses|Sirius|Aurora|Comets|Stardust|Nebulae|Night Vision',
'Mountains':'Alpine Lakes|Glaciers|Snow Line|Rockfall|Granite|Ice Caves|Cirques|Meltwater|Boulders|Wildflowers|Summits|Ridge Walk',
'Sands':'Sand Dunes|Oasis|Canyons|Mirages|Dry Rivers|Sandstone|Dust Storms|Salt Flats|Desert Rain|Cacti|Wind Patterns|Heat Haze'}
groups=[]
for k,(folder,names) in enumerate(chapters.items()):
    groups.append(dict(query='path:"'+folder+'"',color=[[62,181,245],[50,211,167],[178,126,255],[252,105,124],[248,171,60]][k]+[255]))
    (root/folder).mkdir(parents=True)
    names=names.split('|')[:9]
    for n,name in enumerate(names):
        links=[names[0]] if n else [list(chapters.values())[k-1].split('|')[0]]
        if n>1 and n%3:links.append(names[n-1])
        if n==4:links.append(list(chapters.values())[k-1].split('|')[6])
        (root/folder/(name+'.md')).write_text('# '+name+'\n\n'+' '.join('[['+t+']]' for t in links))
# A disposable filesystem gives the sample notes real, distinct creation dates.
sp.run(["truncate","-s","64M","atlas.img"],check=True)
sp.run(["mkfs.ext4","-q","-d",str(root),"atlas.img"],check=True)
with open("dates","w") as commands:
    for k,(folder,names) in enumerate(chapters.items()):
        for n,name in enumerate(names.split("|")[:9]):
            date=1735732800+86400*(n*5+k)*4
            print(f'set_inode_field "/{folder}/{name}.md" crtime @{date}',file=commands)
sp.run(["debugfs","-w","-f","dates","atlas.img"],check=True)
root=Path("Atlas").resolve();root.mkdir()
sp.run(["sudo","mount","-o","loop,nosuid,nodev,noexec","atlas.img",str(root)],check=True)
sp.run(["sudo","chown",str(os.getuid()),str(root)],check=True)
probe=Path('probe.json').resolve()
os.environ.update(RUSTIDIAN_UI_PROBE=str(probe),RUSTIDIAN_ELSEWHERE_ROOT=str(root),XDG_STATE_HOME=str(Path('state').resolve()),XDG_CONFIG_HOME=str(Path('config').resolve()),XDG_DATA_HOME=str(Path('data').resolve()),WINIT_UNIX_BACKEND='x11')
def x(*a):return sp.check_output(['xdotool',*map(str,a)]).decode().strip()
def ui():return json.loads(probe.read_text())
def wait(key):
    for i in range(90):
        if key in ui(): return ui()[key]
        sleep(.05)
    raise RuntimeError((key,list(ui())[:50]))
def start():
    probe.unlink(missing_ok=True)
    app=sp.Popen(['./rustidian',str(root)])
    w=x('search','--sync','--onlyvisible','--name','Rustidian$').splitlines()[0]
    x('windowsize',w,1530,825); x('windowmove',w,0,0)
    while not probe.exists():sleep(.05)
    x('windowfocus','0');sleep(.2);x('windowfocus',w);sleep(.5)
    return app
prefix='global-graph:'
def snap(name):
    ImageGrab.grab().crop(crop).save('out/'+name+'.png')
def go(key,click=True):
    l,t,r,b=wait(prefix+key)
    a,c=map(int,x('getmouselocation','--shell').splitlines()[0:2][0].split('=')[1:]+[x('getmouselocation','--shell').splitlines()[1].split('=')[1]])
    for i in range(1,13):
        f=(i/12)**2*(3-i/6)
        x('mousemove',round(a+((l+r)/2-a)*f),round(c+((t+b)/2-c)*f));sleep(.014)
    sleep(.1)
    if click:x('click',1)
    sleep(.18)
def count(n):
    sleep(.16)
    actual=wait(prefix+'node-count')[0]
    print('Visible notes',actual,flush=True)
    assert actual==n
crop=(0,0,1530,825)
try:
    app=start()
    x('key','ctrl+p');sleep(.25);x('type','--delay','12','Graph view: Open graph view');sleep(.3);x('key','Return')
    wait(prefix+'canvas');sleep(1)
    app.terminate();app.wait()
    p=next(p for p in Path('state/rustidian').glob('*.json') if json.loads(p.read_text()).get('graph'))
    obj=json.loads(p.read_text())
    obj['fonts']=dict(interface='DejaVu Sans')
    obj['graph']['global']=dict(options=dict(groups=groups),sections=[False,False,True,False],display=dict(colors='Groups',size=1.25,thickness=1.22,fade=-0.2),forces=dict(center=.16,repel=18,link=1,distance=95))
    p.write_text(json.dumps(obj))
    app=start()
    l,t,r,b=wait(prefix+'canvas')
    crop=tuple(map(round,(l,t-56,r+10,b)))
    print('crop',crop,flush=True)
    go('fit');count(45);go('section:display',False);snap('full')
    left,top,right,bottom=crop
    cmd=['ffmpeg','-loglevel','error','-f','x11grab','-framerate','20','-video_size',f'{right-left}x{bottom-top}','-i',os.environ['DISPLAY']+f'+{left},{top}','-c:v','ffv1','film.mkv']
    rec=sp.Popen(cmd)
    sleep(.22);go('animate');wait(prefix+'animate-stop');go('section:display');go('section:filters')
    seen=[]
    while ui().get(prefix+'animation-running',[0])[0]:
        size=sum(k.startswith(prefix+'node:') for k in ui())
        if not seen or size>seen[-1]+12:
            snap('growth'+str(len(seen)));seen.append(size)
        sleep(.11)
    print('Timeline milestones',seen,flush=True);assert len(seen)>=3
    count(45);go('focus:Folder');snap('menu')
    go('focus:Folder:Forest');count(9);x('key','Escape');sleep(.2);snap('forest')
    go('node:Forest/Tree Rings.md',False);sleep(.04);snap('hover')
    go('focus:Folder');go('focus:Folder:Coast');count(18);x('key','Escape');sleep(.35);snap('two')
    go('focus-clear');count(45);go('section:filters');go('section:display');sleep(.08)
    rec.send_signal(signal.SIGINT);rec.wait()
    sp.run(['ffmpeg','-loglevel','error','-i','film.mkv','-filter_complex',r'setpts=if(lt(T\,9.1)\,PTS*0.36\,(PTS-9.1/TB)*0.82+3.276/TB),fps=20,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle','out/graph.gif'],check=True)
    from PIL import Image,ImageChops
    gif=Image.open('out/graph.gif');first=gif.convert('RGB')
    print('Frames',gif.n_frames,flush=True)
    for i in [0,20,50,80,100,130,gif.n_frames-1]:
        gif.seek(i);gif.convert('RGB').save('out/check'+str(i)+'.png')
    print('Loop difference',ImageChops.difference(first,gif.convert('RGB')).getbbox(),flush=True)
finally:
    snap('last')
    if 'app' in globals():app.terminate();app.wait(timeout=8)
