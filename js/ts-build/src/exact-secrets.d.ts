declare module "exact:secrets" {
  /** Only a missing item resolves to null. Store failures reject. */
  export function read(name: string): Promise<string | null>;
  /** A one-shot send can store up to 64 KiB of UTF-8 text. */
  export function write(name: string, value: string): Promise<void>;
  /** A one-shot send can remove an item. Absence counts as success. */
  export function remove(name: string): Promise<void>;
}
