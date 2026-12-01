#!/usr/bin/env python3
"""Exercise the actual native app in a private headless Wayland display and data directory.
Requires sway, grim, ImageMagick, Tesseract with English data, a C compiler,
wayland-scanner, libwayland-client development headers and a Vulkan software renderer.
Never reads or writes the user's ~/.metaharness data.
"""
import argparse, csv, io, json, os, pathlib, subprocess, tempfile, time

def seed(root):
    (root / 'courses').mkdir(parents=True)
    exercises=[dict(id=f'ex-{i}',type='true_false',prompt=f'Check {i+1}: two plus two is four.',answer=True,explanation='Two pairs make four.',tags=['addition'],difficulty=1) for i in range(3)]
    lesson=dict(id='lesson-test',title='Adding pairs',objective='Recognize addition',kind='concept',blueprint=dict(summary='Add two pairs',keyPoints=['Two plus two is four'],prerequisites=[]),notes='# Add two pairs\n\nTwo plus two is four.\n\n$$\\frac{4}{2}=2$$',exercises=exercises,citations=[],authored=True)
    course=dict(id='course-test',slug='native-test',title='Native test course',topic='Test-only arithmetic fixture',description='Native interface verification fixture',level='beginner',status='ready',curation='manual',buildConfig={},color='#769826',units=[dict(id='unit-test',title='Addition',description='Start with pairs',lessons=[lesson])],sources=[],claims=[],researchNotes='',createdAt='2026-11-30T00:00:00.000Z',updatedAt='2026-11-30T00:00:00.000Z')
    (root/'courses/course-test.json').write_text(json.dumps(course))
    (root/'config.json').write_text(json.dumps(dict(unlimitedHearts=True,llmGrading=False)))

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--binary',default='target/release/summer-camp');parser.add_argument('--output',default='/tmp/summer-camp-native-smoke');args=parser.parse_args()
    output=pathlib.Path(args.output);output.mkdir(parents=True,exist_ok=True)
    data=pathlib.Path(tempfile.mkdtemp(prefix='summer-camp-native-data-'));seed(data)
    runtime=tempfile.TemporaryDirectory(prefix='camp-native-wayland-')
    run=pathlib.Path(runtime.name)
    (run/'sway.conf').write_text('output * resolution 1440x1100 scale 1\ndefault_border none\nfor_window [app_id=".*"] fullscreen enable\nseat seat0 fallback true\n')
    env=os.environ.copy()
    for key in ('DISPLAY','WAYLAND_DISPLAY','SWAYSOCK'):env.pop(key,None)
    env.update(XDG_RUNTIME_DIR=str(run),WLR_BACKENDS='headless',WLR_LIBINPUT_NO_DEVICES='1',WLR_RENDERER='pixman',METAHARNESS_DIR=str(data))
    icds=list(pathlib.Path('/usr/share/vulkan/icd.d').glob('lvp_icd*.json'))
    if icds:env['VK_ICD_FILENAMES']=str(icds[0])
    sway=subprocess.Popen(['sway','-c',str(run/'sway.conf')],env=env,stdout=(output/'sway.log').open('w'),stderr=subprocess.STDOUT)
    app=None
    try:
        for _ in range(100):
            sockets=list(run.glob('sway-ipc*.sock'));displays=[p for p in run.glob('wayland-*') if not p.name.endswith('.lock')]
            if sockets and displays:break
            assert sway.poll() is None,'sway exited'
            time.sleep(.05)
        assert sockets and displays,'Wayland startup timed out'
        env['SWAYSOCK']=str(sockets[0]);env['WAYLAND_DISPLAY']=displays[0].name
        tools=pathlib.Path(__file__).resolve().parent
        subprocess.run(['wayland-scanner','client-header',str(tools/'virtual-pointer.xml'),str(run/'camp-virtual-pointer.h')],check=True)
        subprocess.run(['wayland-scanner','private-code',str(tools/'virtual-pointer.xml'),str(run/'protocol.c')],check=True)
        subprocess.run(['cc','-I'+str(run),str(tools/'wayland-click.c'),str(run/'protocol.c'),'-lwayland-client','-o',str(run/'click')],check=True)
        app=subprocess.Popen([str(pathlib.Path(args.binary).resolve())],env=env,stdout=(output/'app.log').open('w'),stderr=subprocess.STDOUT)
        serial=0
        def snapshot(name):
            nonlocal serial
            serial+=1;image=output/f'{serial:02}-{name}.png'
            subprocess.run(['grim',str(image)],env=env,check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            ocr=output/'ocr.png'
            subprocess.run(['magick',str(image),'-colorspace','Gray','-threshold','60%',str(ocr)],check=True)
            groups={}
            # Plain pixels retain faint labels; thresholding makes saturated
            # button faces legible to OCR. Coordinates remain unchanged.
            for variant,source in enumerate((image,ocr)):
                result=subprocess.run(['tesseract',str(source),'stdout','--psm','11','-c','tessedit_create_tsv=1'],capture_output=True,text=True,check=True)
                for word in csv.DictReader(io.StringIO(result.stdout),delimiter='\t'):
                    if word.get('text','').strip():groups.setdefault((variant,word['block_num'],word['par_num'],word['line_num']),[]).append(word)
            lines=[' '.join(w['text'] for w in words) for words in groups.values()]
            (image.with_suffix('.txt')).write_text('\n'.join(lines))
            return groups,lines
        def locate(groups,text):
            target=text.lower().split()
            for words in reversed(list(groups.values())):
                tokens=[w['text'].lower() for w in words]
                for i in range(len(tokens)-len(target)+1):
                    if tokens[i:i+len(target)]==target:
                        selected=words[i:i+len(target)];return (sum(int(w['left'])+int(w['width'])/2 for w in selected)/len(selected),sum(int(w['top'])+int(w['height'])/2 for w in selected)/len(selected))
            return None
        def tap(x,y):
            subprocess.run([str(run/'click'),str(int(x)),str(int(y))],env=env,check=True)
            time.sleep(.6)
        def click(text):
            groups,lines=snapshot('before-click');point=locate(groups,text)
            assert point,f'Cannot find {text!r}: {lines}'
            tap(*point)
        def expect(text,name):
            for _ in range(10):
                assert app.poll() is None,f'Native app exited: {(output/"app.log").read_text()}'
                groups,lines=snapshot(name)
                if any(text.lower() in line.lower() for line in lines):print('PASS',name,flush=True);return
                time.sleep(0.3)
            raise AssertionError(f'Expected {text!r}: {lines}')
        # Software Vulkan sometimes never presents its first frame. Relaunch
        # before driving any interactions, and fail if both launches stay black.
        for attempt in range(2):
            time.sleep(6)
            probe=output/'startup.png'
            subprocess.run(['grim',str(probe)],env=env,check=True)
            mean=subprocess.check_output(['magick',str(probe),'-format','%[fx:mean]','info:'],text=True)
            if float(mean)>.02:break
            app.terminate();app.wait(timeout=5)
            app=subprocess.Popen([str(pathlib.Path(args.binary).resolve())],env=env,stdout=(output/'app.log').open('w'),stderr=subprocess.STDOUT)
        else:raise AssertionError('Native app presented only black frames')
        expect('What are we learning today','home')
        for nav,y,expected in [('Courses',365,'Your courses'),('Create',264,'What do you want to learn'),('Profile',570,'Your learning'),('Settings',1000,'AUTHORING HARNESS'),('Import / Export',465,'Portable course files')]:
            tap(170,y);expect(expected,'nav-'+nav.split()[0].lower())
        tap(170,365);click('Open');expect('Addition','course-map')
        tap(648,538);expect('Start','lesson-panel');click('Start');expect('Two plus two is four','lesson-notes')
        click('Next')
        for i in range(3):
            click('True');click('Check');expect('Correct','answer-'+str(i+1));click('Next')
        expect('Perfect lesson','results')
        progress=json.loads((data/'progress.json').read_text());assert progress['xp']>0;assert progress['lessons']['lesson-test']['completions']==1
        print('PASS progress persisted',progress['xp'],'XP',flush=True)
        print('Artifacts:',output,'Data:',data,flush=True)
    finally:
        if app:app.terminate()
        sway.terminate()
        sway.wait(timeout=5)
        runtime.cleanup()
if __name__=='__main__':main()
