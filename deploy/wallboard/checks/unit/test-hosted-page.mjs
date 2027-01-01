import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

// The script of the hosted wallboard's page, which acts when the page's program does not. It is run
// as the page holds it, on a clock that the test moves and against a server that the test scripts.
const html = readFileSync(new URL('../../../../crates/fwd-web/wallboard-cloud.html', import.meta.url), 'utf8');
const script = html.match(/<script>([\s\S]*?)<\/script>/)[1];
const MINUTE = 60_000;

function display({ startsAt = Infinity, serve = () => html } = {}) {
  let now = 0;
  const timers = [], listeners = {}, loads = [];
  const fetch = async (address, { cache }) => {
    assert.deepEqual([address, cache], ['https://fwd.test/wallboard/', 'no-store']);
    const page = serve(now);
    return { ok: page !== null, text: async () => page ?? html };
  };
  vm.runInNewContext(script, {
    document: { title: 'fwd wallboard', querySelector: of => of === '.wallboard' && now >= startsAt ? {} : null },
    window: { addEventListener: (name, listener) => { listeners[name] = listener; } },
    location: { href: 'https://fwd.test/wallboard/', reload: () => loads.push(now) },
    setTimeout: (run, delay) => timers.push({ run, at: now + delay }),
    AbortSignal, fetch,
  });
  return {
    loads,
    say: detail => listeners['fwd:state']({ detail }),
    async until(end) {
      for (;;) {
        timers.sort((a, b) => a.at - b.at);
        if (!timers.length || timers[0].at > end) { now = end; return; }
        const { run, at } = timers.shift(); now = at; await run();
      }
    },
  };
}

test('a program that has not started in five minutes has its page loaded again', async () => {
  const page = display();
  await page.until(5 * MINUTE); assert.deepEqual(page.loads, []);
  await page.until(6 * MINUTE); assert.deepEqual(page.loads, [6 * MINUTE]);
});

test('a program that starts after the limit and before the load is left alone', async () => {
  for (const startsAt of [5.5 * MINUTE, 6 * MINUTE]) {
    const page = display({ startsAt });
    await page.until(60 * MINUTE); assert.deepEqual(page.loads, [], `started at ${startsAt}`);
  }
});

test('a program that starts while the server does not give the page is left alone once it does', async () => {
  const page = display({ startsAt: 8.5 * MINUTE, serve: now => now < 9 * MINUTE ? null : html });
  await page.until(60 * MINUTE); assert.deepEqual(page.loads, []);
});

test('a late program that then stops has its page loaded again', async () => {
  const page = display({ startsAt: 5.5 * MINUTE });
  await page.until(10 * MINUTE); page.say('failed');
  await page.until(20 * MINUTE); assert.deepEqual(page.loads, [11 * MINUTE]);
});

test('a page whose program runs is left to it, whatever its connection does', async () => {
  const page = display({ startsAt: 0 });
  page.say('Closed'); page.say('Connected');
  await page.until(60 * MINUTE); assert.deepEqual(page.loads, []);
});

test('a program that stops on an error has its page loaded again, once', async () => {
  const page = display({ startsAt: 0 });
  await page.until(10 * MINUTE); page.say('failed'); page.say('failed');
  await page.until(20 * MINUTE); assert.deepEqual(page.loads, [11 * MINUTE]);
});

test('the page is loaded only once the server gives it', async () => {
  const page = display({ serve: now => {
    if (now < 10 * MINUTE) throw new TypeError('Failed to fetch');
    if (now < 20 * MINUTE) return null;
    return now < 30 * MINUTE ? '<title>Sign in to this network</title>' : html;
  } });
  await page.until(40 * MINUTE); assert.deepEqual(page.loads, [30 * MINUTE]);
});
