export async function parseItem(raw: string): Promise<{ id: string; count: number }> {
  const { number, pairSchema, string, parsePair } = await import("tiny-schema");
  const schema = pairSchema("id", string(), "count", number());
  const parsed = parsePair(schema, JSON.parse(raw));
  return { id: parsed.first, count: parsed.second };
}
