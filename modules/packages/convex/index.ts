/** Convex in a session actor. The guide is docs/site/pages/typescript.md, "Use Convex". */
import { ConvexClient, type ConvexClientOptions } from "convex/browser"
import type { FunctionArgs, FunctionReference, FunctionReturnType } from "convex/server"
import type { PaginationOptions, PaginationResult } from "convex/server"
import { convexToJson, type Value } from "convex/values"

type Query = FunctionReference<"query">
type Mutation = FunctionReference<"mutation">
type Action = FunctionReference<"action">

/** `code` and `reason` say why the connection closed. They are 0 and "" once it is open again. */
export type Connection = { open: boolean; code: number; reason: string }

/** `refused` is why nobody is signed in: a word of the server, `SESSION_ENDED` or `TOKEN_REFUSED`. */
export type Account = { signedIn: boolean; refused: string }

export type Tokens = { accessToken: string; refreshToken: string }

export type Mutate = <M extends Mutation>(
  mutation: M, args: FunctionArgs<M>
) => Promise<FunctionReturnType<M>>

/** How a server signs people in. `mutate` calls the deployment before anyone is signed in. */
export interface Auth<Login extends unknown[]> {
  signIn(mutate: Mutate, ...login: Login): Promise<Tokens | { refused: string }>
  /** Resolves to null if the session ended. A rejection is tried again later. */
  refresh(mutate: Mutate, refreshToken: string): Promise<Tokens | null>
  /** Ends the session of the token, also if its exchange still runs. */
  signOut(mutate: Mutate, refreshToken: string): Promise<unknown>
}

/** Where the refresh token stays between launches. */
export interface Kept {
  read(): Promise<string | null>
  write(refreshToken: string): Promise<void>
  remove(): Promise<void>
  /** A store that several pages share does each of these three calls for itself. */
  share?<Login extends unknown[]>(auth: Auth<Login>, page: {
    until<T>(answer: Promise<T>): Promise<T | undefined>
    within<T>(ms: number, answer: Promise<T>): Promise<T>
    end(refused: string): void
    resume(): Promise<boolean>
  }): Auth<Login>
}

const CLOSED: Connection = { open: false, code: 0, reason: "" }
/** The listener for unsaved changes would outlive the actor. */
const OPTIONS: ConvexClientOptions = { unsavedChangesWarning: false }

/** An iterator over the newest value that `start` pushes. `start` returns how to stop. */
function newest<T>(
  start: (push: (value: T) => void, fail: (error: Error) => void) => () => void
): AsyncIterator<T> {
  let latest: { value: T } | undefined
  let failure: Error | undefined
  let closed = false
  let wake: (() => void) | undefined
  const stop = start(
    value => { latest = { value }; wake?.() },
    error => { failure = error; wake?.() })
  return {
    async next(): Promise<IteratorResult<T>> {
      while (!closed && !failure && !latest) {
        await new Promise<void>(resolve => { wake = resolve })
      }
      wake = undefined
      if (closed) return { done: true, value: undefined }
      if (failure) throw failure
      const { value } = latest!
      latest = undefined
      return { done: false, value }
    },
    async return() {
      closed = true
      stop()
      wake?.()
      return { done: true, value: undefined }
    }
  }
}

function watched<T extends object>(value: T) {
  const watchers = new Set<(value: T) => void>()
  return {
    set(next: T) {
      if (JSON.stringify(next) === JSON.stringify(value)) return
      value = next
      for (const push of watchers) push(value)
    },
    watch: () => newest<T>(push => {
      watchers.add(push)
      push(value)
      return () => { watchers.delete(push) }
    }),
  }
}

function deployment(url: string | undefined): string {
  if (!url) throw Error("Pass the URL of your Convex deployment, for example from CONVEX_URL in `env` of app.json")
  return url
}

