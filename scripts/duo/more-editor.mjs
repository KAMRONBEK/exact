import { resolve } from 'node:path';

// A fold of the iPhone Duo turned on its side moves the fifth and sixth of six tabs between UIKit's bar and More
// (LLP 1075.003 §9.16): the fifth's pushed editor keeps its screen, its hidden bars and its focus.
export async function moreEditorDuo({ root, compile, plans, open, pose, settle, check, editing, held, keyboard, rose, nativeTabBar, upright }) {
  compile('more-editor', resolve(root, 'scripts/fixtures/more-editor.contract'));
  if (!plans['more-editor']) return;
  const s = await open({ host: 'ios', app: 'duo-lab', plan: plans['more-editor'] });
  const tap = async (target) => { await s.tap(target); await settle(s); };
  const note = async () => {
    const screen = (await s.tree()).nodes.find(n => n.props.testId === 'screen-note');
    const st = await s.state();
    const layout = screen && await s.layout('screen-note');
    return { screen, st, layout };
  };
  const checkKeyboard = async (tag) => {
    const { l, reached } = await keyboard(s, true);
    if (await rose(s, l.env['keyboard-inset-height'], tag)) {
      check(reached && (await s.state()).keyboard.visible === true, `${tag}: the software keyboard is up`);
    }
  };
  try {
    await pose(s, 0);
    // The driver turns the Duo with the hinge helper and waits for the app's scene, where the cover is `landscapeLeft`
    await s.rotate('landscapeLeft');
    await settle(s);
    const { w, h } = (await s.layout()).screen;
    check(w === 678 && h === 466, `more-editor: the cover is turned sideways (${w}×${h})`);
    const id = (await s.find('tab-notes')).id;
    const tabRefusal = async () => {
      try { return (await s.op({ op: 'tap', id, aim: { press: true } })).error ?? ''; }
      catch (e) { return e.reply?.error ?? e.message; }
    };
    // The native touch resolver reads the tab's item by identity, even while the bar is hidden.
    const more = "its tab is a row of UIKit's More list";
    check((await tabRefusal()).includes(more), "more-editor: Notes is under UIKit's More on the cover panel");
    await pose(s, 180);
    await tap('tab-notes');
    await tap('open-note');
    const draft = 'A note across panels';
    await s.type('note-textarea', draft);
    await settle(s);
    await checkKeyboard('more-editor: before folding');
    const first = await editing(s, 'noteFocused', 'note-textarea');
    check(first.focused, 'more-editor: the editor has native focus before folding');
    for (const [index, to] of [0, 180, 0, 180].entries()) {
      const tag = `more-editor: round ${Math.floor(index / 2) + 1}, ${to}°`;
      const before = await editing(s, first.slot, first.target);
      check(before.focused && before.native === first.native, `${tag}: the fold starts with the original editor focused`);
      await pose(s, to);
      // A tab move detaches the editor, so the fallback tap for a single keyboard resignation cannot pass this check.
      // The editor must regain focus on its own.
      check(await held(s, tag, to === 0 ? 180 : 0, to, before), `${tag}: the same editor regains its focus`);
      await checkKeyboard(tag);
      const { screen, st, layout } = await note();
      const route = layout?.node.native.route;
      check(screen && !screen.hidden && !screen.inactive && st.navigation.url === '/notes/note'
        && route === st.navigation.route && route === st.navigation.stack.at(-1), `${tag}: the router and UIKit still show the pushed note`);
      check((await nativeTabBar(s))?.visible === false, `${tag}: UIKit's tab bar is hidden`);
      const refusal = await tabRefusal();
      check(refusal.includes(to === 0 ? more : 'its tab bar is not shown'),
        `${tag}: Notes moves between More and the bar (${refusal})`);
      // With no navigation bar the route's content root clears only the window's band, as a view pinned to UIKit's
      // safe-area layout guide does (LLP 1123 D3)
      const frame = layout?.node.space.viewport, top = layout?.safeArea?.top;
      check(Math.abs(frame?.y - top) <= 0.34 && layout?.node.native.navigationBar?.visible === false,
        `${tag}: the note starts at the window's safe area (top ${top}) with no navigation bar (${JSON.stringify(frame)})`);
      if (st.keyboard.visible) {
        check(Math.abs(frame?.y + frame?.h - st.keyboard.top) <= 0.34,
          `${tag}: the note ends at the keyboard's top (route ${JSON.stringify(frame)}, keyboard ${st.keyboard.top})`);
      }
      check(st.slots.draft === draft && st.slots.noteFocused === true && st.focus.editor === first.node && st.focus.native === first.native,
        `${tag}: the draft and original editor's focus survive (${JSON.stringify({ slots: st.slots, focus: st.focus })})`);
    }
    await tap('note-dismiss');
    const { reached } = await keyboard(s, false);
    const dismissed = await s.state();
    check(reached && dismissed.keyboard.visible === false && dismissed.slots.noteFocused === false && dismissed.focus.native == null,
      `more-editor: Dismiss blurs the note and puts the keyboard away (${JSON.stringify(dismissed.focus)})`);
    await tap('note-back');
    const { navigation, slots, focus } = await s.state();
    check(navigation.url === '/notes' && navigation.stack.length === 1 && focus.native == null && slots.draft === draft,
      `more-editor: Back pops the note and keeps the draft (${JSON.stringify({ navigation, editor: focus.native })})`);
    check((await nativeTabBar(s))?.visible === true, 'more-editor: Back shows the tab bar');
    const { lines } = await s.logs({ all: true });
    check(!lines.some(line => line.includes('tabs: viewControllers changed outside Exact')),
      'more-editor: UIKit keeps the tab controllers through the handoff');
  } catch (error) {
    check(false, `more-editor: ${error.message}`);
  } finally {
    try { await upright(s); } catch (error) { check(false, `more-editor: returning upright: ${error.message}`); }
    await s.close().catch((error) => check(false, `more-editor: closing the session: ${error.message}`));
  }
}
