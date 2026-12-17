const {test} = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const path = require('node:path');

function handler(file, bindings) {
  const source = readFileSync(path.join(__dirname, ...file), 'utf8');
  const match = source.match(/window\.addEventListener\('keydown', function \(e\) \{([\s\S]*?)\n\s*\}, true\);/);
  assert.ok(match, 'keyboard bridge exists');
  return new Function(...Object.keys(bindings), 'return function(e) {' + match[1] + '\n};')(...Object.values(bindings));
}

test('preview: F6 moves areas in either direction without browser handling', () => {
    const messages = [];
    const onKey = handler(['preview.html'], {post: value => messages.push(value)});
    for (const shiftKey of [false, true]) {
      let prevented = false;
      let stopped = false;
      onKey({key: 'F6', shiftKey, ctrlKey: false, altKey: false,
        preventDefault() { prevented = true; }, stopPropagation() { stopped = true; }});
      assert.ok(prevented && stopped);
    }
    assert.deepEqual(messages, ['area:next', 'area:prev']);
    onKey({key: 'F6', shiftKey: false, ctrlKey: true, altKey: false,
      preventDefault() { assert.fail('modified F6 belongs to the page'); }, stopPropagation() {}});
    assert.equal(messages.length, 2);
});
