const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

test('picture shell keys override legacy handlers without stealing engine undo or textbox paste', () => {
    const sent = [], listeners = [];
    const window = {
        noteppKeys: ['100:83', '100:87', '000:121', '010:70', '111:34'],
        ipc: { postMessage: message => sent.push(message) },
        addEventListener: (type, listener) => { if (type === 'keydown') listeners.push(listener); },
    };
    vm.runInNewContext(fs.readFileSync(path.join(__dirname, 'image-bridge.js'), 'utf8'), { window });
    const press = overrides => {
        let stopped = false, legacy = false;
        const event = { key: 's', keyCode: 83, ctrlKey: true, altKey: false, shiftKey: false,
            preventDefault() { this.prevented = true; }, stopImmediatePropagation() { stopped = true; }, ...overrides };
        listeners[0](event);
        if (!stopped) legacy = true;
        return { prevented: !!event.prevented, legacy };
    };
    assert.deepEqual(press({}), { prevented: true, legacy: false });
    assert.deepEqual(sent.splice(0), ['page-key:100:83']);
    window.noteppKeys = ['111:34'];
    assert.deepEqual(press({}), { prevented: true, legacy: false }, 'an overridden Save must not fall through to the hardcoded page Save');
    assert.deepEqual(sent, []);
    assert.deepEqual(press({ key: 'PageDown', keyCode: 34, altKey: true, shiftKey: true }), { prevented: true, legacy: false });
    assert.deepEqual(sent.splice(0), ['page-key:111:34']);
    for (const key of ['z', 'y', 'v', 'c']) {
        assert.deepEqual(press({ key, keyCode: key.toUpperCase().charCodeAt(0) }), { prevented: false, legacy: true });
    }
    window.noteppImageKeys = ['100:90'];
    assert.deepEqual(press({ key: 'z', keyCode: 90 }), { prevented: true, legacy: false });
    assert.deepEqual(sent.splice(0), ['page-key:100:90']);
    assert.deepEqual(press({ key: 'z', keyCode: 90, target: { closest: () => ({}) } }), { prevented: false, legacy: true },
        'textbox editing keeps its own undo even when the picture has a shell Undo command');
    window.noteppImageKeys = ['100:89'];
    assert.deepEqual(press({ key: 'z', keyCode: 90 }), { prevented: false, legacy: true }, 'a live rebind must release the old picture command');
    assert.deepEqual(press({ key: 'y', keyCode: 89 }), { prevented: true, legacy: false });
    assert.deepEqual(sent.splice(0), ['page-key:100:89']);
    assert.deepEqual(press({ isComposing: true }), { prevented: false, legacy: true });
    assert.deepEqual(press({ key: 'e', keyCode: 69, altKey: true }), { prevented: false, legacy: true }, 'unregistered AltGr-like input stays in the page');
    assert.deepEqual(sent, []);
});

test('picture command state reports actual enabled buttons and suppresses unchanged reports', () => {
    const sent = [], buttons = Object.fromEntries(['copy', 'undo', 'redo', 'del'].map(id => [id, { disabled: true }]));
    let notify;
    class MutationObserver {
        constructor(callback) { notify = callback; }
        observe() {}
    }
    vm.runInNewContext(fs.readFileSync(path.join(__dirname, 'image-controls.js'), 'utf8'), {
        document: { getElementById: id => buttons[id] }, window: { ipc: { postMessage: value => sent.push(value) } }, MutationObserver,
    });
    buttons.copy.disabled = false;
    notify();
    buttons.undo.disabled = buttons.del.disabled = false;
    notify();
    notify();
    buttons.undo.disabled = buttons.del.disabled = true;
    buttons.redo.disabled = false;
    notify();
    assert.deepEqual(sent, ['image-controls:0000', 'image-controls:1000', 'image-controls:1101', 'image-controls:1010']);
});

