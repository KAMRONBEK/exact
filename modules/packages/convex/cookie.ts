/** A sign-in in a cookie that no script can read. The guide is docs/site/pages/typescript.md. */
import { type Auth, convexAccount, type Kept } from "@exact/convex"

/** The page passes the lifetime of its actor to the module. */
declare const __exactLogin: { signal: AbortSignal }

/** `id` names the session and is no secret. `accessToken` is the token for Convex. */
export type CookieSession = { accessToken: string; id: string }

/**
 * A server that keeps the session in an `HttpOnly` cookie. Give `init` to each `fetch`. It sends the
 * cookie, and it stops the request when the sign-in ends, so that no late reply changes the cookie.
 */
export interface CookieServer<Login extends unknown[]> {
  /** Resolves to `refused` only if the server has set no cookie. */
  signIn(init: RequestInit, ...login: Login): Promise<CookieSession | { refused: string }>
  /** Whose cookie it is. Resolves to null only if it has no session. A rejection is tried again. */
  refresh(init: RequestInit): Promise<CookieSession | null>
  /**
   * Resolves only once the server has said that the cookie has no session now, also if it had none
   * before. After a rejection the next start of the page tries again.
   */
  signOut(init: RequestInit): Promise<unknown>
}

/** Ends a `resume`. After every other error the package asks again. */
class Unfit extends Error {}

type Turn = RequestInit & { signal: AbortSignal }

/** What `resume` passes for a token. The page has none. */
const ASK = "?"
const LIMIT = 15_000

/**
 * A client like that of `convexAccount` whose sign-in lives in a cookie. Use a distinct name for each
 * app on the origin.
 *
 * The cookie belongs to the browser, so `signOut` ends whichever session it has now. A call stops the
 * one before it. It asks the server once that one has ended and the page has the lock of all tabs.
 *
 * | the page is | a start, `resume` | the next token | `signIn`              | `signOut`        |
 * |-------------|-------------------|----------------|-----------------------|------------------|
 * | idle        | asks              | -              | asks                  | marks, asks      |
 * | asking      | asks again        | -              | stops it, asks        | stops it, marks  |
 * | signed in   | asks              | asks           | asks                  | marks, asks      |
 * | leaving     | signs out first   | -              | signs out first, asks | asks again       |
 *
 * The mark of an unfinished sign-out goes only when the server has confirmed one or accepted a later
 * sign-in. Other tabs follow the entry of the session. A tab that finds the mark restores nobody.
 */