function open(url: string, tell: (connection: Connection) => void, options?: ConvexClientOptions) {
  let last: WebSocket | undefined
  const client = new ConvexClient(url, {
    ...OPTIONS,
    ...options,
    webSocketConstructor: class extends WebSocket {
      constructor(address: string | URL, protocols?: string | string[]) {
        super(address, protocols)
        last = this
        const live = () => last === this && !client.closed
        this.addEventListener("open", () => {
          if (live()) tell({ open: true, code: 0, reason: "" })
        })
        this.addEventListener("close", ({ code, reason }) => {
          // The client closes with 1000 itself, for example to replace a refused token.
          if (live()) tell(code === 1000 ? CLOSED : { open: false, code, reason })
        })
      }
    },
  })
  return client
}

/** `until` resolves to undefined if the client closes before the answer. */
function calls(
  current: () => ConvexClient,
  until: <T>(answer: Promise<T>) => Promise<T | undefined>
) {
  // The queries on screen, with their client. The app can still read a list of an earlier sign-in.
  const shown = new Set<{ client: ConvexClient; query: Query; args: FunctionArgs<Query> }>()

  async function during<T>(answer: Promise<T>): Promise<T> {
    const done = await until(answer.then(value => ({ value })))
    if (!done) throw Error("Signed out")
    return done.value
  }

  /** Keeps the answer of a query live. `show` turns it into the shape of the resource. */
  function live<Q extends Query>(
    query: Q, args: FunctionArgs<Q>
  ): AsyncIterator<FunctionReturnType<Q>>
  function live<Q extends Query, T>(
    query: Q, args: FunctionArgs<Q>, show: (answer: FunctionReturnType<Q>) => T
  ): AsyncIterator<T>
  function live(
    query: Query, args: FunctionArgs<Query>, show = (answer: unknown) => answer
  ): AsyncIterator<unknown> {
    const client = current()
    const entry = { client, query, args }
    return newest<unknown>((push, fail) => {
      const stop = client.onUpdate(query, args, answer => {
        try { push(show(answer)) }
        catch (error) { fail(error as Error) }
      }, fail)
      shown.add(entry)
      return () => {
        shown.delete(entry)
        stop()
      }
    })
  }

  return {
    live,

    /** Asks a query once. */
    query<Q extends Query>(query: Q, args: FunctionArgs<Q>): Promise<FunctionReturnType<Q>> {
      return during(current().query(query, args))
    },

    /** Resolves once the live queries on screen show the write. */
    async mutation<M extends Mutation>(
      mutation: M, args: FunctionArgs<M>
    ): Promise<FunctionReturnType<M>> {
      const client = current()
      return during(client.mutation(mutation, args).then(async result => {
        // After a reconnect with a token, the client can end a mutation before any query has its
        // answer. It holds the others already. A failed query does not undo the write.
        await Promise.all([...shown].filter(entry => entry.client === client)
          .map(({ query, args }) => client.query(query, args).catch(() => {})))
        return result
      }))
    },

    action<A extends Action>(action: A, args: FunctionArgs<A>): Promise<FunctionReturnType<A>> {
      return during(current().action(action, args))
    },
  }
}

/** A client without a sign-in. It connects at the first call. */
export function convex(url: string | undefined) {
  const address = deployment(url)
  const connection = watched(CLOSED)
  let client: ConvexClient | undefined
  return {
    ...calls(() => client ??= open(address, connection.set), answer => answer),
    connection: connection.watch,
  }
}

/** Rejects after `ms` without an answer. The client itself keeps trying. */
async function within<T>(ms: number, answer: Promise<T>): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(Error("The server did not answer")), ms)
  })
  try {
    return await Promise.race([answer, late])
  } finally {
    clearTimeout(timer)
  }
}

/**
 * A client that connects when someone signs in and sends their token on each connection.
 * No answer or error of it has a token.
 */
