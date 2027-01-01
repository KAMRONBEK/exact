declare module "exact:http" {
  /** The actor returns a promise. A one-shot mutation outside the actor returns synchronously. */
  export function fetch(url: string, options: RequestOptions & (
    | { exactTimeout?: never }
    /** Native actors accept 1 through 30000 whole milliseconds for all hops and the reply, tested on macOS. */
    | { exactTimeout: number; exactBodyTo?: never }
  )): Promise<Response> | Response;
  /**
   * The bytes of the pending `exactBodyFrom` that have gone out, for another source of the
   * actor to read. `undefined` while the actor sends no file.
   */
  export function uploadProgress(): { readonly loaded: number; readonly total: number } | undefined;
}
