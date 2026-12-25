const LEVELS = ['lvl0', 'lvl1', 'lvl2', 'lvl3', 'lvl4', 'lvl5', 'lvl6'];

export type Hit = { url: string; hierarchy: Record<string, string | null>; description?: string; content?: string | null };

// Algolia returns the text of a record as escaped HTML.
const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' };

const validCodePoint = (code: number) =>
  Number.isInteger(code) && code > 0 && code <= 0x10ffff && (code < 0xd800 || code > 0xdfff);

export const decodeEntities = (text: string) =>
  text.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (entity, name: string) => {
    if (name.startsWith('#')) {
      const code = name[1].toLowerCase() === 'x' ? parseInt(name.slice(2), 16) : Number(name.slice(1));
      return validCodePoint(code) ? String.fromCodePoint(code) : entity;
    }
    const key = name.toLowerCase();
    return Object.hasOwn(ENTITIES, key) ? ENTITIES[key] : entity;
  });

export const hitTitle = (hit: Hit) =>
  LEVELS.map(level => hit.hierarchy[level]).filter((value): value is string => Boolean(value)).map(decodeEntities).join(' > ');
