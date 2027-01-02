
// A client that a reset has ended still holds the credentials of the person who left. Its host
// refuses every call of `fetch` by its plain name.
async function send(...args) {
  if (typeof __exact_turn_host === "function") __exact_turn_host("@actor.fetch")
  return globalThis.fetch(...args)
}

export { send as fetch }
