#!/usr/bin/env node
// Rebuild retained preview/whiteboard assets from their own locked packages.
'use strict';
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '..');
const run = (cwd, command, args) => execFileSync(command, args, { cwd, stdio: 'inherit', shell: process.platform === 'win32' });
const install = cwd => run(cwd, 'npm', ['ci', '--ignore-scripts', '--no-audit', '--no-fund']);
const whiteboard = path.join(root, 'whiteboard');
const preview = path.join(root, 'assets', 'preview-export');
install(whiteboard);
install(preview);
run(whiteboard, 'node', ['build.cjs']);
fs.copyFileSync(path.join(whiteboard, 'node_modules', 'mermaid', 'dist', 'mermaid.min.js'), path.join(root, 'assets', 'mermaid.min.js'));
fs.copyFileSync(path.join(preview, 'node_modules', 'html2canvas', 'dist', 'html2canvas.min.js'), path.join(root, 'assets', 'html2canvas.min.js'));
for (const file of ['assets/mermaid.min.js', 'assets/html2canvas.min.js', 'assets/whiteboard/whiteboard.bundle.js', 'assets/whiteboard/whiteboard.bundle.css', 'assets/whiteboard/excalidraw-fonts']) {
  if (!fs.existsSync(path.join(root, file))) throw new Error(`Expected asset missing: ${file}`);
}
console.log('Retained web assets are ready; they are not yet connected to the development editor.');
