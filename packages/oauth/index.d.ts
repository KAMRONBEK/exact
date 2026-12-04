// @exact/oauth's public API (LLP 1146 D5), for the type checker and for
// reading: `index.ts` implements it, and `test/types.ts`, given to the type
// checker by a case in `test/oauth.test.ts`, confirms the two agree. The
// recipe is docs/recipes/oauth.md.

/** What `session()` answers; `OAuthSession` in Contract. */
export interface OAuthSession {
  signedIn: boolean;
  /** The ID token's `sub`, or "" without one. */
  subject: string;
  /** When the access token expires, in epoch milliseconds by the provider's clock; 0 when unknown. */
  expiresAt: number;
  scopes: string[];
  /** Why the next sign-in cannot be prepared or the last session ended, for the person; "" otherwise. */
  error: string;
  /** The last session ended, by the provider or because the package could not go on with it: `error` says why; false for a sign-in that cannot be prepared. */
  ended: boolean;
}

/** What `signIn()` and `signOut()` answer; `OAuthResult` in Contract. */
export interface OAuthResult {
  ok: boolean;
  /** A stable code: "access_denied", "cancelled", "popup_blocked", "state_mismatch", "issuer_mismatch", "invalid_grant", "auth_session", "network", "server", "config", "invalid_response", the provider's OAuth error code, or, on a sign-out that is ok, "end_session": the provider's own sign-in may stand. */
  code: string;
  /** A sentence for the person; "" when ok with no `code`. */
  error: string;
  /** Trying again later may succeed. */
  retryable: boolean;
  /** The HTTP status, 400 or over, of the reply that failed, or 502 for a failed system auth session; 0 otherwise: no reply came, or the package refused a 2xx or 3xx it could not use. */
  status: number;
}

export interface OAuthConfig {
  /** The issuer. Discovery reads `<issuer>/.well-known/openid-configuration`, then RFC 8414's document. */
  issuer?: string;
  /** Endpoints for a provider without discovery. With an exact `issuer` (no `issuerTemplate`), `authorization` and `token` both given make no discovery: the ID token and a callback's `iss` are still checked against `issuer`, a callback without `iss` is taken, and sign-out revokes only at `revocation`. Otherwise they override what discovery found. `endSession` is where `signOut`'s `endSession` ends the provider's own sign-in (`end_session_endpoint`, OpenID Connect RP-Initiated Logout 1.0 §2). */
  endpoints?: { authorization?: string; token?: string; revocation?: string; endSession?: string };
  clientId: string;
  scopes: string[];
  /** The `secret.keep` name the session is kept under. */
  key: string;
  /** The origins `fetch` and `json` may send the access token to, such as `https://api.example.com`. */
  apis: string[];
  /** Only for a provider whose app client types demand one; a secret in an app is not confidential (RFC 8252 §8.5). */
  clientSecret?: string;
  /** How `clientSecret` is sent (RFC 6749 §2.3.1): in the body ("post", the default) or as HTTP Basic ("basic"), an empty one included. */
  tokenAuth?: 'post' | 'basic';
  /** Extra authorization request parameters a provider documents (`access_type`, `prompt`, `audience`). */
  authorizationParams?: Record<string, string>;
  /** Send `scope` with each refresh, for a provider that requires it. */
  refreshScopes?: boolean;
  /** Other spellings of the issuer the ID token's `iss` may use (Google's `accounts.google.com`). */
  issuerAliases?: string[];
  /** Audiences an ID token may name beside `clientId`; one naming any other is refused (OIDC Core §3.1.3.7, step 3). */
  trustedAudiences?: string[];
  /** The discovery document's `issuer` names `{tenantid}`, filled from the ID token's `tid` (Entra's `common`). */
  issuerTemplate?: boolean;
  /** Token endpoint errors that also mean the session is over: a code, or a code with the status it comes with (OneLogin's `{ error: 'invalid_request', status: 401 }`, GitHub's `'bad_refresh_token'`). */
  endedErrors?: (string | { error: string; status: number })[];
  /** Retry a refresh once at once when no reply came, for a provider set to accept the previous refresh token for a while (Okta's grace period, Auth0's rotation overlap). */
  retryLostRefresh?: boolean;
  /** Read `scope` in a token reply as comma-separated (GitHub). */
  commaScopes?: boolean;
  /** Take a token reply without `token_type` as Bearer (LinkedIn, Notion). */
  bearerByDefault?: boolean;
  /** Callback errors that mean the person declined (Apple's `user_cancelled_authorize`). */
  cancelCodes?: string[];
  /** Ask the browser for a private session with no shared cookies, to choose another account. */
  ephemeral?: boolean;
  /** The end-session request's parameter that names the callback, for a provider that does not call it `post_logout_redirect_uri` (RP-Initiated Logout 1.0 §2). */
  logoutRedirectParam?: string;
  /** The callback; the default is `authCallback()`. With `signIn`'s `authorize`, the redirect URI the provider registered. */
  callback?: string;
  /** The statuses an API answers an expired access token with: `[401]` by default (RFC 6750 §3.1); `[401, 403]` for a gateway that answers 403. `fetch` and `json` refresh once on each. A token an API refused right after the refresh that brought it refreshes again only once it has expired by the API's `Date`, or, its expiry unknown, a minute after that refusal; where the app cannot read the API's `Date` (from another origin, a browser shows it only when the API exposes it), each read the API refuses refreshes once, as without this limit. */
  expiredStatus?: number[];
  /** The transport of every request the package makes; `fetch` by default. For a demo's server in the app, or a provider's cookies. */
  fetch?: (url: string, init: RequestInit) => Promise<Response>;
  /** Hears what the session did, for an app's diagnostics (`OAuthEvent`). */
  log?: (event: OAuthEvent) => void;
}

