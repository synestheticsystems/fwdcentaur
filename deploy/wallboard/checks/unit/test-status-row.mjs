import test from 'node:test';
import assert from 'node:assert/strict';
import { WallboardRuntime } from '../../../../crates/fwd-web/src/wallboard/wallboard-runtime.mjs';

// What the status row says of a view, as the runtime's state has it.
const row = state => WallboardRuntime.prototype.liveStatus.call(
  { armed: true, loaded: true, syncing: false, connected: true, diagnostics: { issues: {} }, ...state });

test('a view that stands offline says since when, where the page knows it', () => {
  assert.deepEqual(row({ connected: false, standingSince: '14:32' }),
    ['offline', 'OFFLINE', 'Last view, since 14:32', 'Reconnecting…']);
  assert.deepEqual(row({ connected: false }), ['offline', 'OFFLINE', 'Last view', 'Reconnecting…']);
  assert.deepEqual(row({}), ['current', 'LIVE', 'Now', 'Current graph']);
});

test('the time an update gives reaches the row, and goes with the outage', () => {
  const runtime = Object.assign(Object.create(WallboardRuntime.prototype), {
    settingsText: 'settings', diagnostics: { clear() {} }, receive() {} });
  runtime.update('', true, false, 'settings', '14:32'); assert.equal(runtime.standingSince, '14:32');
  runtime.update('', true, true, 'settings', undefined); assert.equal(runtime.standingSince, undefined);
});
