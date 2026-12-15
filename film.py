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
'Desert':'Sand Dunes|Oasis|Canyons|Mirages|Dry Rivers|Sandstone|Dust Storms|Salt Flats|Desert Rain|Cacti|Wind Patterns|Heat Haze'}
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
    sleep(.27)
def count(n):
    sleep(.25)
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
    obj['graph']['global']=dict(options=dict(groups=groups),sections=[True,False,False,False],display=dict(colors='Groups',size=1.25,thickness=1.22,fade=-0.2),forces=dict(center=.16,repel=18,link=1,distance=95))
    p.write_text(json.dumps(obj))
    app=start()
    l,t,r,b=wait(prefix+'canvas')
    crop=tuple(map(round,(l,t-56,r+10,b)))
    print('crop',crop,flush=True)
    go('fit');count(45);snap('full')
    left,top,right,bottom=crop
    cmd=['ffmpeg','-loglevel','error','-f','x11grab','-framerate','20','-video_size',f'{right-left}x{bottom-top}','-i',os.environ['DISPLAY']+f'+{left},{top}','-c:v','ffv1','film.mkv']
    rec=sp.Popen(cmd)
    sleep(.55);go('focus:Folder');snap('menu')
    go('focus:Folder:Forest');count(9);x('key','Escape');sleep(.2);snap('forest')
    go('node:Forest/Tree Rings.md',False);sleep(.38);snap('hover')
    go('focus:Folder');go('focus:Folder:Coast');count(18);x('key','Escape');sleep(.35);snap('two')
    go('focus-clear');count(45);go('fit');sleep(.3)
    rec.send_signal(signal.SIGINT);rec.wait()
    sp.run(['ffmpeg','-loglevel','error','-i','film.mkv','-filter_complex','split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle','out/graph.gif'],check=True)
finally:
    snap('last')
    if 'app' in globals():app.terminate()
