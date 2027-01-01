import {expect} from 'bun:test';

export function modalPresenter(published) {
  published('a modal presenter keeps its document scroll position while fullscreen hides it',
  'page-modal-presenter', `routes nav:
  tab feed "/feed" render=build FeedScreen:
    viewer "/viewer" render=build ViewerScreen
  tab other "/other" render=build OtherScreen
  second "/second" render=build SecondScreen
  docked "/docked" render=build DockedScreen
  auto "/auto" render=build AutoScreen
  computed "/computed" render=build ComputedScreen
  plain "/plain" render=build PlainScreen
  full "/full" render=build FullScreen
  notfound render=build FeedScreen

component App:
  action follow(url: string):
    nav = go(nav, url)
  action open(url: string):
    nav = push(nav, url)
  action close:
    nav = back(nav)
  provide:
    open
    close
  view:
    view navigationKey=\`\${top(nav).id}\` navigate=follow:
      view position="relative" width="100%" max-width=600 min-height="100dvh":
        outlet
      row role="tablist" position="fixed" display="none":
        for t in nav.tabs key=t.name:
          button role="tab" aria-controls=\`panel-\${t.name}\` aria-selected=(nav.tab == t.name) press=follow(\`/\${t.name}\`):
            text t.name

component FeedScreen(entry: Entry):
  inject:
    open: action(string)
  view:
    view width="100%" min-height="100dvh" testId="feed-pane":
      scroll document id="feed-scroll" width="100%" height="100dvh" testId="feed-scroll":
        column width="100%":
          button "Open Viewer" press=open("/viewer")
          button "Open Second" press=open("/second")
          button "Open Docked" press=open("/docked")
          button "Open Auto" press=open("/auto")
          button "Open Computed" press=open("/computed")
          button "Open Plain" press=open("/plain")
          button "Open Full" press=open("/full")
          for i in range(60) key=i:
            row height=40 testId=\`row-\${i}\`:
              text \`Row \${i}\`

component OtherScreen(entry: Entry):
  view:
    view width="100%" min-height="100dvh":
      scroll document width="100%" height="100dvh":
        text "Other"

component ViewerScreen(entry: Entry):
  inject:
    open: action(string)
    close: action
  view:
    column navigationPresentation="modal" background-color="transparent" position="absolute" inset=0 testId="viewer-pane":
      scroll document id="viewer-scroll" testId="viewer-scroll" flex=1 min-height=0:
        button "Stack Second" press=open("/second")
        button "Close Viewer" press=close
        for i in range(50) key=i:
          row height=40:
            text \`Viewer \${i}\`

component SecondScreen(entry: Entry):
  inject:
    close: action
  view:
    column navigationPresentation="modal" testId="second-pane":
      button "Close Second" press=close
      for i in range(50) key=i:
        row height=40 min-height=40:
          text \`Second \${i}\`

component DockedScreen(entry: Entry):
  inject:
    close: action
  view:
    column navigationPresentation="modal" position="fixed" inset-block-end=0 width="100%" testId="docked-pane":
      button "Close Docked" height=80 press=close

component AutoScreen(entry: Entry):
  inject:
    close: action
  view:
    column navigationPresentation="modal" top="auto" width="100%" testId="auto-pane":
      button "Close Auto" height=80 press=close

component ComputedScreen(entry: Entry):
  inject:
    close: action
  state placed = true
  action release:
    placed = false
  view:
    column navigationPresentation="modal" top=(placed ? 100 : "auto") width="100%" testId="computed-pane":
      button "Release Edge" height=40 press=release
      button "Close Computed" height=40 press=close

component PlainScreen(entry: Entry):
  inject:
    open: action(string)
  view:
    column width="100%" min-height="100dvh":
      button "View Over Plain" press=open("/viewer")

component FullScreen(entry: Entry):
  inject:
    close: action
  view:
    column navigationPresentation="fullscreen" position="fixed" inset=0 width="100%" height="100dvh" testId="full-pane":
      button "Close Full" press=close
      text "Full"
`, '/feed',
  async page => {
    const press = name => page.getByRole('button', {name}).evaluate(node => node.click());
    const state = () => page.evaluate(() => {
      const feed = document.querySelector('[data-testid=feed-pane]');
      const viewer = document.querySelector('[data-testid=viewer-pane]');
      return {
        path: location.pathname,
        scrollY,
        scrollHeight: document.documentElement.scrollHeight,
        feedInert: feed?.inert ?? false,
        feedPresenter: feed?.hasAttribute('data-route-presenter') ?? false,
        feedVis: feed ? getComputedStyle(feed).visibility : null,
        viewerPresenter: viewer?.hasAttribute('data-route-presenter') ?? false,
        viewerVis: viewer ? getComputedStyle(viewer).visibility : null,
      };
    });
    const frames = () => page.evaluate(() => new Promise(done =>
      requestAnimationFrame(() => requestAnimationFrame(done))));

    await page.evaluate(() => scrollTo(0, 500));
    const before = await state();
    expect(before.scrollY).toBe(500);
    expect(before.scrollHeight).toBeGreaterThan(2000);
    expect(before.feedInert).toBe(false);
    expect(before.feedPresenter).toBe(false);

    // Opening a transparent modal keeps the presenter in document flow, visible, inert, and at scrollY=500.
    await press('Open Viewer');
    await page.waitForSelector('[data-testid=viewer-pane]');
    await frames();
    const withModal = await state();
    expect(withModal.path).toBe('/viewer');
    expect(withModal.scrollY).toBe(500);
    expect(withModal.scrollHeight).toBe(before.scrollHeight);
    expect(withModal.feedInert).toBe(true);
    expect(withModal.feedPresenter).toBe(true);
    expect(withModal.feedVis).toBe('visible');

    // The modal's own scroll document stays a box scroller, not the document.
    const boxScroll = await page.evaluate(() => {
      const box = document.querySelector('[data-testid=viewer-scroll]');
      box.scrollTo(0, 120);
      return [box.scrollTop, box.scrollHeight > box.clientHeight];
    });
    expect(boxScroll).toEqual([120, true]);

    // Stacking a second modal covers the feed beneath the first modal.
    await press('Stack Second');
    await page.waitForSelector('[data-testid=second-pane]');
    await frames();
    const stacked = await state();
    expect(stacked.feedPresenter).toBe(false);
    expect(stacked.feedVis).toBe('hidden');
    expect(stacked.viewerPresenter).toBe(true);
    expect(stacked.viewerVis).toBe('visible');

    // The feed shows again under the first modal, where it was.
    await press('Close Second');
    await page.waitForFunction(() => !document.querySelector('[data-testid=second-pane]'));
    await frames();
    const unstacked = await state();
    expect([unstacked.feedPresenter, unstacked.scrollY]).toEqual([true, 500]);
    await press('Close Viewer');
    await page.waitForFunction(() => location.pathname === '/feed');
    await frames();
    const afterModal = await state();
    expect(afterModal.scrollY).toBe(500);
    expect(afterModal.feedInert).toBe(false);
    expect(afterModal.feedPresenter).toBe(false);

    // A modal without a place of its own fills the window and scrolls what does not fit.
    await press('Open Second');
    await page.waitForSelector('[data-testid=second-pane]');
    await frames();
    expect(await page.evaluate(() => {
      const pane = document.querySelector('[data-testid=second-pane]');
      const {top, width, height} = pane.getBoundingClientRect();
      pane.scrollTo(0, pane.scrollHeight);
      const last = pane.lastElementChild.getBoundingClientRect();
      return [scrollY, top, width === document.documentElement.getBoundingClientRect().width, height === innerHeight, Math.round(last.bottom) === innerHeight];
    })).toEqual([500, 0, true, true, true]);
    // At the end of the modal, a wheel does not go on to the page behind it.
    await page.mouse.move(300, 300);
    await page.mouse.wheel(0, 300);
    await frames();
    expect((await state()).scrollY).toBe(500);
    await press('Close Second');
    await page.waitForFunction(() => location.pathname === '/feed');
    await frames();

    // A modal that names a logical edge stays at that edge with its own height.
    await press('Open Docked');
    await page.waitForSelector('[data-testid=docked-pane]');
    await frames();
    expect(await page.evaluate(() => {
      const {top, bottom} = document.querySelector('[data-testid=docked-pane]').getBoundingClientRect();
      return [scrollY, bottom - top, bottom === innerHeight];
    })).toEqual([500, 80, true]);
    await press('Close Docked');
    await page.waitForFunction(() => location.pathname === '/feed');
    await frames();

    // `auto` is no place: a literal one fills the window, and a computed one leaves the modal in view.
    const box = id => page.evaluate(id => {
      const {top, height} = document.querySelector(`[data-testid=${id}]`).getBoundingClientRect();
      return [top, height];
    }, id);
    const height = await page.evaluate(() => innerHeight);
    await press('Open Auto');
    await page.waitForSelector('[data-testid=auto-pane]');
    await frames();
    expect(await box('auto-pane')).toEqual([0, height]);
    await press('Close Auto');
    await page.waitForFunction(() => location.pathname === '/feed');
    await press('Open Computed');
    await page.waitForSelector('[data-testid=computed-pane]');
    await frames();
    expect(await box('computed-pane')).toEqual([100, 80]);
    await press('Release Edge');
    await frames();
    expect(await box('computed-pane')).toEqual([height - 80, 80]);
    await press('Close Computed');
    await page.waitForFunction(() => location.pathname === '/feed');
    await frames();

    // Over a page that is not the document's scroller, a modal keeps the place its app gives it.
    await press('Open Plain');
    await press('View Over Plain');
    await page.waitForSelector('[data-testid=viewer-pane]');
    await frames();
    expect(await page.evaluate(() => [
      document.querySelector('[data-testid=viewer-pane]').getBoundingClientRect().width,
      getComputedStyle(document.documentElement).overflowY,
    ])).toEqual([600, 'visible']);
    await press('Close Viewer');
    await page.waitForFunction(() => location.pathname === '/plain');
    await page.goBack();
    await page.waitForFunction(() => location.pathname === '/feed' && scrollY === 500);

    // A fullscreen replacement hides its presenter and resets document scroll.
    await press('Open Full');
    await page.waitForSelector('[data-testid=full-pane]');
    await frames();
    const withFull = await state();
    expect(withFull.path).toBe('/full');
    expect(withFull.feedInert).toBe(true);
    expect(withFull.feedPresenter).toBe(false);
    expect(withFull.feedVis).toBe('hidden');
    expect(withFull.scrollY).toBe(0);

    await press('Close Full');
    await page.waitForFunction(() => location.pathname === '/feed' && scrollY === 500);
    expect((await state()).feedInert).toBe(false);

    // Cold load of a modal route marks its presenter in the published HTML.
    await page.goto(new URL('/viewer', page.url()).href);
    await page.waitForSelector('[data-testid=viewer-pane]');
    const cold = await state();
    expect(cold.feedInert).toBe(true);
    expect(cold.feedPresenter).toBe(true);
    expect(cold.feedVis).toBe('visible');
    expect(cold.scrollHeight).toBe(before.scrollHeight);
  });

  // The modal is part of a page that stands around the visits, so the window scrolls to its end.
  published('a modal in a page around the visits scrolls with the window', 'page-around-modal', `routes nav:
  tab home "/" render=build Home:
    sheet "/sheet" render=build Sheet
  tab other "/other" render=build Other
  notfound render=build Home

component App:
  action pick(name: string):
    nav = select(nav, name)
  action open(url: string):
    nav = push(nav, url)
  provide:
    open
  view:
    view navigationKey=\`\${top(nav).id}\` navigate=open:
      header:
        row role="tablist":
          for t in nav.tabs key=t.name:
            button t.name role="tab" aria-controls=\`panel-\${t.name}\` aria-selected=(nav.tab == t.name) press=pick(t.name)
      scroll document width="100%" height="100dvh":
        outlet

component Home(entry: Entry):
  inject:
    open: action(string)
  view:
    column width="100%" min-height="100dvh":
      button "Open Sheet" press=open("/sheet")

component Sheet(entry: Entry):
  view:
    column navigationPresentation="modal" position="absolute" top=0 width="100%" testId="sheet":
      for i in range(60) key=i:
        text \`Sheet \${i}\` height=40

component Other(entry: Entry):
  view:
    text "Other"
`, '/', async page => {
    await page.getByRole('button', {name: 'Open Sheet'}).evaluate(node => node.click());
    await page.waitForSelector('[data-testid=sheet]');
    await page.mouse.move(300, 300);
    await page.mouse.wheel(0, 5000);
    await page.waitForFunction(() =>
      document.querySelector('[data-testid=sheet]').getBoundingClientRect().bottom <= innerHeight + 1);
  });
}