export function cookieAccount<Login extends unknown[]>(
  url: string | undefined, name: string, server: CookieServer<Login>
) {
  // Has the identifier of the session, for the other tabs.
  const session = "exact.convex " + name
  // Any text in it is the mark.
  const left = "exact.convex-left " + name
  const { signal } = __exactLogin
  let page: Parameters<NonNullable<Kept["share"]>>[1]
  // The session that this page follows.
  let own = ""
  let turn: AbortController | undefined
  let entering = false
  // Settles with the last request of this page.
  let last: Promise<unknown> | undefined
  // The mark if localStorage refuses it.
  let unwritten: string | null = null
  // Why the last restore failed.
  let unfit: unknown

  function stored(item: string) {
    try { return localStorage.getItem(item) } catch { return null }
  }
  const mark = () => unwritten ?? stored(left)

  /** Nobody is signed in, and no sign-out is unfinished. */
  function clear() {
    unwritten = null
    try { for (const item of [session, left]) localStorage.removeItem(item) } catch {}
  }

  function leave() {
    clear()
    own = ""
    // A sign-in of another tab that still runs must not take this one for an older mark.
    const text = crypto.getRandomValues(new Uint32Array(2)).join()
    try { localStorage.setItem(left, text) } catch { unwritten = text }
  }

  function enter({ accessToken, id }: CookieSession) {
    if (typeof id !== "string" || !id) {
      throw new Unfit("The session of `cookieAccount` has no `id`. Better Auth puts it in the "
        + "`sessionId` claim of the token for Convex")
    }
    try { localStorage.setItem(session, id) } catch {
      throw new Unfit("This browser cannot write localStorage, so a sign-out would not reach the "
        + "other tabs. `cookieAccount` needs it")
    }
    own = id
    return { accessToken, refreshToken: id }
  }

  /** Runs after the one before has settled, or reached its limit. One tab at a time has the lock. */
  async function operate<T>(run: (init: Turn) => Promise<T>, enters = false): Promise<T> {
    unfit = undefined
    if (!navigator.locks) {
      throw new Unfit("This page has no Web Locks (`navigator.locks`), so two tabs could change the "
        + "cookie at once. `cookieAccount` needs them. Browsers have them on HTTPS and localhost")
    }
    turn?.abort()
    const mine = turn = new AbortController()
    entering = enters
    const stop = () => mine.abort()
    signal.addEventListener("abort", stop)
    if (signal.aborted) stop()
    const init: Turn = {
      credentials: "include", cache: "no-store", redirect: "error", signal: mine.signal,
    }
    const work = navigator.locks.request(session, { signal: mine.signal },
      () => page.within(LIMIT, run(init)))
    last = work.catch(() => {}).then(() => {
      signal.removeEventListener("abort", stop)
      if (turn === mine) entering = false
    })
    try {
      const answer = await page.within(LIMIT, work)
      if (!mine.signal.aborted) return answer
    } catch (error) {
      if (!mine.signal.aborted) {
        stop()
        throw error
      }
    }
    // The package has ended what waited for this, and would take an answer for that of the next.
    return new Promise(() => {})
  }

  async function finish(init: Turn) {
    await server.signOut(init)
    init.signal.throwIfAborted()
    clear()
  }

  /** Follows a sign-in or a sign-out of another tab, or of the client before a reset. */
  function look() {
    const id = stored(session) ?? ""
    if (entering || id === own) return
    own = id
    page.end("")
    // The first call can still return what `end` cancelled. Ask again only for the same session.
    const again = () => own === id && !unfit && page.resume()
    if (id) void page.resume().then(signedIn => signedIn || again()).catch(() => {})
  }

  const auth: Auth<Login> = {
    signIn: (_, ...login) => operate(async init => {
      const before = mark()
      if (before !== null) await finish(init).catch(() => {})
      init.signal.throwIfAborted()
      // Its cookie replaces the one before, whoever owns that. A refusal leaves it alone.
      const answer = await server.signIn(init, ...login)
      init.signal.throwIfAborted()
      if ("refused" in answer) return answer
      const now = mark()
      // Another tab has signed out since, and waits for the lock.
      if (now !== null && now !== before) return undefined!
      clear()
      try { return enter(answer) } catch (error) {
        leave()
        await finish(init).catch(() => {})
        throw error
      }
    }, true),

    async refresh(_, token) {
      try {
        return (await operate(async init => {
          if (mark() !== null) return void await finish(init)
          const now = await server.refresh(init)
          init.signal.throwIfAborted()
          if (mark() !== null) return
          if (!now) {
            // A first visit has no session that could have ended.
            const known = own
            clear()
            own = ""
            return known ? null : undefined
          }
          const next = enter(now)
          if (token === ASK || token === now.id) return next
          // Somebody else has signed in on another site of this server.
          own = ""
          look()
        }))!
      } catch (error) {
        const unfinished = mark() !== null
        // The package asks again after a rejection.
        if (!unfinished && !(error instanceof Unfit)) throw error
        unfit = unfinished ? Error("An earlier sign-out is not finished. " + error) : error
        return undefined!
      }
    },

    // `signOut` below asks the server.
    async signOut() {},
  }

  const client = convexAccount(url, auth, {
    async read() {
      if (entering) return null
      own = stored(session) ?? ""
      return ASK
    },
    async write() {},
    async remove() { turn?.abort() },
    share(_, shared) {
      page = shared
      addEventListener("storage", look, { signal })
      addEventListener("pageshow", look, { signal })
      // A reset asks a new client for `account` again, but not for a `resume` that has answered.
      queueMicrotask(() => mark() === null ? look() : void page.resume())
      return auth as Auth<any>
    },
  })
  return {
    ...client,
    /** As that of `convexAccount`. Rejects if this page cannot keep a sign-in. */
    async resume() {
      const signedIn = await client.resume()
      if (!signedIn && unfit) throw unfit
      return signedIn
    },
    /** As that of `convexAccount`. Rejects until the server says that the session has ended. */
    async signOut(): Promise<boolean> {
      leave()
      page.end("")
      void operate(finish).catch(() => {})
      // A later call of the page finishes the sign-out first.
      for (let seen; seen !== last;) await (seen = last)
      if (mark() !== null) throw Error("The browser may still have the cookie of the sign-in")
      return !!own
    },
  }
}
