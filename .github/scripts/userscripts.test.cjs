const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { resolve } = require('node:path');
const vm = require('node:vm');

test('only a user shortcut retries failed HTTP images, without changing URLs', () => {
  const script = readFileSync(resolve(__dirname, '../../integrations/userscripts/reload-broken-images.user.js'), 'utf8');
  const writes = [];
  const url = 'https://cdn.example.test/image?sig=fixture#original';
  const image = (name, attrs, extra = {}) => ({
    complete: true, naturalWidth: 0, currentSrc: url, ...extra,
    hasAttribute: key => Object.hasOwn(attrs, key), getAttribute: key => attrs[key],
    setAttribute: (key, value) => writes.push([name, key, value]),
  });
  const frame = { images: [image('frame', {src: url})], querySelectorAll: () => [] };
  const source = image('source', {srcset: url});
  const doc = { images: [
    image('broken', {src: url}), image('responsive', {srcset: url}),
    image('picture', {}, {closest: () => ({querySelector: () => source})}),
    image('loading', {src: url}, {complete: false}), image('ok', {src: url}, {naturalWidth: 4}),
    image('empty', {}, {currentSrc: '', src: ''}), image('local', {src: 'file:///x'}, {currentSrc: 'file:///x'}),
  ], querySelectorAll: () => [{contentDocument: frame}, {contentDocument: null}] };
  const events = {};
  vm.runInNewContext(script, {document: doc, window: {addEventListener: (k, fn) => { events[k] = fn; }}});
  assert.equal(events.message, undefined);
  const key = {code: 'KeyR', altKey: true, isTrusted: true};
  for (const change of [{isTrusted: false}, {ctrlKey: true}, {altKey: false}, {defaultPrevented: true}])
    events.keyup({...key, ...change});
  assert.deepEqual(writes, []);
  events.keyup(key);
  assert.deepEqual(writes, [['broken','src',url], ['responsive','srcset',url], ['source','srcset',url], ['frame','src',url]]);
});