/**
 * What the session did, for `log`. It carries no token: `token`, `sent` and
 * `got` are refresh tokens' prints, the first six hex digits of their SHA-256
 * ("" for none). `refreshed`'s `expiresIn` is in seconds, 0 when unknown.
 * At `refresh-failed` the session stands; the event carries the reply's
 * status (400 or over, else 0) and OAuth error, or status 0 and `network`
 * when none came (`config` when the grants refused the request). At `ended`
 * the session ended, the provider's refusal or the package's. `refused`: an
 * API refused the access token again after a refresh.
 */
export type OAuthEvent =
  | { type: 'signed-in'; token: string }
  | { type: 'refreshed'; sent: string; got: string; expiresIn: number }
  | { type: 'refresh-failed'; sent: string; status: number; code: string }
  | { type: 'ended'; sent: string; status: number; code: string }
  | { type: 'refused'; status: number; url: string }
  | { type: 'signed-out' };

/** The authorization request a sign-in sends, as `authorize` receives it. */
export interface OAuthAuthorization {
  /** The whole request: the endpoint with `params` in its query. */
  url: string;
  /** The authorization endpoint. */
  endpoint: string;
  /** `response_type`, `client_id`, `redirect_uri`, `scope`, `state`, the PKCE challenge, `nonce` with `openid`, and `authorizationParams` with the sign-in’s `params` overrides. */
  params: Record<string, string>;
  /** The package's transport (`OAuthConfig.fetch`, else `fetch`), to send it with. */
  fetch: (url: string, init: RequestInit) => Promise<Response>;
}

export interface OAuthSignIn {
  /** OIDC nonce for this sign-in, requiring openid: a non-empty string checked against the ID token. Omit to generate one. Use a fresh value for each sign-in. */
  nonce?: string;
  /** Extra authorization parameters for this press, overriding authorizationParams. The package's own fields (response_type, client_id, redirect_uri, scope, state, code_challenge, code_challenge_method, nonce and max_age) are refused with TypeError. */
  params?: Record<string, string>;
  /** For an app that signs the person in with its own screens (LLP 1146 D8): sends the authorization request as the provider documents, and answers the URL it redirected to. Throw an `OAuthError` to say why it could not. */
  authorize?: (request: OAuthAuthorization) => Promise<string>;
}

