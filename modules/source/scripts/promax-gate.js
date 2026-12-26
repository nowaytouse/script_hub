// The native matcher runs first. Unconfigured or damaged state never blocks.
let matched = false;
try {
  const state = $persistentStore.read('hub.promax.studio.v1');
  if (typeof state === 'string' && state.length <= 4096) {
    const values = JSON.parse(state);
    matched = !!values && Object.prototype.hasOwnProperty.call(values, $argument) && values[$argument] === true;
  }
} catch (_) {}
$done({matched});
