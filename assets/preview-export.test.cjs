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

test('preview exports and JSON rendering survive lazy loading and document switching', {
  skip: !process.env.NOTEPP_TEST_BROWSER,
  timeout: 90000,
}, async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'notepp-preview-test-'));
  try {
    const script = source => '<script>' + source.replace(/<\/script/gi, '<\\/script') + '</script>';
    const init = `window.exportReplies = []; window.previewMessages = []; window.ipc = {postMessage: m => {
      window.previewMessages.push(m);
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
          '<table><thead><tr><th>Permission</th><th>Description</th></tr></thead><tbody>' +
          Array.from({length:36}, (_,i) => '<tr><td>ROW' + i + '</td><td>' +
            'Review text about formatting and content. '.repeat(12) + ' END' + i + '</td></tr>').join('') +
          '</tbody></table><h2>AFTER_TABLE_HEADING</h2>' +
          Array.from({length:45}, (_,i) => '<p>Paragraph ' + i + '</p>').join('') +
          '<p>Café Ελληνικά Русский हिन्दी 中文 ✅ ❌ 🟡</p>' +
          '<p>FULL DOCUMENT END</p>';
        window.np.render('markdown', content);
        document.getElementById('md').scrollTop = 500;
        for (const action of ['pdf','docx','png','clipboard']) {
          await window.noteppExport.capture({id:window.exportReplies.length + 1, action, sources:['sample.png']});
          if (action === 'pdf') {
            const snapshot = document.getElementById('print-export');
            if (!snapshot || snapshot.querySelector('.tb')) throw new Error('Invalid print-only snapshot');
            if (snapshot.querySelector('.cw').style.height) throw new Error('Screen height frozen in print copy');
            const svg = snapshot.querySelector('svg');
            for (const node of svg.querySelectorAll('[marker-end]')) {
              const id = node.getAttribute('marker-end').match(/#([^)]*)/)[1];
              if (!svg.querySelector('[id="' + id + '"]')) throw new Error('Print arrow refers to hidden preview');
            }
            document.querySelector('#md > h1').textContent = 'LIVE CHANGE';
            if (!snapshot.textContent.includes('Selectable heading')) throw new Error('Print snapshot was not frozen');
            document.querySelector('#md > h1').textContent = 'Selectable heading';
            await window.noteppExport.capture({id:99, action:'pdf', sources:['sample.png']});
            if (!window.exportReplies.pop().error.includes('running')) throw new Error('Concurrent print accepted');
            window.noteppExport.finishPdf(99);
            if (!document.getElementById('print-export')) throw new Error('Stale completion removed current snapshot');
            window.noteppExport.cancelPdf(99);
            if (window.noteppExport.finishPdf(1) !== false) throw new Error('Stale cancellation affected active print');
            if (document.getElementById('print-export')) throw new Error('Print snapshot was not released');
          }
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
        output.textContent = JSON.stringify({results:results.slice(), pngWidth, pngHeight, darkPixels,
          scrollTop:document.getElementById('md').scrollTop,
          visible:!document.getElementById('preview-exports').classList.contains('hidden')});
        const tall = '<table><thead><tr><th>Task</th><th>Comment</th></tr></thead><tbody><tr><td>TALL_START</td><td>' +
          Array.from({length:300}, (_,i) => 'SEGMENT' + i + ' explanation text ').join('') +
          ' TALL_END</td></tr></tbody></table>';
        window.np.render('markdown', content.replace('<p>FULL DOCUMENT END</p>', tall + '<p>FULL DOCUMENT END</p>'));
        await window.noteppExport.capture({id:100, action:'pdf', sources:['sample.png']});
        if (window.exportReplies.at(-1).error) throw new Error(window.exportReplies.at(-1).error);
        window.pdfReady = true;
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
    let printed;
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
      const request = (method, params) => new Promise((resolve, reject) => {
        const callId = ++id;
        waiting.set(callId, reply => {
          if (reply.error || reply.result.exceptionDetails) reject(new Error(JSON.stringify(reply)));
          else resolve(reply.result);
        });
        socket.send(JSON.stringify({ id: callId, method, params }));
      });
      const evaluate = async expression => (await request('Runtime.evaluate',
        {expression, awaitPromise:true, returnByValue:true})).result.value;
      while (true) {
        const raw = await evaluate("document.getElementById('export-test-result')?.textContent || ''");
        if (raw) { data = JSON.parse(raw); break; }
        assert(Date.now() < deadline, 'export rendering timeout');
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      assert(!data.failure, data.failure);
      while (!await evaluate('window.pdfReady === true')) {
        assert(Date.now() < deadline, 'print snapshot readiness timeout');
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      await request('Emulation.setEmulatedMedia', {media:'print'});
      const layout = await evaluate(`(() => {
        const host = document.getElementById('print-export');
        return {shown:getComputedStyle(host).display, header:getComputedStyle(document.getElementById('hdr')).display,
          position:getComputedStyle(host.firstElementChild).position,
          overflow:getComputedStyle(host.querySelector('.sc')).overflow,
          text:host.innerText};
      })()`);
      assert.equal(layout.shown, 'block');
      assert.equal(layout.header, 'none');
      assert.equal(layout.position, 'static');
      assert.equal(layout.overflow, 'visible');
      assert(layout.text.includes('SEGMENT299') && layout.text.includes('FULL DOCUMENT END'));
      printed = Buffer.from((await request('Page.printToPDF', {preferCSSPageSize:true, printBackground:true})).data, 'base64');
      assert(printed.subarray(0, 5).toString() === '%PDF-');
      await evaluate('window.noteppExport.cancelPdf(100)');
      assert.equal(await evaluate('window.noteppExport.finishPdf(100)'), true, 'cancellation must prevent the native save');
      assert(await evaluate("document.getElementById('print-export') === null"));
      await request('Emulation.setEmulatedMedia', {media:'screen'});
      const json = {preview:'JSON regression check', enabled:true, count:3,
        items:['alpha','beta','gamma'], nested:{message:'Tree content must be visible'}};
      const renderJson = value => evaluate('window.np.render("json",' + JSON.stringify(JSON.stringify(value)) + ')');
      const visibleText = id => evaluate(`(() => {
        const node = document.getElementById(${JSON.stringify(id)});
        if (getComputedStyle(node).display === 'none') throw new Error('Expected visible preview');
        return node.innerText;
      })()`);
      await renderJson({stale:'Must be replaced while the library loads'});
      assert((await visibleText('msg')).includes('Loading the JSON viewer'));
      assert(await evaluate('window.previewMessages.includes("need-jsoneditor")'));
      await renderJson(json);
      const icons = 'data:image/svg+xml;base64,' + fs.readFileSync(path.join(__dirname, 'jsoneditor-icons.svg')).toString('base64');
      const css = fs.readFileSync(path.join(__dirname, 'jsoneditor.min.css'), 'utf8')
        .replaceAll('./img/jsoneditor-icons.svg', icons).replaceAll('img/jsoneditor-icons.svg', icons);
      await evaluate(`(() => {
        const style = document.createElement('style'); style.textContent = ${JSON.stringify(css)};
        document.head.appendChild(style);
      })()`);
      for (const library of ['json5.min.js', 'jsoneditor.min.js']) {
        await evaluate(fs.readFileSync(path.join(__dirname, library), 'utf8'));
      }
      await evaluate('window.np.jsonLoaded()');
      assert(await evaluate('!!document.querySelector("#je .jsoneditor-expand-all")'),
        await evaluate('document.getElementById("msg").textContent'));
      await evaluate('document.querySelector("#je .jsoneditor-expand-all").click()');
      const tree = await visibleText('je');
      for (const value of ['JSON regression check', 'true', 'alpha', 'beta', 'gamma', 'Tree content must be visible']) {
        assert(tree.includes(value), 'Missing JSON tree content: ' + value);
      }
      assert(!tree.includes('Must be replaced'));
      json.nested.message = 'Updated nested value';
      await renderJson(json);
      assert((await visibleText('je')).includes('Updated nested value'), 'JSON update must retain expanded nodes');
      await evaluate('window.np.render("markdown","<h1>Markdown switch check</h1>")');
      assert((await visibleText('md')).includes('Markdown switch check'));
      await renderJson(json);
      assert((await visibleText('je')).includes('Updated nested value'));
      await evaluate('window.np.render("json", "{broken")');
      assert((await visibleText('jerr')).includes('JSON parse error'));
      for (const value of [{recovered:'Valid again'}, ['array entry', 42], null, true, 'scalar value']) {
        await renderJson(value);
        assert((await visibleText('je')).trim().length > 0, 'Valid JSON must recover after a syntax error');
      }
      assert(!await evaluate('window.previewMessages.some(m => m.startsWith("json:"))'),
        'Rendering must not send spurious source edits');
      console.log('Verified JSON lazy loading, expanded tree, updates, Markdown switching, syntax errors, recovery and root values.');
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
    assert.equal(pdf.printReady, true);
    assert.equal(pdf.html, undefined, 'PDF must use the existing WebView, not a second HTML renderer');
    const docx = data.results[1];
    assert.equal(docx.images.length, 2);
    assert(docx.images.every(i => Buffer.from(i.png, 'base64').subarray(1, 4).toString() === 'PNG'));
    assert(data.results[3].text.includes('FULL DOCUMENT END'));
    console.log('Verified native-print snapshot, Chromium print output, existing PNG/DOCX/copy paths and preserved scroll.');
    if (process.env.NOTEPP_TEST_EXPORT_DIR) {
      fs.writeFileSync(path.join(process.env.NOTEPP_TEST_EXPORT_DIR, 'preview-export.pdf'), printed);
      fs.writeFileSync(path.join(process.env.NOTEPP_TEST_EXPORT_DIR, 'preview-export.png'), Buffer.from(data.results[2].png, 'base64'));
    }
  } finally {
    fs.rmSync(directory, { recursive: true });
  }
});