export function convexAccount<Login extends unknown[]>(
  url: string | undefined, auth: Auth<Login>, kept?: Kept
) {
  const address = deployment(url)
  const connection = watched(CLOSED)
  const account = watched<Account>({ signedIn: false, refused: "" })
  // What waits for a server, to end with the sign-in.
  const waiting = new Set<() => void>()
  let client: ConvexClient | undefined
  // Whether the deployment accepted the token of `client`.
  let accepted = Promise.resolve(false)
  let tokens: Tokens | undefined
  let renewal: Promise<void> | undefined
  let resuming: Promise<boolean> | undefined
  // The wait of the last sign-in for its answer.
  let entering: Promise<unknown> | undefined
  // The token that `resume` exchanges. The store may not give it a second time.
  let resumed: string | null | undefined

  function until<T>(answer: Promise<T>): Promise<T | undefined> {
    return new Promise((resolve, reject) => {
      const quit = () => resolve(undefined)
      waiting.add(quit)
      void answer.then(resolve, reject).then(() => waiting.delete(quit))
    })
  }

  /** A device that cannot keep the token asks for the sign-in after the next launch. */
  function hold(next?: Tokens) {
    tokens = next
    void (next ? kept?.write(next.refreshToken) : kept?.remove())?.catch(() => {})
  }

  /** Runs on a connection of its own, because the client's waits for the token. */
  async function apart<T>(run: (mutate: Mutate) => Promise<T>): Promise<T | undefined> {
    let door: ConvexClient | undefined
    try {
      return await until(run((mutation, args) => {
        door ??= new ConvexClient(address, OPTIONS)
        return door.mutation(mutation, args)
      }))
    } finally {
      // Do not wait: a connection that is still opening closes only once it has opened or failed.
      void door?.close()
    }
  }

  /** Resolves to undefined if the sign-in ends first. */
  async function exchange(refreshToken: string): Promise<Tokens | null | undefined> {
    for (let wait = 1000; ; wait = Math.min(wait * 2, 30_000)) {
      try {
        return await apart(mutate => auth.refresh(mutate, refreshToken))
      } catch {
        let timer: ReturnType<typeof setTimeout> | undefined
        const waited = new Promise<true>(resolve => {
          timer = setTimeout(() => resolve(true), wait)
        })
        if (!await until(waited)) {
          clearTimeout(timer)
          return
        }
      }
    }
  }

  /**
   * Two calls share an exchange, because a server can end a session whose token is used twice.
   * `resume` shares its own for the same reason.
   */
  function renew(last: Tokens): Promise<void> {
    return renewal ??= exchange(last.refreshToken).then(next => {
      renewal = undefined
      // A sign-out can happen during the wait.
      if (tokens === last) hold(next ?? undefined)
    })
  }

  function end(refused: string) {
    void client?.close()
    client = undefined
    hold()
    for (const quit of waiting) quit()
    waiting.clear()
    connection.set(CLOSED)
    account.set({ signedIn: false, refused })
  }

  function connect(first: Tokens): Promise<boolean> {
    hold(first)
    // With `expectAuth`, convex 1.51.0 can leave out the message that starts the session.
    const next = client = open(address, connection.set, { initialAuthTokenReuse: true })
    return accepted = until(new Promise<boolean>(resolve => {
      next.setAuth(async ({ forceRefreshToken }) => {
        if (forceRefreshToken && tokens) await renew(tokens)
        return tokens?.accessToken
      }, signedIn => {
        if (next !== client) return
        if (signedIn) account.set({ signedIn, refused: "" })
        else end(tokens ? "TOKEN_REFUSED" : "SESSION_ENDED")
        resolve(signedIn)
      })
    })).then(signedIn => signedIn ?? false)
  }

  async function restore(): Promise<boolean> {
    if (client) return accepted
    // If the device cannot read the token, ask for the sign-in.
    resumed = kept && await until(kept.read().catch(() => null))
    if (!resumed) return false
    const next = await exchange(resumed)
    if (next) return connect(next)
    if (next === null) end("SESSION_ENDED")
    return false
  }

  const api = {
    ...calls(() => {
      if (!client) throw Error("Sign in first")
      return client
    }, until),
    connection: connection.watch,
    account: account.watch,

    /** Signs in with the token of an earlier launch, once there is a network. */
    resume(): Promise<boolean> {
      return resuming ??= restore().finally(() => { resuming = resumed = undefined })
    },

    /** Resolves to whether someone is signed in. Rejects without an answer for 15 seconds. */
    async signIn(...login: Login): Promise<boolean> {
      end("")
      const asked = apart(mutate => within(15_000, auth.signIn(mutate, ...login)))
      entering = asked
      const answer = await asked
      if (!answer) return false
      if ("refused" in answer) {
        account.set({ signedIn: false, refused: answer.refused })
        return false
      }
      return connect(answer)
    },

    /**
     * Resolves to whether a newer sign-in has replaced the connection. It waits for the answer to
     * that sign-in, but not for its token to be accepted. Rejects if the device may still keep the
     * token.
     */
    async signOut(): Promise<boolean> {
      const leaving = client, token = leaving ? tokens?.refreshToken : resumed
      // First, because it stops the exchange and everything else that waits.
      if (!leaving) end("")
      if (token) {
        const revoke = (mutate: Mutate) => within(3000, auth.signOut(mutate, token))
        // Without a connection, let the session end on the server by itself.
        await (leaving ? revoke(leaving.mutation.bind(leaving)) : apart(revoke)).catch(() => {})
      }
      // A sign-in that started during the wait has ended the old one, and keeps its own token.
      if (leaving && client === leaving) end("")
      for (let last; last !== entering;) await (last = entering)?.catch(() => {})
      if (!tokens) await kept?.remove()
      return client !== undefined
    },
  }
  auth = kept?.share?.(auth, { until, within, end, resume: api.resume }) ?? auth
  return api
}

