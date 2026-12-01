#!/usr/bin/env python3
"""Exercise the actual native app in a private X11 display and data directory.
Requires Xvfb, ImageMagick import, Tesseract, libX11 and libXtst.
Never reads or writes the user's ~/.metaharness data.
"""
import argparse, csv, ctypes, io, json, os, pathlib, subprocess, tempfile, time

def seed(root):
    (root / 'courses').mkdir(parents=True)
    exercises=[dict(id=f'ex-{i}',type='true_false',prompt=f'Check {i+1}: two plus two is four.',answer=True,explanation='Two pairs make four.',tags=['addition'],difficulty=1) for i in range(3)]
    lesson=dict(id='lesson-test',title='Adding pairs',objective='Recognize addition',kind='concept',blueprint=dict(summary='Add two pairs',keyPoints=['Two plus two is four'],prerequisites=[]),notes='# Add two pairs\n\nTwo plus two is four.\n\n$$\\frac{4}{2}=2$$',exercises=exercises,citations=[],authored=True)
    course=dict(id='course-test',slug='native-test',title='Native test course',topic='Test-only arithmetic fixture',description='Native interface verification fixture',level='beginner',status='ready',curation='manual',buildConfig={},color='#769826',units=[dict(id='unit-test',title='Addition',description='Start with pairs',lessons=[lesson])],sources=[],claims=[],researchNotes='',createdAt='2026-11-30T00:00:00.000Z',updatedAt='2026-11-30T00:00:00.000Z')
    (root/'courses/course-test.json').write_text(json.dumps(course))
    (root/'config.json').write_text(json.dumps(dict(unlimitedHearts=True,llmGrading=False)))

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--binary',default='target/debug/summer-camp');parser.add_argument('--output',default='/tmp/summer-camp-native-smoke');args=parser.parse_args()
    output=pathlib.Path(args.output);output.mkdir(parents=True,exist_ok=True)
    data=pathlib.Path(tempfile.mkdtemp(prefix='summer-camp-native-data-'));seed(data)
    env=os.environ.copy();env.pop('WAYLAND_DISPLAY',None);env['XDG_SESSION_TYPE']='x11';env['METAHARNESS_DIR']=str(data)
    displayfd_r,displayfd_w=os.pipe()
    xvfb=subprocess.Popen(['Xvfb','-displayfd',str(displayfd_w),'-screen','0','1440x1100x24','-nolisten','tcp'],pass_fds=(displayfd_w,),stdout=subprocess.DEVNULL,stderr=(output/'xvfb.log').open('w'))
    os.close(displayfd_w);display=os.read(displayfd_r,64).decode().strip();os.close(displayfd_r);env['DISPLAY']=':'+display
    app=None
    try:
        x11=ctypes.CDLL('libX11.so.6');xtst=ctypes.CDLL('libXtst.so.6')
        x11.XOpenDisplay.argtypes=[ctypes.c_char_p];x11.XOpenDisplay.restype=ctypes.c_void_p
        d=x11.XOpenDisplay(env['DISPLAY'].encode());assert d,'X display unavailable'
        xtst.XTestFakeMotionEvent.argtypes=[ctypes.c_void_p,ctypes.c_int,ctypes.c_int,ctypes.c_int,ctypes.c_ulong]
        xtst.XTestFakeButtonEvent.argtypes=[ctypes.c_void_p,ctypes.c_uint,ctypes.c_int,ctypes.c_ulong]
        x11.XFlush.argtypes=[ctypes.c_void_p]
        app=subprocess.Popen([str(pathlib.Path(args.binary).resolve())],env=env,stdout=(output/'app.log').open('w'),stderr=subprocess.STDOUT)
        serial=0
        def snapshot(name):
            nonlocal serial
            serial+=1;image=output/f'{serial:02}-{name}.png'
            subprocess.run(['import','-window','root',str(image)],env=env,check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            result=subprocess.run(['tesseract',str(image),'stdout','tsv'],capture_output=True,text=True,check=True)
            groups={}
            for word in csv.DictReader(io.StringIO(result.stdout),delimiter='\t'):
                if word.get('text','').strip():groups.setdefault((word['block_num'],word['par_num'],word['line_num']),[]).append(word)
            lines=[' '.join(w['text'] for w in words) for words in groups.values()]
            (image.with_suffix('.txt')).write_text('\n'.join(lines))
            return groups,lines
        def locate(groups,text):
            target=text.lower().split()
            for words in groups.values():
                tokens=[w['text'].lower() for w in words]
                for i in range(len(tokens)-len(target)+1):
                    if tokens[i:i+len(target)]==target:
                        selected=words[i:i+len(target)];return (sum(int(w['left'])+int(w['width'])/2 for w in selected)/len(selected),sum(int(w['top'])+int(w['height'])/2 for w in selected)/len(selected))
            return None
        def click(text):
            groups,lines=snapshot('before-click');point=locate(groups,text)
            assert point,f'Cannot find {text!r}: {lines}'
            xtst.XTestFakeMotionEvent(d,-1,int(point[0]),int(point[1]),0);x11.XFlush(d)
            xtst.XTestFakeButtonEvent(d,1,1,0);xtst.XTestFakeButtonEvent(d,1,0,0);x11.XFlush(d);time.sleep(0.6)
        def expect(text,name):
            for _ in range(10):
                assert app.poll() is None,f'Native app exited: {(output/"app.log").read_text()}'
                groups,lines=snapshot(name)
                if any(text.lower() in line.lower() for line in lines):print('PASS',name,flush=True);return
                time.sleep(0.3)
            raise AssertionError(f'Expected {text!r}: {lines}')
        time.sleep(3)
        expect('Welcome back','home')
        for nav,expected in [('Courses','Your courses'),('Create','What do you want to learn'),('Profile','Your learning'),('Settings','Agent driver'),('Import / Export','Portable course files')]:
            click(nav);expect(expected,'nav-'+nav.split()[0].lower())
        click('Courses');click('Open course');expect('Adding pairs','course-map')
        click('Open lesson');expect('Start exercises','lesson-notes')
        click('Start exercises')
        for i in range(3):
            click('True');click('Check answer');expect('Correct','answer-'+str(i+1));click('Continue')
        expect('Perfect session','results')
        progress=json.loads((data/'progress.json').read_text());assert progress['xp']>0;assert progress['lessons']['lesson-test']['completions']==1
        print('PASS progress persisted',progress['xp'],'XP',flush=True)
        print('Artifacts:',output,'Data:',data,flush=True)
    finally:
        if app:app.terminate()
        xvfb.terminate()
if __name__=='__main__':main()
