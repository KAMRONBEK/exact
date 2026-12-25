import { expect, test } from "bun:test"
import { listen } from "./receiver.mjs"

test("only the paired viewer can send input", async () => {
  const token = crypto.randomUUID()
  const input = []
  const server = listen(token, 0, event => input.push(event))
  const url = `ws://127.0.0.1:${server.port}/input`
  function connect(origin, secret, host = "127.0.0.1") {
    return new Promise(resolve => {
      const ws = new WebSocket(url, {
        headers: { Host: host, Origin: origin, Authorization: `Bearer ${secret}` }
      })
      ws.onopen = () => resolve(ws)
      ws.onerror = () => resolve(null)
    })
  }
  try {
    const origin = "http://127.0.0.1:8090"
    expect(server.hostname).toBe("127.0.0.1")
    expect(await connect("http://127.0.0.1:8080", token)).toBeNull()
    expect(await connect(origin, token, "example.org")).toBeNull()
    expect(await connect(origin, "wrong")).toBeNull()
    const client = await connect(origin, token)
    expect(client).not.toBeNull()
    const closed = new Promise(resolve => { client.onclose = resolve })
    client.send(JSON.stringify({ kind: "keydown", code: 42 }))
    client.close()
    await closed
    expect(input).toEqual([{ kind: "keydown", code: 42 }])
  } finally {
    server.stop(true)
  }
})