export interface OAuthSignOut {
  /** Also end the person's sign-in at the provider (OpenID Connect RP-Initiated Logout 1.0), so that the next sign-in
   *  shows the provider's page instead of completing as the same account. The browser opens the provider's end-session
   *  endpoint with the ID token as `id_token_hint`, `client_id`, the callback and `state`; the provider may omit `state`
   *  when it sends the person back, but its return must carry neither `code` nor `error`; the runner and Android
   *  complete their oldest live logout. The web completes the popup's own logout or, after severance, only the live
   *  logout holding the identity that the callback read from that popup. An unaddressed state-less return completes nothing. Register the callback as a
   *  post-logout redirect URI. Send it from a press, as `signIn`. On the web that press reserves the provider window
   *  while sign-out waits for the store lease. The app session ends and its revocable token is revoked under that lease before the browser opens. A browser step that
   *  does not finish is answered as `ok` with code "end_session" and a sentence in `error`; a later end-session
   *  sign-out retries that login. A provider that names no end-session endpoint gives the same answer but cannot be retried. */
  endSession?: boolean;
}

/** A failed authorized request. A resource source that throws it keeps its last answer (LLP 1016 D4) and exposes a nonempty `code` as `failure(x).code` via `reason`. */
export declare class OAuthError extends Error {
  code: string;
  /** What `failure(x).reason` reads (and `failure(x).code` when nonempty): the same code. */
  reason: string;
  status: number;
  retryable: boolean;
  /** The person must sign in again. */
  signedOut: boolean;
  constructor(code: string, message: string, status?: number, retryable?: boolean, signedOut?: boolean);
}

/** The store as an app's sources receive it. */
export interface OAuthStore {
  get(name: string): string | null;
  set(name: string, value: string): void;
  forget(name: string): void;
  /** Serialize work and refresh this name from shared storage before it starts. Browser stores coordinate all same-origin realms. */
  exclusive?<T>(name: string, work: () => Promise<T>): Promise<T>;
}

export interface OAuthProvider {
  /** The session the store keeps. While signed out it also readies the next sign-in, which may fetch the discovery document. */
  session(store: OAuthStore): Promise<OAuthSession>;
  /** Opens the provider's sign-in, then exchanges and keeps the tokens. Send it from a press. With `authorize`, the app's own sign-in sends the authorization request instead. */
  signIn(store: OAuthStore, options?: OAuthSignIn): Promise<OAuthResult>;
  /** Takes and ends the current session and revokes that login under one store lease. A revoke with no reply, a 429, or a 5xx response is retried only by a later sign-out in this runtime; any other reply drops the token. With `endSession`, opens the provider after releasing the lease and retains a failed provider logout for a later end-session press. */
  signOut(store: OAuthStore, options?: OAuthSignOut): Promise<OAuthResult>;
  /** `fetch` with the access token, to an origin in `apis`; refreshes once on 401 (`expiredStatus`). Answers the `Response`.
   *  A request refused after its sign-in ended is not sent again: it throws `OAuthError` `signed_out`, or
   *  `session_changed` when the person has signed in again since it was sent. */
  fetch(store: OAuthStore, url: string, init?: RequestInit): Promise<Response>;
  /** As `fetch`, then the parsed JSON body; any status that is not 2xx throws `OAuthError`. */
  json(store: OAuthStore, url: string, init?: RequestInit): Promise<unknown>;
  /** The kept ID token's claims; `null` while signed out or with none. */
  claims(store: OAuthStore): Record<string, unknown> | null;
  /** The kept ID token itself, for a service set up to accept this issuer's as the person's proof (Convex's `setAuth`);
   *  `null` while signed out or with none. It is read at once, so a source can hand it on in its own turn. It is the
   *  person's credential: keep it in data code, and never answer it to Contract, where an answer is kept and shown. */
  idToken(store: OAuthStore): string | null;
  /** The access token the store holds now, or `null` while signed out. Synchronous: no refresh and no clock.
   *  For a socket's first message after open or an SDK; send it only to the API it was issued for, never in a URL.
   *  Unlike `fetch`, this cannot check the destination against `apis`. Keep this credential in data code;
   *  never answer it to Contract, where an answer is kept and shown. When the service reports expiry, await
   *  `refresh(store)` and ask again on success; do not hold a copy across a refresh or sign-out. */
  accessToken(store: OAuthStore): string | null;
  /** Refreshes the session now, for a service that said the access or ID token had expired: data code reads no clock to see
   *  it. A provider need not issue an ID token on a refresh (OIDC Core §12.2): the kept one then stands. */
  refresh(store: OAuthStore): Promise<OAuthResult>;
}

/** A provider: one per issuer and client, made once at module level. */
export declare function oauth(config: OAuthConfig): OAuthProvider;