type Exposed<Args extends Record<string, unknown>, Answer> =
  FunctionReference<"mutation", "public", Args, Answer>

/** The name and password of Convex Auth 2.1, from the functions that `convex/auth.ts` exports. */
export function convexAuth(functions: {
  signInWithUsernamePassword: Exposed<
    { username: string; password: string },
    { status: "complete"; tokens: Tokens } | { status: "error"; userError: { error: string } }>
  refreshSession: Exposed<
    { refreshToken: string }, { kind: "rotated"; tokens: Tokens } | { kind: "noSession" }>
  signOut: Exposed<{ refreshToken: string }, unknown>
}): Auth<[username: string, password: string]> {
  return {
    async signIn(mutate, username, password) {
      const answer = await mutate(functions.signInWithUsernamePassword, { username, password })
      return answer.status === "error" ? { refused: answer.userError.error } : answer.tokens
    },
    async refresh(mutate, refreshToken) {
      // The client waits for the network itself, so a rejection is the answer of the function.
      const answer = await mutate(functions.refreshSession, { refreshToken }).catch(() => undefined)
      return answer?.kind === "rotated" ? answer.tokens : null
    },
    signOut: (mutate, refreshToken) => mutate(functions.signOut, { refreshToken }),
  }
}

/** A query that takes `paginationOpts` and returns what `paginate` gave. */
type Paginated = FunctionReference<
  "query", "public", { paginationOpts: PaginationOptions }, PaginationResult<any>>
type PageArgs<Q extends Paginated> = Omit<FunctionArgs<Q>, "paginationOpts">
type PageRow<Q extends Paginated> = FunctionReturnType<Q>["page"][number]

/** The rows of all loaded pages in order, with the words of Convex for what `loadMore` can do. */
export type Pages<Row> = {
  results: Row[]
  status: "CanLoadMore" | "LoadingMore" | "Exhausted"
}

/** One live range of the list. `halves` take its place once both have an answer. */
type Page = {
  cursor: string | null
  answer?: PaginationResult<unknown>
  halves?: [Page, Page]
  stop(): void
}

export interface PagedQuery<Q extends Paginated> {
  /** Follows the list from its first page. `show` turns its rows into the shape of the resource. */
  live(args: PageArgs<Q>): AsyncIterator<Pages<PageRow<Q>>>
  live<Row>(
    args: PageArgs<Q>, show: (rows: PageRow<Q>[]) => Row[]
  ): AsyncIterator<Pages<Row>>
  /** Adds a page to the lists on screen with these arguments. Returns whether one is on its way. */
  loadMore(args: PageArgs<Q>, numItems?: number): boolean
}

let lastList = 0

