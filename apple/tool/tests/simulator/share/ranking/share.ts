import type { ShareAnswer, ShareReply } from "./app.contract";

export const grants = `net.fetch http://127.0.0.1:4173
secret.keep session`;

export function submitShared({ text }: { text: string }, answer: ShareAnswer | null): ShareReply {
  if (answer?.status === 200) {
    const { rank, of } = JSON.parse(answer.body);
    return { outcome: "done", message: `Ranked ${rank} of ${of}` };
  }
  if (answer && answer.status !== 409) return { outcome: "open", message: null };
  return {
    outcome: "send",
    request: {
      url: "http://127.0.0.1:4173/scores",
      headers: [
        { name: "authorization", value: "Bearer {secret:session}" },
        { name: "content-type", value: "application/json" },
      ],
      body: JSON.stringify({ text }),
    },
  };
}
