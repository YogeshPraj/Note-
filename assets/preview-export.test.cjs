const test = require('node:test');
const assert = require('node:assert/strict');
const { dimensions } = require('./preview-export.js');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { pathToFileURL } = require('node:url');
const { spawn } = require('node:child_process');

test('single-image exports reject unsafe or oversized canvas dimensions', () => {
  assert.deepEqual(dimensions(800, 4000), { width: 800, height: 4000 });
  for (const [w, h] of [[0, 4], [4, Infinity], [32768, 1], [8000, 8001], [NaN, 1]]) {
    assert.throws(() => dimensions(w, h), /too large/);
  }
});

test('rendered Markdown exports full-height PNG, editable PDF HTML and diagram images', {
  skip: !process.env.NOTEPP_TEST_BROWSER,
  timeout: 90000,
}, async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'notepp-preview-test-'));
  try {
    const script = source => '<script>' + source.replace(/<\/script/gi, '<\\/script') + '</script>';
    const init = `window.exportReplies = []; window.ipc = {postMessage: m => {
      if (m.startsWith('preview-export:')) window.exportReplies.push(JSON.parse(m.slice(15)));
    }};`;
    let html = fs.readFileSync(path.join(__dirname, 'preview.html'), 'utf8');
    html = html.replace('</head>', () => script(init) +
      script(fs.readFileSync(path.join(__dirname, 'preview-export.js'), 'utf8')) +
      script(fs.readFileSync(path.join(__dirname, 'html2canvas.min.js'), 'utf8')) +
      script(fs.readFileSync(path.join(__dirname, 'mermaid.min.js'), 'utf8')) + '</head>');
    const scenario = `(async () => {
      const output = document.createElement('pre'); output.id = 'export-test-result'; document.body.appendChild(output);
      try {
        const cv = document.createElement('canvas'); cv.width = 40; cv.height = 30;
        cv.getContext('2d').fillStyle = '#ff0000'; cv.getContext('2d').fillRect(0, 0, 40, 30);
        window.noteppExport.configure([
          {id:3390,label:'PDF...',tooltip:'PDF'}, {id:3391,label:'DOCX...',tooltip:'DOCX'},
          {id:3392,label:'PNG...',tooltip:'PNG'}, {id:3393,label:'Clipboard',tooltip:'Clipboard'},
          {id:3394,label:'As Image',tooltip:'Image'}
        ]);
        window.noteppExport.setEnabled(true);
        const content = '<h1>Selectable heading</h1><p><strong>Editable text</strong></p>' +
          '<img src="' + cv.toDataURL() + '" alt="red sample">' +
          '<pre class="mermaid">graph LR\\n A[Client]-->|Token|B[API]</pre>' +
          '<table><tr><th>Permission</th></tr><tr><td>access_as_user</td></tr></table>' +
          Array.from({length:45}, (_,i) => '<p>Paragraph ' + i + '</p>').join('') +
          '<p>FULL DOCUMENT END</p>';
        window.np.render('markdown', content);
        document.getElementById('md').scrollTop = 500;
        for (const action of ['pdf','docx','png','clipboard']) {
          await window.noteppExport.capture({id:window.exportReplies.length + 1, action, sources:['sample.png']});
        }
        const results = window.exportReplies;
        const pngReply = results.find(r => r.png);
        const image = new Image(); image.src = 'data:image/png;base64,' + pngReply.png; await image.decode();
        const pngWidth = image.naturalWidth, pngHeight = image.naturalHeight;
        const diagram = results.find(r => r.images).images.find(i => i.source.includes('graph LR'));
        const diagramImage = new Image(); diagramImage.src = 'data:image/png;base64,' + diagram.png; await diagramImage.decode();
        const diagramCanvas = document.createElement('canvas'); diagramCanvas.width = diagramImage.width; diagramCanvas.height = diagramImage.height;
        const ctx = diagramCanvas.getContext('2d'); ctx.drawImage(diagramImage, 0, 0);
        const pixels = ctx.getImageData(0,0,diagramImage.width,diagramImage.height).data;
        let darkPixels = 0;
        for (let i=0;i<pixels.length;i+=4) if(pixels[i]<100 && pixels[i+1]<100 && pixels[i+2]<100) darkPixels++;
        output.textContent = JSON.stringify({results, pngWidth, pngHeight, darkPixels,
          scrollTop:document.getElementById('md').scrollTop,
          visible:!document.getElementById('exports').classList.contains('hidden')});
      } catch(error) { output.textContent = JSON.stringify({failure:error.message}); }
    })();`;
    const bodyEnd = html.lastIndexOf('</body>');
    html = html.slice(0, bodyEnd) + script(scenario) + html.slice(bodyEnd);
    const fixture = path.join(directory, 'fixture.html');
    fs.writeFileSync(fixture, html);
    const browser = spawn(process.env.NOTEPP_TEST_BROWSER, [
      '--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
      '--disable-background-networking', '--disable-extensions', '--disable-sync',
      '--user-data-dir=' + path.join(directory, 'profile'), '--remote-debugging-port=0',
      pathToFileURL(fixture).href,
    ], { stdio: 'ignore', windowsHide: true });
    const exited = new Promise(resolve => browser.once('exit', resolve));
    let socket;
    let data;
    try {
      const activePort = path.join(directory, 'profile', 'DevToolsActivePort');
      const deadline = Date.now() + 60000;
      while (!fs.existsSync(activePort)) {
        assert(browser.exitCode === null, 'headless browser exited before startup');
        assert(Date.now() < deadline, 'headless browser startup timeout');
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      const port = fs.readFileSync(activePort, 'utf8').split('\n')[0];
      const targets = await (await fetch('http://127.0.0.1:' + port + '/json/list')).json();
      const target = targets.find(t => t.type === 'page');
      assert(target, 'test page was not created');
      socket = new WebSocket(target.webSocketDebuggerUrl);
      await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
      let id = 0;
      const waiting = new Map();
      socket.onmessage = event => {
        const message = JSON.parse(event.data);
        const callback = waiting.get(message.id);
        if (callback) { waiting.delete(message.id); callback(message); }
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
      while (true) {
        const raw = await evaluate("document.getElementById('export-test-result')?.textContent || ''");
        if (raw) { data = JSON.parse(raw); break; }
        assert(Date.now() < deadline, 'export rendering timeout');
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      socket.send(JSON.stringify({ id: ++id, method: 'Browser.close' }));
      await exited;
    } finally {
      if (socket) socket.close();
      if (browser.exitCode === null) { browser.kill(); await exited; }
    }
    assert(!data.failure, data.failure);
    assert.equal(data.results.length, 4);
    assert(data.results.every(r => !r.error), JSON.stringify(data.results.filter(r => r.error)));
    assert(data.pngWidth >= 800);
    assert(data.pngHeight > 1800, 'PNG must include content below the viewport');
    assert(data.darkPixels > 50, 'diagram labels must be painted, not just shapes');
    assert(data.scrollTop > 0, 'capture must not reset preview scroll');
    assert(data.visible);
    const pdf = data.results[0];
    assert(pdf.html.includes('Selectable heading') && pdf.html.includes('FULL DOCUMENT END'));
    assert(!pdf.html.includes('class="tb"'), 'hover controls must not be exported');
    const docx = data.results[1];
    assert.equal(docx.images.length, 2);
    assert(docx.images.every(i => Buffer.from(i.png, 'base64').subarray(1, 4).toString() === 'PNG'));
    assert(data.results[3].text.includes('FULL DOCUMENT END'));
    console.log('Verified full-document capture, embedded image/diagram PNGs, HTML text and preserved scroll.');
    if (process.env.NOTEPP_TEST_EXPORT_DIR) {
      fs.writeFileSync(path.join(process.env.NOTEPP_TEST_EXPORT_DIR, 'preview-export.html'), pdf.html);
      fs.writeFileSync(path.join(process.env.NOTEPP_TEST_EXPORT_DIR, 'preview-export.png'), Buffer.from(data.results[2].png, 'base64'));
    }
  } finally {
    fs.rmSync(directory, { recursive: true });
  }
});
