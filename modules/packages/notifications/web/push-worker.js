// The default registration scope is exact-pkg/notifications/.
const root = new URL("../../", self.location.href);

function destination(raw) {
  if (typeof raw !== "string" || !raw) return "";
  try {
    const url = new URL(raw, root);
    return url.href.startsWith(root.href) ? url.href : "";
  } catch {
    return "";
  }
}

function publish(kind, notification, action = "") {
  const channel = new BroadcastChannel(self.location.href);
  channel.postMessage({...notification, kind, action, data: JSON.stringify(notification.data)});
  channel.close();
}

self.addEventListener("push", event => {
  let payload;
  try { payload = event.data?.json(); } catch { /* A push must still be visible. */ }
  const note = payload?.notification ?? payload;
  const text = value => typeof value === "string" ? value : "";
  const notification = {
    title: text(note?.title) || root.host,
    body: text(note?.body),
    tag: text(note?.tag),
    data: note?.data ?? null,
    navigate: destination(note?.navigate),
  };
  event.waitUntil(self.registration.showNotification(notification.title, {
    body: notification.body, tag: notification.tag, data: notification,
  }).then(() => publish("push", notification)));
});

self.addEventListener("notificationclick", event => {
  const {title, body, tag, data} = event.notification;
  const note = {title, body, tag, data: data?.data ?? null, navigate: destination(data?.navigate)};
  event.notification.close();
  event.waitUntil((async () => {
    publish("notificationclick", note, event.action);
    const target = note.navigate || root.href;
    const windows = await self.clients.matchAll({type: "window", includeUncontrolled: true});
    const page = windows.find(client => client.url === target);
    if (page) await page.focus();
    else await self.clients.openWindow(target);
  })());
});