test('real picture page and GPUI bridge commit textbox edits once before a shell save', {
    skip: !process.env.NOTEPP_TEST_BROWSER, timeout: 90000,
}, async () => {
    const os = require('node:os');
    const { pathToFileURL } = require('node:url');
    const { execFile } = require('node:child_process');
    const { promisify } = require('node:util');
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'notepp-gpui-picture-'));
    try {
        let html = fs.readFileSync(path.join(__dirname, '..', '..', 'assets', 'imageeditor.html'), 'utf8');
        html = html.replace('/*image-agent*/', () => fs.readFileSync(path.join(__dirname, '..', '..', 'assets', 'imageagent.js'), 'utf8'));
        const bridge = fs.readFileSync(path.join(__dirname, 'image-bridge.js'), 'utf8');
        html = html.replace('<head>', `<head><script>
            window.replies=[];window.noteppKeys=['100:83','100:87'];
            window.ipc={postMessage:message=>{
                replies.push(message);
                if(message==='page-key:100:83')window.np.commit('save:42');
                if(message==='page-key:100:87')window.np.commit('close:42');
            }};
            ${bridge}
        </script>`);
        html = html.replace('</body>', `<pre id="result">pending</pre><script>
        ${fs.readFileSync(path.join(__dirname, 'image-controls.js'), 'utf8')}
        (async()=>{
            const check=(condition,message)=>{if(!condition)throw Error(message);};
            const wait=async(test)=>{for(let i=0;i<200;i++){if(test())return;await new Promise(r=>setTimeout(r,25));}throw Error('picture event timeout');};
            const key=(name,code)=>window.dispatchEvent(new KeyboardEvent('keydown',{key:name,keyCode:code,ctrlKey:true,bubbles:true,cancelable:true}));
            const picture=document.createElement('canvas');picture.width=80;picture.height=60;
            np.document('42');np.restore('','image/png',picture.toDataURL().split(',')[1]);
            await wait(()=>replies.includes('document-loaded:42'));
            np.commit('load:42');await wait(()=>replies.includes('page-committed:load:42'));
            await wait(()=>replies.includes('image-controls:1000'));
            document.querySelector('[data-tool="text"]').click();
            const overlay=document.getElementById('ov'),bounds=overlay.getBoundingClientRect();
            overlay.dispatchEvent(new MouseEvent('mousedown',{button:0,clientX:bounds.left+20,clientY:bounds.top+20,bubbles:true}));
            window.dispatchEvent(new MouseEvent('mouseup',{button:0,bubbles:true}));
            const textbox=document.getElementById('textbox');
            check(textbox.style.display!=='none','text editing did not start');
            textbox.value='Committed textbox';
            replies.length=0;key('s',83);
            await wait(()=>replies.includes('page-committed:save:42'));
            const ack=replies.indexOf('page-committed:save:42');
            const state=replies.findLastIndex((message,index)=>index<ack&&message.startsWith('document-state:'));
            check(state>=0,'picture state must precede save acknowledgement');
            const data=JSON.parse(replies[state].slice(15)),scene=JSON.parse(data.scene);
            check(data.tab==='42'&&data.edited,'wrong document or missing dirty state');
            check(scene.current.objects.some(object=>object.text==='Committed textbox'),'textbox edit was lost');
            await wait(()=>replies.some(message=>message.startsWith('image-controls:11')));
            check(replies.filter(message=>message==='page-key:100:83').length===1&&!replies.includes('save'),'Save reached both host and legacy handler');
            replies.length=0;key('w',87);
            await wait(()=>replies.includes('page-committed:close:42'));
            check(!replies.includes('shortcut:Ctrl+W'),'Close reached the legacy handler too');
            window.noteppKeys=[];replies.length=0;key('s',83);key('w',87);
            await new Promise(resolve=>setTimeout(resolve,200));
            check(replies.length===0,'overridden keys still triggered page defaults');
            document.getElementById('undo').click();
            await wait(()=>replies.some(message=>message.startsWith('image-controls:101')));
            np.commit('undo:42');await wait(()=>replies.includes('page-committed:undo:42'));
            const undone=JSON.parse(replies.findLast(message=>message.startsWith('document-state:')).slice(15));
            check(!JSON.parse(undone.scene).current.objects.some(object=>object.text==='Committed textbox'),'shell Undo did not restore the picture');
            document.getElementById('result').textContent='passed';
        })().catch(error=>document.getElementById('result').textContent='FAILED: '+error.message);
        </script></body>`);
        const fixture = path.join(directory, 'fixture.html');
        fs.writeFileSync(fixture, html);
        const { stdout } = await promisify(execFile)(process.env.NOTEPP_TEST_BROWSER, [
            '--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
            '--disable-background-networking', '--disable-extensions', '--disable-sync',
            '--user-data-dir=' + path.join(directory, 'profile'), '--virtual-time-budget=15000',
            '--dump-dom', pathToFileURL(fixture).href,
        ], { windowsHide: true, timeout: 80000, maxBuffer: 8 * 1024 * 1024 });
        assert.equal(stdout.match(/<pre id="result">([^<]*)<\/pre>/)?.[1], 'passed');
    } finally {
        fs.rmSync(directory, { recursive: true, force: true });
    }
});