/** A paginated query whose pages all stay live. Each page starts with `numItems` rows. */
export function convexPages<Q extends Paginated>(
  client: Pick<ReturnType<typeof convex>, "live">, query: Q, numItems: number
): PagedQuery<Q> {
  const lists = new Set<{ key: string; more(numItems: number): boolean }>()
  // It sorts the fields and writes bytes and bigints as text.
  const keyOf = (args: PageArgs<Q>) => JSON.stringify(convexToJson(args as Value))

  function live(
    args: PageArgs<Q>, show = (rows: unknown[]) => rows
  ): AsyncIterator<Pages<unknown>> {
    return newest<Pages<unknown>>((push, fail) => {
      let pages: Page[] = []
      let id = 0
      /** What the app has. Nothing while the first page has no answer. */
      let shown: Pages<unknown> | undefined
      let due = false

      function follow(cursor: string | null, numItems: number, endCursor?: string): Page {
        const range = endCursor === undefined ? { cursor, numItems } : { cursor, numItems, endCursor }
        const answers = client.live(
          query as Query, { ...args, paginationOpts: { ...range, id } },
          answer => {
            page.answer = answer
            // The client is still going through its queries, and can have answers to more pages.
            if (due) return
            due = true
            queueMicrotask(() => {
              due = false
              try { update() }
              catch (error) { broken(error) }
            })
          })
        const page: Page = { cursor, stop: () => { void answers.return?.() } }
        const run = id
        void (async () => { while (!(await answers.next()).done); })().catch(error => {
          // Several pages can fail at once.
          if (run === id) broken(error)
        })
        return page
      }

      function start() {
        // Convex keeps the end of a page per subscription. A new list shares none with an old one.
        id = ++lastList
        pages = [follow(null, numItems)]
      }

      function stop() {
        for (const page of pages) {
          page.stop()
          page.halves?.forEach(half => half.stop())
        }
        pages = []
        id = 0
        shown = undefined
      }

      function broken(error: unknown) {
        const started = pages[0]?.answer
        stop()
        // The query changed on the server, so its cursors are void. The first page has none.
        // `show` can throw any value.
        const { data, message } = Object(error)
        const cursor = data?.paginationError === "InvalidCursor"
          || String(message).includes("InvalidCursor")
        if (started && cursor) start()
        else fail(error as Error)
      }

      function update() {
        for (let i = 0; i < pages.length; i++) {
          if (pages[i].halves?.every(half => half.answer)) {
            pages[i].stop()
            pages.splice(i, 1, ...pages[i].halves!)
          }
          const { answer, cursor, halves } = pages[i]
          // The server asks for a split, or new rows made the page long.
          if (answer?.splitCursor && !halves
            && (answer.pageStatus || answer.page.length > numItems * 2)) {
            pages[i].halves = [
              follow(cursor, numItems, answer.splitCursor),
              follow(answer.splitCursor, numItems, answer.continueCursor),
            ]
          }
        }
        if (!pages[0]?.answer) return
        let rows: unknown[] = []
        let status: Pages<unknown>["status"] = "CanLoadMore"
        for (const { answer, halves } of pages) {
          // A page that must split can lack rows, so the list ends before it for now.
          if (!answer || halves && answer.pageStatus === "SplitRequired") {
            status = "LoadingMore"
            break
          }
          rows = rows.concat(answer.page)
          if (answer.isDone) status = "Exhausted"
        }
        push(shown = { results: show(rows), status })
      }

      const list = {
        key: keyOf(args),
        more(numItems: number) {
          if (shown?.status !== "CanLoadMore") return false
          pages.push(follow(pages[pages.length - 1].answer!.continueCursor, numItems))
          push(shown = { ...shown, status: "LoadingMore" })
          return true
        },
      }
      start()
      lists.add(list)
      return () => {
        lists.delete(list)
        stop()
      }
    })
  }

  return {
    live: live as PagedQuery<Q>["live"],
    loadMore(args, more = numItems) {
      const key = keyOf(args)
      return [...lists].filter(list => list.key === key && list.more(more)).length > 0
    },
  }
}
