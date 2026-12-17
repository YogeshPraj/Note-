const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { pathToFileURL } = require('node:url');
const { spawn } = require('node:child_process');

test('picture paste preserves original pixels, editable overlays and merged output', {
  skip: !process.env.NOTEPP_TEST_BROWSER, timeout: 90000,
}, async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'notepp-picture-test-'));
  let browser, exited, socket;
  try {
    let html = fs.readFileSync(path.join(__dirname, 'imageeditor.html'), 'utf8');
    html = html.replace('/*image-agent*/', () => fs.readFileSync(path.join(__dirname, 'imageagent.js'), 'utf8'));
    html = html.replace('<script>', '<script>window.replies=[]; window.ipc={postMessage:m=>window.replies.push(m)};\n');
    const fixture = path.join(directory, 'fixture.html');
    fs.writeFileSync(fixture, html);
    browser = spawn(process.env.NOTEPP_TEST_BROWSER, [
      '--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
      '--disable-background-networking', '--disable-extensions', '--disable-sync',
      '--user-data-dir=' + path.join(directory, 'profile'), '--remote-debugging-port=0',
      pathToFileURL(fixture).href,
    ], { stdio: 'ignore', windowsHide: true });
    exited = new Promise(resolve => browser.once('exit', resolve));
    const deadline = Date.now() + 60000, activePort = path.join(directory, 'profile', 'DevToolsActivePort');
    while (!fs.existsSync(activePort)) {
      assert(browser.exitCode === null, 'browser exited before startup');
      assert(Date.now() < deadline, 'browser startup timeout');
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    const port = fs.readFileSync(activePort, 'utf8').split('\n')[0];
    const targets = await (await fetch('http://127.0.0.1:' + port + '/json/list')).json();
    socket = new WebSocket(targets.find(t => t.type === 'page').webSocketDebuggerUrl);
    await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
    let id = 0;
    const waiting = new Map();
    socket.onmessage = event => {
      const reply = JSON.parse(event.data), callback = waiting.get(reply.id);
      if (callback) { waiting.delete(reply.id); callback(reply); }
    };
    const evaluate = expression => new Promise((resolve, reject) => {
      const callId = ++id;
      waiting.set(callId, reply => {
        if (reply.error || reply.result.exceptionDetails) reject(new Error(JSON.stringify(reply)));
        else resolve(reply.result.result.value);
      });
      socket.send(JSON.stringify({ id: callId, method: 'Runtime.evaluate',
        params: { expression, awaitPromise: true, returnByValue: true } }));
    });
    while (!await evaluate('!!window.np')) {
      assert(Date.now() < deadline, 'picture page loading timeout');
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    await evaluate(`window.sample=(w,h,rgba)=>{
      const bytes=new Uint8Array(w*h*4); for(let i=0;i<bytes.length;i+=4) bytes.set(rgba,i);
      return btoa(String.fromCharCode(...bytes));
    };
    window.pixel=(x,y)=>Array.from(document.getElementById('pic').getContext('2d').getImageData(x,y,1,1).data);
    window.read=()=>{np.agent(7,{tool:'read_picture',args:{}}); const reply=JSON.parse(replies.filter(m=>m.startsWith('agent-done:')).at(-1).slice(11)); if(reply.error) throw Error(reply.error); return reply.result;};
    window.key=k=>window.dispatchEvent(new KeyboardEvent('keydown',{key:k,ctrlKey:true,bubbles:true,cancelable:true}));
    np.loadPixels(80,60,false,sample(80,60,[255,0,0,255]));
    np.pastePixels(20,10,sample(20,10,[0,0,255,255]));`);
    let state = await evaluate('read()');
    assert.equal(state.annotations.length, 1);
    assert.deepEqual([state.annotations[0].x, state.annotations[0].y, state.annotations[0].width, state.annotations[0].height], [30,25,20,10]);
    assert.deepEqual(await evaluate('[pixel(0,0),pixel(35,28)]'), [[255,0,0,255],[0,0,255,255]]);
    await evaluate(`window.drag=(x,y,toX,toY)=>{
      const ov=document.getElementById('ov'), r=ov.getBoundingClientRect(), scale=r.width/ov.width;
      const ev=(name,px,py)=>new MouseEvent(name,{button:0,clientX:r.left+px*scale,clientY:r.top+py*scale,bubbles:true});
      ov.dispatchEvent(ev('mousedown',x,y)); window.dispatchEvent(ev('mousemove',toX,toY)); window.dispatchEvent(ev('mouseup',toX,toY));
    };
    window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
    drag(40,30,44,34);`);
    assert.deepEqual((await evaluate('read()')).annotations.map(o=>[o.x,o.y,o.width,o.height]), [[34,29,20,10]]);
    await evaluate('drag(54,39,64,49)');
    assert.deepEqual((await evaluate('read()')).annotations.map(o=>[o.x,o.y,o.width,o.height]), [[34,29,30,20]]);
    await evaluate("key('z'); key('z')");
    assert.deepEqual((await evaluate('read()')).annotations.map(o=>[o.x,o.y,o.width,o.height]), [[30,25,20,10]]);
    const overlayId = state.annotations[0].id;
    await evaluate(`np.agent(8,{tool:'update_annotation',args:{id:${JSON.stringify(overlayId)},x:5,y:5,width:30,height:20}})`);
    assert.deepEqual(await evaluate('[pixel(6,6),pixel(40,30)]'), [[0,0,255,255],[255,0,0,255]]);
    await evaluate("key('z')");
    assert.equal((await evaluate('read()')).annotations[0].width, 20);
    await evaluate("key('y')");
    assert.equal((await evaluate('read()')).annotations[0].width, 30);
    await evaluate(`np.pastePixels(100,70,sample(100,70,[0,255,0,128]))`);
    state = await evaluate('read()');
    assert.deepEqual([state.width,state.height,state.annotations.length], [100,70,2]);
    assert.deepEqual(await evaluate('pixel(90,65)'), [127,255,127,255]);
    await evaluate("key('z')");
    state = await evaluate('read()');
    assert.deepEqual([state.width,state.height,state.annotations.length], [80,60,1]);
    await evaluate("key('y')");
    assert.deepEqual(await evaluate('pixel(90,65)'), [127,255,127,255]);
    await evaluate(`drag(50,35,50,35); window.dispatchEvent(new KeyboardEvent('keydown',{key:'Delete',bubbles:true,cancelable:true}));`);
    assert.deepEqual(await evaluate('pixel(90,65)'), [255,255,255,255]);
    await evaluate("key('z')");
    assert.equal((await evaluate('read()')).annotations.length, 2);
    await evaluate(`np.pastePixels(20000,1,''); np.pastePixels(8001,8000,''); np.pastePixels(20,10,'AA==')`);
    assert.equal((await evaluate('read()')).annotations.length, 2);
    assert.equal(await evaluate("replies.filter(m=>m.startsWith('error:')).length"), 3);
    await evaluate("document.getElementById('copy').click(); document.getElementById('save').click()");
    while (!await evaluate("replies.includes('save') && replies.some(m=>m.startsWith('copy-image:'))")) {
      assert(Date.now() < deadline, 'merged output timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    const output = await evaluate(`(async()=>{
      const copy=replies.filter(m=>m.startsWith('copy-image:')).at(-1).split(':');
      const bytes=atob(copy[3]), i=(65*Number(copy[1])+90)*4;
      const png=replies.filter(m=>m.startsWith('state:')).at(-1).split(':')[2];
      const image=new Image(); image.src='data:image/png;base64,'+png; await image.decode();
      const canvas=document.createElement('canvas'); canvas.width=image.width; canvas.height=image.height;
      canvas.getContext('2d').drawImage(image,0,0);
      return {copySize:copy.slice(1,3).map(Number),copyPixel:[...bytes.slice(i,i+4)].map(c=>c.charCodeAt(0)),
        pngSize:[image.width,image.height],pngPixel:Array.from(canvas.getContext('2d').getImageData(90,65,1,1).data),count:read().annotations.length};
    })()`);
    assert.deepEqual(output, {copySize:[100,70],copyPixel:[127,255,127,255],pngSize:[100,70],pngPixel:[127,255,127,255],count:2});
    await evaluate(`key('v'); const input=document.getElementById('textbox'); input.dispatchEvent(new KeyboardEvent('keydown',{key:'v',ctrlKey:true,bubbles:true,cancelable:true}))`);
    assert.equal(await evaluate("replies.filter(m=>m==='paste').length"), 1);
    await evaluate("replies.length=0; np.pastePixels(5,5,sample(5,5,[0,0,255,255])); key('w')");
    while (!await evaluate("replies.includes('shortcut:Ctrl+W')")) {
      assert(Date.now() < deadline, 'close shortcut flush timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert(await evaluate("replies.findIndex(m=>m.startsWith('state:1:')) < replies.indexOf('shortcut:Ctrl+W')"));
    assert.deepEqual(await evaluate(`(()=>{
      replies.length=0; const input=document.getElementById('textbox');
      const e=new KeyboardEvent('keydown',{key:'w',ctrlKey:true,bubbles:true,cancelable:true});
      input.dispatchEvent(e); return {prevented:e.defaultPrevented,replies:replies.slice()};
    })()`), {prevented:true,replies:['shortcut:Ctrl+W']});
    await evaluate(`replies.length=0; window.dispatchEvent(new KeyboardEvent('keydown',{key:'w',ctrlKey:true,shiftKey:true,bubbles:true})); window.dispatchEvent(new KeyboardEvent('keydown',{key:'w',bubbles:true}));`);
    assert.equal(await evaluate("replies.filter(m=>m==='shortcut:Ctrl+W').length"), 0);
    await evaluate('np.loadPixels(10,10,false,sample(10,10,[255,0,0,255]))');
    assert.equal((await evaluate('read()')).annotations.length, 0);
    assert(await evaluate("document.getElementById('undo').disabled"));
    await evaluate(`np.load('image/png',document.getElementById('pic').toDataURL().split(',')[1]); np.pastePixels(20,10,sample(20,10,[0,0,255,255]));`);
    assert.equal(await evaluate("replies.filter(m=>m.startsWith('error:')).length"), 1);
    await evaluate(`np.loadPixels(180,120,false,sample(180,120,[255,255,255,255]));
      document.querySelector('[data-tool="step"]').click();`);
    assert.equal(await evaluate("document.getElementById('size-label').textContent"), 'Number size');
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 16);
    await evaluate('drag(80,80,80,80)');
    assert.equal((await evaluate('read()')).annotations[0].number, 1);
    assert.deepEqual(await evaluate('pixel(97,80)'), [255,255,255,255], 'default marker must be smaller than the old radius');
    await evaluate('drag(94,94,107,107)');
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 30);
    assert.notDeepEqual(await evaluate('pixel(100,80)'), [255,255,255,255], 'dragging a corner must enlarge the rendered circle');
    assert.deepEqual(await evaluate('read().annotations.map(o=>[o.x,o.y,o.number])'), [[80,80,1]], 'resizing must retain centre and number');
    await evaluate(`document.querySelector('[data-tool="step"]').click();`);
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 30, 'corner resizing must update the next number size');
    await evaluate('drag(140,30,140,30)');
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 30);
    assert.notDeepEqual(await evaluate('pixel(160,30)'), [255,255,255,255], 'the next circle must use the resized radius');
    assert.deepEqual(await evaluate('read().annotations.map(o=>o.number)'), [1,2]);
    await evaluate("key('z')");
    await evaluate("key('z'); drag(80,80,80,80)");
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 16);
    await evaluate("key('y'); drag(80,80,80,80)");
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 30);
    await evaluate(`window.setSizeField=value=>{
      const input=document.getElementById('fsize'); input.value=value;
      input.dispatchEvent(new Event('input',{bubbles:true})); input.dispatchEvent(new Event('change',{bubbles:true}));
    }; setSizeField(12);`);
    assert.deepEqual(await evaluate('pixel(100,80)'), [255,255,255,255]);
    await evaluate(`document.querySelector('[data-tool="step"]').click();`);
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 12, 'editing a selected number size must update the next number size');
    await evaluate('drag(140,30,140,30)');
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 12);
    assert.deepEqual(await evaluate('pixel(154,30)'), [255,255,255,255], 'the next circle must use the field-adjusted radius');
    await evaluate("key('z')");
    await evaluate("key('z'); drag(80,80,80,80)");
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 30);
    await evaluate(`document.querySelector('[data-tool="step"]').click(); setSizeField(10); drag(140,80,140,80);
      document.querySelector('[data-tool="text"]').click();`);
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 22, 'number defaults must not change text defaults');
    await evaluate(`document.querySelector('[data-tool="select"]').click(); drag(140,80,140,80);`);
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 10);
    assert.deepEqual(await evaluate('read().annotations.map(o=>o.number)'), [1,2]);
    await evaluate('drag(149,89,141,81)');
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 8, 'drag resize must respect the minimum size');
    await evaluate(`document.querySelector('[data-tool="step"]').click(); drag(140,30,140,30);`);
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 8, 'subsequent numbers must inherit the clamped size');
    assert.deepEqual(await evaluate('read().annotations.map(o=>o.number)'), [1,2,3]);
    await evaluate(`drag(140,80,140,80); window.dispatchEvent(new KeyboardEvent('keydown',{key:'Delete',bubbles:true}));
      document.querySelector('[data-tool="step"]').click(); drag(30,30,30,30);`);
    assert.deepEqual(await evaluate('read().annotations.map(o=>o.number)'), [1,3,4], 'deleting a middle marker must not duplicate a number');
    await evaluate(`document.querySelector('[data-tool="resz"]').click();
      document.getElementById('rlock').checked=false;
      document.getElementById('rw').value=8001; document.getElementById('rh').value=8000;
      document.getElementById('rok').click();`);
    assert.deepEqual(await evaluate('[read().width,read().height]'), [180,120], 'manual resize must enforce the area limit before allocating');
    assert(await evaluate("replies.some(m=>m.startsWith('error:Canvas limit'))"));
    await evaluate(`np.document('101'); np.loadPixels(60,40,false,sample(60,40,[255,255,255,255]));
      document.querySelector('[data-tool="step"]').click(); setSizeField(12); drag(20,20,20,20); np.commit('roundtrip:101');`);
    while (!await evaluate("replies.includes('page-committed:roundtrip:101')")) {
      assert(Date.now() < deadline, 'tab switch commit timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    await evaluate(`window.roundtrip=JSON.parse(replies.filter(m=>m.startsWith('document-state:') && JSON.parse(m.slice(15)).tab==='101').at(-1).slice(15));
      np.document('102'); np.loadPixels(20,20,false,sample(20,20,[255,0,0,255]));
      np.document('101'); np.restore(roundtrip.scene,'image/png',roundtrip.content);
      np.agent(998,{tool:'read_picture',args:{}});`);
    while (!await evaluate("replies.some(m=>m.startsWith('agent-done:') && JSON.parse(m.slice(11)).id===998)")) {
      assert(Date.now() < deadline, 'tab round-trip restore timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert.deepEqual(await evaluate('read().annotations.map(o=>o.number)'), [1], 'tab round-trip must preserve editable objects');
    assert.equal(await evaluate("document.getElementById('undo').disabled"), false, 'tab round-trip must preserve undo');
    await evaluate(`document.querySelector('[data-tool="step"]').click()`);
    assert.equal(await evaluate("Number(document.getElementById('fsize').value)"), 12);
    await evaluate("np.flush()");
    while (!await evaluate("replies.some(m=>m.startsWith('document-state:') && JSON.parse(m.slice(15)).tab==='101')")) {
      assert(Date.now() < deadline, 'document state timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    await evaluate(`window.savedDocument=JSON.parse(replies.filter(m=>m.startsWith('document-state:') && JSON.parse(m.slice(15)).tab==='101').at(-1).slice(15));
      np.document('103'); np.restore(savedDocument.scene,'image/png',savedDocument.content);`);
    while (!await evaluate(`(()=>{np.agent(999,{tool:'read_picture',args:{}}); return replies.some(m=>m.startsWith('agent-done:') && JSON.parse(m.slice(11)).id===999)})()`)) {
      assert(Date.now() < deadline, 'editable scene restore timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert.deepEqual(await evaluate('read().annotations.map(o=>o.number)'), [1], 'persisted scene must restore editable objects');
    await evaluate("key('z')");
    assert.equal((await evaluate('read()')).annotations.length, 0, 'persisted scene must restore undo');
    await evaluate(`replies.length=0; document.querySelector('[data-tool="step"]').click(); drag(20,20,20,20); np.commit('55:103');`);
    while (!await evaluate("replies.includes('page-committed:55:103')")) {
      assert(Date.now() < deadline, 'page commit acknowledgement timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert(await evaluate(`replies.findIndex(m=>m.startsWith('document-state:')) < replies.indexOf('page-committed:55:103')`),
      'committing must deliver the last edit before acknowledgement');
    await evaluate(`replies.length=0; np.document('104'); np.restore(savedDocument.scene,'image/png',savedDocument.content);`);
    while (!await evaluate("replies.includes('document-loaded:104')")) {
      assert(Date.now() < deadline, 'stable document load acknowledgement timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    await evaluate("np.commit('load:104')");
    while (!await evaluate("replies.includes('page-committed:load:104')")) {
      assert(Date.now() < deadline, 'initial scene commit timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert(await evaluate("replies.indexOf('document-loaded:104') < replies.indexOf('page-committed:load:104')"));
    await evaluate(`replies.length=0; np.document('105'); np.load('image/png','AAAA');`);
    while (!await evaluate("replies.some(m=>m.startsWith('error:This picture could not be read'))")) {
      assert(Date.now() < deadline, 'corrupt picture load failure timeout');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    await evaluate("np.commit('load:105')");
    assert(!await evaluate("replies.includes('document-loaded:105') || replies.includes('page-committed:load:105')"),
      'corrupt image loads must never acknowledge readiness or a successful commit');
    socket.send(JSON.stringify({id:++id,method:'Browser.close'}));
    await exited;
  } finally {
    if (socket) socket.close();
    if (browser && browser.exitCode === null) { browser.kill(); await exited; }
    fs.rmSync(directory, {recursive:true});
  }
});
