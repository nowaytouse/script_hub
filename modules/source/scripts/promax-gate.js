// The native matcher runs first. Unconfigured or damaged state never blocks.
const state = $persistentStore.read('hub.promax.studio.v1');
let matched = false;
if (state) {
  try { matched = JSON.parse(state)[$argument] === true; } catch (_) {}
}
$done({matched});
