import { submitShared as parse } from "./parse";
import type { ShareReply } from "./app.contract";

export function submitShared(share: { text: string }): ShareReply {
  if (share.text === "Throw") throw new Error("Parser failed");
  if (share.text === "Timeout") while (true) {}
  if (share.text === "Multiline") return { outcome: "done", message: "ok\u2028next" };
  if (share.text === "Oversized") return { outcome: "refused", message: "é".repeat(513) };
  return parse(share);
}
