/* Complete-document exports. The host supplies the destination; this page never writes a file. */
(function (root) {
  'use strict';
  const MAX_PIXELS = 64000000;
  const MAX_SIDE = 32767;
  const actions = ['pdf', 'docx', 'png', 'clipboard', 'image'];
  let busy = false;
  let cancelled = false;
  let enabled = false;
  let printId = null;

  function finishPdf(id) {
    if (printId !== id) return true;
    const wasCancelled = cancelled;
    document.getElementById('print-export')?.remove();
    printId = null;
    reset();
    return wasCancelled;
  }
  function reset() {
    busy = false;
    document.querySelectorAll('#preview-exports button').forEach(b => { b.disabled = false; });
    document.getElementById('export-status').textContent = '';
    document.getElementById('export-cancel').classList.add('hidden');
  }
  function printSvg(svg, suffix) {
    // SVG references must not resolve into the hidden live preview's duplicate IDs.
    const nodes = [svg, ...svg.querySelectorAll('*')];
    const ids = new Map(nodes.filter(node => node.id).map(node => [node.id, node.id + suffix]));
    const references = text => text.replace(/url\(\s*(['"]?)#([^)'"\s]+)\1\s*\)/g,
      (match, quote, id) => ids.has(id) ? 'url(#' + ids.get(id) + ')' : match);
    for (const node of nodes) {
      for (const attribute of [...node.attributes]) {
        let value = references(attribute.value);
        if (attribute.localName === 'href' && ids.has(value.slice(1)) && value.startsWith('#')) {
          value = '#' + ids.get(value.slice(1));
        }
        node.setAttribute(attribute.name, value);
      }
      if (node.id) node.id = ids.get(node.id);
      if (node.tagName.toLowerCase() === 'style') {
        let css = references(node.textContent);
        for (const [id, replacement] of [...ids].sort((a, b) => b[0].length - a[0].length)) {
          const escaped = id.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
          css = css.replace(new RegExp('#' + escaped + '(?![\\w-])', 'g'), '#' + replacement);
        }
        node.textContent = css;
      }
    }
    svg.style.width = svg.viewBox.baseVal.width + 'px';
    svg.style.height = 'auto'; svg.style.maxWidth = '100%';
  }
  async function preparePdf(original, request) {
    if (original.querySelectorAll('img').length !== request.sources.length) {
      throw new Error('Preview image list changed; refresh and retry.');
    }
    const host = document.createElement('div'); host.id = 'print-export';
    const clone = original.cloneNode(true);
    clone.querySelectorAll('.tb, .ln').forEach(node => node.remove());
    const originals = [...original.querySelectorAll('img')];
    for (const [index, image] of [...clone.querySelectorAll('img')].entries()) {
      image.src = 'data:image/png;base64,' + imagePng(originals[index]);
      image.removeAttribute('srcset');
    }
    clone.querySelectorAll('.mermaid svg').forEach((svg, index) => printSvg(svg, '-print-' + request.id + '-' + index));
    host.appendChild(clone); document.body.appendChild(host);
    printId = request.id;
    await Promise.all([...clone.querySelectorAll('img')].map(image => image.decode()));
    document.getElementById('export-status').textContent = 'Printing PDF...';
    return { printReady: true };
  }

  function dimensions(width, height) {
    width = Math.ceil(width); height = Math.ceil(height);
    if (!Number.isFinite(width) || !Number.isFinite(height) || width < 1 || height < 1 ||
        width > MAX_SIDE || height > MAX_SIDE || width * height > MAX_PIXELS) {
      throw new Error('Document is too large for a single image (maximum 64 million pixels / 32767 pixels per side).');
    }
    return { width, height };
  }
  const pause = () => new Promise(resolve => setTimeout(resolve, 50));
  function check() {
    if (cancelled) throw new Error('Export cancelled.');
  }
  async function ready(node) {
    const end = Date.now() + 15000;
    while (true) {
      check();
      if (node.querySelector('.merr')) throw new Error('Fix the Mermaid error before exporting.');
      const waiting = [...node.querySelectorAll('.mermaid')].some(n => !n.querySelector('svg')) ||
        [...node.querySelectorAll('img')].some(i => !i.complete);
      if (!waiting) break;
      if (Date.now() > end) throw new Error('Images or diagrams did not finish loading.');
      await pause();
    }
    for (const image of node.querySelectorAll('img')) {
      if (!image.naturalWidth) throw new Error('Cannot export an unavailable or blocked image: ' + image.getAttribute('src').slice(0, 120));
    }
    if (document.fonts) await document.fonts.ready;
  }
  function copyStyles(original, clone) {
    const a = [original, ...original.querySelectorAll('*')];
    const b = [clone, ...clone.querySelectorAll('*')];
    a.forEach((node, i) => {
      const style = getComputedStyle(node);
      let css = '';
      for (const key of style) css += key + ':' + style.getPropertyValue(key) + ';';
      b[i].style.cssText = css;
    });
  }
  function normalise(clone, width) {
    clone.querySelectorAll('.tb, .ln').forEach(n => n.remove());
    clone.removeAttribute('id');
    Object.assign(clone.style, {
      position: 'relative', inset: 'auto', top: 'auto', bottom: 'auto',
      left: 'auto', right: 'auto', height: 'auto', maxHeight: 'none',
      width: width + 'px', overflow: 'visible', zoom: '1',
    });
    clone.querySelectorAll('.sc, pre, .mermaid').forEach(n => {
      n.style.overflow = 'visible'; n.style.maxHeight = 'none';
    });
    clone.querySelectorAll('.mermaid svg').forEach(svg => {
      svg.style.width = '100%'; svg.style.maxWidth = '100%'; svg.style.height = 'auto';
    });
  }
  async function raster(node) {
    check();
    if (!root.html2canvas) throw new Error('The image export library is not loaded.');
    const size = dimensions(Math.max(node.scrollWidth, node.offsetWidth), Math.max(node.scrollHeight, node.offsetHeight));
    const canvas = await root.html2canvas(node, {
      scale: 1, width: size.width, height: size.height, windowWidth: size.width,
      windowHeight: size.height, scrollX: 0, scrollY: 0,
      backgroundColor: getComputedStyle(document.body).backgroundColor,
      logging: false, imageTimeout: 15000, allowTaint: false,
    });
    check();
    if (canvas.width !== size.width || canvas.height !== size.height) throw new Error('The image capture was incomplete.');
    return canvas;
  }
  function imagePng(image) {
    const size = dimensions(image.naturalWidth, image.naturalHeight);
    const canvas = document.createElement('canvas');
    canvas.width = size.width; canvas.height = size.height;
    canvas.getContext('2d').drawImage(image, 0, 0);
    try { return canvas.toDataURL('image/png').split(',')[1]; }
    catch (error) { throw new Error('Image cannot be exported because its server does not allow cross-origin access.'); }
  }
  async function diagramPng(node) {
    const svg = node.querySelector('svg');
    if (!svg) throw new Error('Diagram has not rendered.');
    const vb = svg.viewBox.baseVal;
    const size = dimensions(Math.ceil(vb.width), Math.ceil(vb.height));
    const copy = svg.cloneNode(true);
    copy.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    copy.setAttribute('width', size.width); copy.setAttribute('height', size.height);
    copy.style.width = size.width + 'px'; copy.style.height = size.height + 'px';
    copy.style.maxWidth = 'none';
    const image = new Image();
    image.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(new XMLSerializer().serializeToString(copy));
    await image.decode();
    const canvas = document.createElement('canvas'); canvas.width = size.width; canvas.height = size.height;
    const context = canvas.getContext('2d');
    context.fillStyle = getComputedStyle(document.body).backgroundColor;
    context.fillRect(0, 0, size.width, size.height); context.drawImage(image, 0, 0);
    return canvas.toDataURL('image/png').split(',')[1];
  }
  async function snapshot(request) {
    const original = document.querySelector('#md:not(.hidden), #mm:not(.hidden)');
    if (!original) throw new Error('Markdown preview is not ready.');
    await ready(original);
    if (request.action === 'pdf') return preparePdf(original, request);
    const clone = original.cloneNode(true);
    copyStyles(original, clone);
    const width = Math.max(800, original.clientWidth);
    normalise(clone, width);
    clone.style.backgroundColor = getComputedStyle(document.body).backgroundColor;
    const images = [];
    const originals = [...original.querySelectorAll('img')];
    const copies = [...clone.querySelectorAll('img')];
    if (originals.length !== request.sources.length) throw new Error('Preview image list changed; refresh and retry.');
    for (let i = 0; i < originals.length; i++) {
      const png = imagePng(originals[i]);
      copies[i].src = 'data:image/png;base64,' + png;
      copies[i].removeAttribute('srcset');
      images.push({ source: request.sources[i], png });
    }
    const host = document.createElement('div');
    host.style.cssText = 'position:absolute;left:-100000px;top:0;pointer-events:none;';
    host.appendChild(clone); document.body.appendChild(host);
    try {
      if (request.action === 'docx') {
        for (const diagram of clone.querySelectorAll('.mermaid')) {
          images.push({ source: diagram.dataset.src.trim(), png: await diagramPng(diagram) });
        }
        return { images };
      }
      if (request.action === 'png' || request.action === 'image') {
        // Flatten SVG first so the complete-document capture includes diagram labels.
        for (const diagram of clone.querySelectorAll('.mermaid')) {
          const png = await diagramPng(diagram);
          const img = document.createElement('img'); img.src = 'data:image/png;base64,' + png;
          img.style.maxWidth = '100%'; diagram.replaceChildren(img);
          await img.decode();
        }
        const canvas = await raster(clone);
        return { png: canvas.toDataURL('image/png').split(',')[1] };
      }
      clone.style.width = 'auto'; clone.style.maxWidth = '100%';
      const fragment = clone.outerHTML;
      const html = '<!doctype html><html><head><meta charset="utf-8">' +
        '<style>@page{size:A4;margin:15mm}html,body{margin:0}article{width:auto!important}' +
        'img,svg{max-width:100%}pre{white-space:pre-wrap!important;overflow-wrap:anywhere}' +
        'table{max-width:100%;break-inside:auto}tr,img,svg{break-inside:avoid}</style></head><body>' +
        '<article>' + fragment + '</article></body></html>';
      return { html, fragment, text: clone.innerText };
    } finally { host.remove(); }
  }
  async function capture(request) {
    if (busy) return post({ id: request.id, error: 'Another preview export is running.' });
    if (!actions.includes(request.action)) return post({ id: request.id, error: 'Unknown preview export action.' });
    busy = true; cancelled = false;
    document.querySelectorAll('#preview-exports button').forEach(b => { b.disabled = true; });
    document.getElementById('export-cancel').classList.remove('hidden');
    document.getElementById('export-status').textContent = 'Preparing document...';
    try {
      const data = await snapshot(request);
      check();
      post({ id: request.id, ...data });
    } catch (error) {
      finishPdf(request.id);
      post({ id: request.id, error: error.message || String(error) });
    } finally {
      if (printId === null) reset();
    }
  }
  function post(data) { root.ipc.postMessage('preview-export:' + JSON.stringify(data)); }
  function configure(specs) {
    const host = document.getElementById('preview-exports');
    host.replaceChildren();
    for (const [label, entries] of [['Export', specs.slice(0, 3)], ['Copy', specs.slice(3)]]) {
      const details = document.createElement('details');
      const summary = document.createElement('summary'); summary.textContent = label; details.appendChild(summary);
      const menu = document.createElement('div'); menu.className = 'export-menu';
      for (const entry of entries) {
        const button = document.createElement('button'); button.textContent = entry.label;
        button.title = entry.tooltip;
        button.onclick = () => { details.open = false; root.ipc.postMessage('preview-command:' + entry.id); };
        menu.appendChild(button);
      }
      details.appendChild(menu); host.appendChild(details);
      details.onkeydown = event => {
        if (event.key === 'Escape') { details.open = false; summary.focus(); }
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
          event.preventDefault(); details.open = true;
          const buttons = [...menu.querySelectorAll('button')];
          const i = buttons.indexOf(document.activeElement);
          buttons[(i + (event.key === 'ArrowDown' ? 1 : buttons.length - 1)) % buttons.length].focus();
        }
      };
      details.ontoggle = () => {
        if (details.open) host.querySelectorAll('details').forEach(d => { if (d !== details) d.open = false; });
      };
    }
    document.getElementById('export-cancel').onclick = () => { cancelled = true; };
    document.addEventListener('click', event => {
      if (!host.contains(event.target)) host.querySelectorAll('details').forEach(d => { d.open = false; });
    });
  }
  function show(kind) {
    document.getElementById('preview-exports').classList.toggle('hidden', !enabled || (kind !== 'markdown' && kind !== 'mermaid'));
  }
  root.noteppExport = {
    capture, configure, show, finishPdf,
    cancelPdf: id => { if (printId === id) cancelled = true; },
    cancel: () => { cancelled = true; }, dimensions,
    setEnabled: value => { enabled = value; if (!value) document.getElementById('preview-exports').classList.add('hidden'); },
  };
  if (typeof module !== 'undefined') module.exports = { dimensions };
})(typeof window !== 'undefined' ? window : globalThis);
