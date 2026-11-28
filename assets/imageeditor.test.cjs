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
    socket.send(JSON.stringify({id:++id,method:'Browser.close'}));
    await exited;
  } finally {
    if (socket) socket.close();
    if (browser && browser.exitCode === null) { browser.kill(); await exited; }
    fs.rmSync(directory, {recursive:true});
  }
});
