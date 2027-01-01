// Release each part only after the Watch has consumed the previous one. URLSession
// may combine writes into a single chunk even when the server flushes between them.
const replies = new Map([
  ["/stream-up", ["POST", '{"part":"A-B"}', 201, "stream-ok"]],
  ["/file-up", ["PUT", '{"v":123456}', 200, "file-ok"]],
  ["/range-up", ["PUT", "123456", 200, "range-ok"]],
  ["/download", ["GET", "", 200, "saved-payload"]],
  ["/archive.bin", ["GET", "", 200, "archive-bytes"]],
]);
const pending = new Map();
const fan = Promise.withResolvers();
const profile = Promise.withResolvers();
const cancelled = Promise.withResolvers();
let firstProfile = true;
let parts;
let whole = false;
const server = Bun.serve({
  hostname: "127.0.0.1",
  idleTimeout: 120,
  port: 0,
  async fetch(request, server) {
    const path = new URL(request.url).pathname;
    if (path === "/live" && request.headers.get("sec-websocket-protocol") === "chat.v1") {
      if (server.upgrade(request, { headers: { "Sec-WebSocket-Protocol": "chat.v1" } })) return;
    }
    if (path.startsWith("/fan/") && request.method === "GET") {
      const [, , group, index] = path.split("/");
      if (Number(group) !== (index < 17 ? 0 : index < 34 ? 1 : 2)) return new Response("bad group");
      return new Promise(resolve => {
        pending.set(index, () => resolve(new Response("p" + group)));
        if (pending.size === 50) fan.resolve();
      });
    }
    if (path === "/fan-pending") {
      await fan.promise;
      return new Response("ok");
    }
    if (path === "/fan-release") {
      for (const reply of [...pending.values()].reverse()) reply();
      pending.clear();
      return new Response("ok");
    }
    if (path === "/items" && request.method === "POST" && request.headers.get("x-client") === "suite"
        && await request.text() === '"tea"') {
      return new Response("stored", {status: 201, headers: {"X-Tag": "v1"}});
    }
    if (path === "/profile" && request.method === "GET") {
      if (firstProfile) {
        firstProfile = false;
        return new Response("ada", {headers: {"Cache-Control": "no-store"}});
      }
      request.signal.addEventListener("abort", () => cancelled.resolve());
      profile.resolve();
      await cancelled.promise;
      return new Response("late");
    }
    if (path === "/profile-pending" || path === "/profile-cancelled") {
      await (path === "/profile-pending" ? profile : cancelled).promise;
      return new Response("ok");
    }
    if (path === "/stream") {
      whole = !whole;
      const body = whole ? new ReadableStream({
        start(controller) {
          parts = controller;
          controller.enqueue(new TextEncoder().encode("alpha-"));
        },
      }) : "alpha-beta-gamma";
      return new Response(body, { headers: { "x-mode": "chunked", "Content-Type": "text/event-stream", "Cache-Control": "no-cache, no-transform" } });
    }
    if (path === "/next" || path === "/rest") {
      parts.enqueue(new TextEncoder().encode(path === "/next" ? "beta-" : "gamma"));
      if (path === "/rest") parts.close();
      return new Response("ok");
    }
    if (path === "/slow.bin") {
      return new Promise(resolve => {
        request.signal.addEventListener("abort", () => resolve(new Response("slow-bytes")));
      });
    }
    const reply = replies.get(path);
    if (reply && request.method === reply[0] && await request.text() === reply[1]) {
      return new Response(reply[3], { status: reply[2] });
    }
    return new Response("unexpected " + path, { status: 400 });
  },
  websocket: {
    open(socket) {
      socket.send("hi-1");
    },
    message(socket, message) {
      if (message === "ping-from-app") socket.send("hi-2");
      else socket.close(1002);
    },
  },
});
console.log(server.port);
