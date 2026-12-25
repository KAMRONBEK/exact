// A loopback peer for the viewer example. Keep typed characters out of the log.
export function listen(token, port, receive) {
  if (!token || !/^[a-zA-Z0-9_-]{32,128}$/.test(token)) {
    throw new Error("Set VIEWER_INPUT_TOKEN to a fresh random token.")
  }
  return Bun.serve({
    hostname: "127.0.0.1",
    port,
    fetch(request, server) {
      if (request.method !== "GET" || new URL(request.url).pathname !== "/input" ||
          !["127.0.0.1", `127.0.0.1:${server.port}`].includes(request.headers.get("host")) ||
          request.headers.get("origin") !== "http://127.0.0.1:8090" ||
          request.headers.get("authorization") !== `Bearer ${token}`) {
        return new Response(null, { status: 403 })
      }
      if (!server.upgrade(request)) return new Response(null, { status: 400 })
    },
    websocket: {
      maxPayloadLength: 4096,
      message(socket, data) {
        try {
          const event = JSON.parse(data)
          if (typeof event.kind !== "string") return socket.close(1007)
          receive(event)
        } catch {
          socket.close(1007)
        }
      }
    }
  })
}

if (import.meta.main) {
  listen(process.env.VIEWER_INPUT_TOKEN, 8091, event => console.log(event.kind))
}
