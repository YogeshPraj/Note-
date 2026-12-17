const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { test } = require('node:test');
const { runInNewContext } = require('node:vm');
const { join } = require('node:path');

test('only same-window page events reach the host', () => {
    const sent = [];
    let receive;
    const window = {
        addEventListener(type, handler) { if (type === 'message') receive = handler; },
        ipc: { postMessage(message) { sent.push(message); } },
    };
    runInNewContext(readFileSync(join(__dirname, 'whiteboard-bridge.js'), 'utf8'), { window });
    assert.deepEqual(sent, ['whiteboard-bridge-installed']);
    receive({ source: {}, data: { type: 'wb-ready' } });
    receive({ source: {}, data: { type: 'wb-state' } });
    receive({ source: null, data: null });
    receive({ source: null, data: { type: 'wb-ready' } });
    assert.equal(sent.length, 1);
    receive({ source: window, data: { type: 'wb-ready' } });
    assert.deepEqual(sent, ['whiteboard-bridge-installed', 'whiteboard-ready']);
    const state = { type: 'wb-state', tab: '42', content: '{"elements":[]}' };
    receive({ source: window, data: state });
    receive({ source: window, data: { type: 'wb-committed', token: '7:42' } });
    receive({ source: window, data: { type: 'wb-load', content: 'not outgoing' } });
    assert.deepEqual(sent.slice(2), [JSON.stringify(state), '{"type":"wb-committed","token":"7:42"}']);
});

test('real bundled whiteboard flushes edits before acknowledging the host', {
    skip: !process.env.NOTEPP_TEST_BROWSER, timeout: 90000,
}, async () => {
    const fs = require('node:fs/promises');
    const os = require('node:os');
    const { pathToFileURL } = require('node:url');
    const { execFile } = require('node:child_process');
    const { promisify } = require('node:util');
    const directory = await fs.mkdtemp(join(os.tmpdir(), 'notepp-gpui-whiteboard-'));
    try {
        const assets = join(__dirname, '..', '..', 'assets', 'whiteboard');
        let html = await fs.readFile(join(assets, 'whiteboard.html'), 'utf8');
        const bridge = await fs.readFile(join(__dirname, 'whiteboard-bridge.js'), 'utf8');
        html = html.replace('<head>', `<head><base href="${pathToFileURL(assets).href}/"><script>
            window.replies=[];window.ipc={postMessage:message=>replies.push(message)};
            ${bridge}
        </script>`);
        html = html.replace('</body>', `<pre id="result">pending</pre><script>
        (async()=>{
            const check=(condition,message)=>{if(!condition)throw Error(message);};
            const wait=async(test)=>{for(let i=0;i<200;i++){if(test())return;await new Promise(r=>setTimeout(r,25));}throw Error('whiteboard event timeout');};
            const events=()=>replies.filter(m=>m.startsWith('{')).map(JSON.parse);
            const post=data=>window.postMessage(data,'*');
            await wait(()=>replies.includes('whiteboard-ready'));
            window.noteppKeys=['000:121','010:70','100:83'];
            const scene={__wb__:true,version:2,elements:[],appState:{},files:{}};
            post({type:'wb-load',tab:'42',content:JSON.stringify(scene)});
            post({type:'wb-commit',token:'load:42'});
            await wait(()=>events().some(e=>e.type==='wb-committed'&&e.token==='load:42'));
            let done;
            window.addEventListener('message',e=>{if(e.data?.type==='wb-agent-done')done=e.data;});
            post({type:'wb-agent',id:1,op:{tool:'add_shapes',args:{shapes:[{id:'rectangle-42',type:'rectangle',x:10,y:20,width:100,height:50}]}}});
            await wait(()=>done?.id===1);
            check(!done.error,done.error);
            post({type:'wb-commit',token:'1:42'});
            await wait(()=>events().some(e=>e.type==='wb-committed'&&e.token==='1:42'));
            const first=events();
            const ack=first.findIndex(e=>e.type==='wb-committed'&&e.token==='1:42');
            const state=first.findLastIndex((e,i)=>i<ack&&e.type==='wb-state'&&e.tab==='42');
            check(state>=0&&state<ack,'state must precede commit acknowledgement');
            check(JSON.parse(first[state].content).elements.some(e=>e.id==='rectangle-42'),'committed drawing is missing');
            post({type:'wb-load',tab:'43',content:JSON.stringify(scene)});
            post({type:'wb-commit',token:'load:43'});
            await wait(()=>events().some(e=>e.type==='wb-committed'&&e.token==='load:43'));
            post({type:'wb-agent',id:2,op:{tool:'add_shapes',args:{shapes:[{id:'ellipse-43',type:'ellipse',x:30,y:40,width:60,height:60}]}}});
            await wait(()=>done?.id===2);
            check(!done.error,done.error);
            post({type:'wb-commit',token:'2:43'});
            await wait(()=>events().some(e=>e.type==='wb-committed'&&e.token==='2:43'));
            const second=events().filter(e=>e.type==='wb-state'&&e.tab==='43').at(-1);
            check(second&&JSON.parse(second.content).elements.every(e=>e.id!=='rectangle-42'),'previous tab leaked into the next drawing');
            check(JSON.parse(second.content).elements.some(e=>e.id==='ellipse-43'),'new drawing is missing');
            const f10=new KeyboardEvent('keydown',{key:'F10',keyCode:121,bubbles:true,cancelable:true});
            check(!window.dispatchEvent(f10)&&replies.includes('whiteboard-key:000:121'),'F10 did not reach host routing');
            const altgr=new KeyboardEvent('keydown',{key:'e',keyCode:69,ctrlKey:true,altKey:true,bubbles:true,cancelable:true});
            check(window.dispatchEvent(altgr),'unregistered AltGr-like input was intercepted');
            window.noteppKeys=['000:135'];replies.length=0;
            const oldKey=new KeyboardEvent('keydown',{key:'s',keyCode:83,ctrlKey:true,bubbles:true,cancelable:true});
            window.dispatchEvent(oldKey);
            check(!replies.includes('whiteboard-key:100:83'),'live rebind kept the old shell shortcut');
            const newKey=new KeyboardEvent('keydown',{key:'F24',keyCode:135,bubbles:true,cancelable:true});
            check(!window.dispatchEvent(newKey)&&replies.includes('whiteboard-key:000:135'),'live rebind missed the new shell shortcut');
            document.getElementById('result').textContent='passed';
        })().catch(error=>document.getElementById('result').textContent='FAILED: '+error.message);
        </script></body>`);
        const fixture = join(directory, 'fixture.html');
        await fs.writeFile(fixture, html);
        const { stdout } = await promisify(execFile)(process.env.NOTEPP_TEST_BROWSER, [
            '--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
            '--disable-background-networking', '--disable-extensions', '--disable-sync',
            '--allow-file-access-from-files', '--user-data-dir=' + join(directory, 'profile'),
            '--virtual-time-budget=15000', '--dump-dom', pathToFileURL(fixture).href,
        ], { windowsHide: true, timeout: 80000, maxBuffer: 8 * 1024 * 1024 });
        const result = stdout.match(/<pre id="result">([^<]*)<\/pre>/)?.[1];
        assert.equal(result, 'passed');
    } finally {
        await fs.rm(directory, { recursive: true, force: true });
    }
});
