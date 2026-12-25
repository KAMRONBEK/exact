import type { ShareReply } from "./app.contract";

export function submitShared({ text }: { text: string }): ShareReply {
  const score = /^(Puzzle|Practice) (\d+):([0-5]\d)(?: |$)/.exec(text);
  if (!score) return { outcome: "refused", message: "That isn't a puzzle result." };
  if (score[1] === "Practice") {
    const seconds = Number(score[2]) * 60 + Number(score[3]);
    return { outcome: "done", message: `Practice time: ${seconds} seconds` };
  }
  return { outcome: "open", message: null };
}
