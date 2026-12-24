/*local{*/import { implementation as reminders } from "./notifications.mjs";
/*}else{*//*}local*/
const worker = new URL("../push-worker.js", import.meta.url); // One address for every release.

function refusal(code, message) {
  throw Object.assign(Error(`${code}: ${message}`), {code});
}

/*push{*/
// The worker's scope is its own directory. serviceWorker.ready would wait
// for a worker controlling the page, possibly an unrelated offline shell.
async function registration(create) {
  const workers = navigator.serviceWorker;
  const scope = new URL(".", worker).href;
  // getRegistration(url) can miss a competing worker during installation.
  const existing = (await workers.getRegistrations()).find(reg => reg.scope === scope);
  if (existing) {
    for (const script of [existing.active, existing.waiting, existing.installing]) {
      if (script && script.scriptURL !== worker.href) {
        refusal("Unavailable", "Another service worker owns the notifications directory");
      }
    }
  } else if (!create) {
    return null;
  }
  const reg = create ? await workers.register(worker) : existing;
  const script = reg.active ?? reg.installing ?? reg.waiting;
  while (script?.state !== "activated") {
    if (!script || script.state === "redundant") refusal("Unavailable", "The push worker failed to install");
    await new Promise(resolve => script.addEventListener("statechange", resolve, {once: true}));
  }
  if (!reg.pushManager) refusal("Unavailable", "The browser does not support Web Push");
  return reg.pushManager;
}

function requirePush() {
  if (!globalThis.navigator?.serviceWorker || !globalThis.PushManager || !globalThis.Notification) {
    refusal("Unavailable", "Use a secure context with Web Push support");
  }
}
/*}else{*//*}push*/

export function implementation(context) {
  /*local{*/const local = reminders(context);
  /*}else{*//*}local*/
  let destroyed = false;/*events{*/
  const stops = new Set();/*}else{*//*}events*/
  function active() {
    if (destroyed) refusal("Cancelled", "The notification session closed");
  }

  return {
    /*local{*/...local,
    /*}else{*//*}local*/
    /*push{*/async subscribePush() {
      active();
      requirePush();
      const applicationServerKey = context.config["web.vapidPublicKey"];
      let permission = Notification.permission;
      if (permission === "default" && navigator.userActivation?.isActive !== false) {
        permission = await Notification.requestPermission();
      }
      active();
      if (permission !== "granted") refusal("PermissionDenied", "Allow notifications in site settings");
      const manager = await registration(true);
      active();
      try {
        const sub = await manager.subscribe({userVisibleOnly: true, applicationServerKey});
        active();
        const token = JSON.stringify(sub);
        if (new TextEncoder().encode(token).length > 4096) refusal("Unavailable", "Push token exceeds 4096 bytes");
        return {token, apnsEnvironment: null};
      } catch (error) {
        if (error.name === "NotAllowedError") refusal("PermissionDenied", error.message);
        if (error.name === "InvalidAccessError") refusal("InvalidVapidKey", error.message);
        throw error;
      }
    },
    async unsubscribePush() {
      active();
      requirePush();
      const manager = await registration(false);
      const sub = await manager?.getSubscription();
      active();
      if (!sub || !await sub.unsubscribe()) refusal("NotSubscribed", "No active push subscription");
    },
    /*}else{*//*}push*/
    /*events{*/async *pushEvents({signal}) {
      active();
      const channel = new BroadcastChannel(worker.href);
      const pending = [];
      let wake, overflow = false;
      const stop = () => {
        if (!stops.delete(stop)) return;
        signal.removeEventListener("abort", stop);
        channel.close();
        wake?.();
      };
      stops.add(stop);
      signal.addEventListener("abort", stop, {once: true});
      channel.onmessage = ({data}) => {
        if (pending.length === 128) {
          overflow = true;
          return stop();
        }
        pending.push(data);
        wake?.();
      };
      try {
        while (!destroyed && !signal.aborted) {
          if (overflow) throw Error("OverflowError");
          if (pending.length) yield pending.shift();
          else await new Promise(resolve => { wake = resolve; });
        }
      } finally {
        stop();
      }
    },
    /*}else{*//*}events*/
    destroy() {
      destroyed = true;/*events{*/
      for (const stop of stops) stop();/*}else{*//*}events*/
      /*local{*/return local.destroy();/*}else{*//*}local*/
    },
  };
}
