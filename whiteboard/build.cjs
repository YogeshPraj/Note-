// Builds the retained whiteboard engine without the obsolete desktop application.
'use strict';
const esbuild = require('esbuild');
const fs = require('node:fs');
const path = require('node:path');
const outdir = path.join(__dirname, '..', 'assets', 'whiteboard');
const fonts = path.join(__dirname, 'node_modules', '@excalidraw', 'excalidraw', 'dist', 'prod', 'fonts');
fs.mkdirSync(outdir, { recursive: true });
fs.cpSync(fonts, path.join(outdir, 'excalidraw-fonts'), { recursive: true });
esbuild.build({
  entryPoints: [path.join(__dirname, 'app.jsx')],
  bundle: true,
  outdir,
  entryNames: 'whiteboard.bundle',
  assetNames: 'whiteboard-assets/[name]-[hash]',
  format: 'iife',
  platform: 'browser',
  target: ['chrome120'],
  jsx: 'automatic',
  loader: { '.woff': 'file', '.woff2': 'file', '.ttf': 'file', '.png': 'file', '.svg': 'file', '.jpg': 'file' },
  define: { 'process.env.NODE_ENV': '"production"', 'process.env.IS_PREACT': '"false"' },
  conditions: ['production', 'browser', 'import', 'module', 'default'],
  minify: true,
  legalComments: 'eof',
}).catch(error => { console.error(error); process.exitCode = 1; });
