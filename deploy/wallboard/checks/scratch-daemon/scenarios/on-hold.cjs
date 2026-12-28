// A task on hold is drawn faded, as one that waits is, where the settings choose on hold: its card
// says so by its status and names nothing else that holds it back. A task beside it that nothing holds
// back is not faded, and neither is the same task once it is released.
const { openArmedDisplay, closeDisplay } = require('../display.cjs');

module.exports = async function onHold(world) {
  const { report, daemon } = world;
  const { expect, waitUntil } = report;
  const project = daemon.project('on-hold');
  const held = project.task('Put on hold before the display starts');
  const open = project.task('Open beside it');
  project.hold(held, 'waits for the panel to be drawn');
  const display = await openArmedDisplay(world, project, 'on-hold');
  const { cards } = await display.read();
  expect('the card of a task on hold is faded, and no label says that something else holds it back',
    cards[held]?.waiting === true && cards[held].labels.length === 0, cards[held]);
  expect('the card of an open task beside it is not faded', cards[open]?.waiting === false, cards[open]);

  project.release(held);
  const released = await waitUntil('the released card to be faded no longer', async () => {
    const card = (await display.read()).cards[held];
    return card && !card.waiting ? card : null;
  }, 15_000);
  expect('a released task\'s card is faded no longer', Boolean(released), released);
  await closeDisplay(report, display, 'on-hold');
};
