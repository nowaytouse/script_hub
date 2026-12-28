// Scope temporary values to this evaluation, even in a reused context.
{
  let matched = false;
  try {
    const state = $persistentStore.read('hub.promax.studio.v1');
    if (typeof state === 'string' && state.length && state.length <= 4096) {
      const values = JSON.parse(state);
      matched = !!values && Object.prototype.hasOwnProperty.call(values, $argument) && values[$argument] === true;
    }
  } catch (_) {}
  $done({matched});
}
