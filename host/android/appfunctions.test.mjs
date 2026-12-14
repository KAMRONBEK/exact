import { test, expect } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { androidFaces, appFunctionsSource, functionIdConstant, writeAppFunctions } from './appfunctions.mjs';

const logPages = {
  signature: { name: 'logPages', description: 'Set the page you\'re on in a book.', consequence: 'writes',
    parameters: [['id', 'string'], ['page', 'number']], returns: null },
  face: { title: 'Log Pages', doors: ['apple', 'android', 'web'], digest: 'd1',
    parameters: { id: { title: 'Book', entity: 'book' }, page: { title: 'Page', description: 'The page you have read up to.', type: 'integer' } } },
};
const titled = {
  signature: { name: 'in', description: 'Costs $5 "now".', consequence: 'reads',
    parameters: [['kind', 'enum<"a","b">'], ['ratio', 'number'], ['on', 'bool'], ['note', 'option<string>']], returns: 'string' },
  face: { doors: ['android'], digest: 'd2' },
};

test('only faces whose doors name android are compiled', () => {
  const compat = { inputs: { faces: [logPages, { ...titled, face: { ...titled.face, doors: ['apple'] } }] } };
  expect(androidFaces(compat).map(f => f.signature.name)).toEqual(['logPages']);
  expect(androidFaces({})).toEqual([]);
});

test('a face becomes a declared function that calls the door with its digest, its arguments and its entities', () => {
  const source = appFunctionsSource([logPages], { book: { title: 'Book' } });
  expect(source).toContain('@AppFunctionServiceEntryPoint(serviceName = "ExactAppFunctionService", appFunctionXmlFileName = "exact_app_functions")');
  expect(source).toContain('@AppFunctionInstruction("Log Pages: Set the page you\'re on in a book.")\n    suspend fun logPages(');
  expect(source).toContain('@AppFunctionInstruction("Book: the id of a Book entry, from findBook") id: String,');
  expect(source).toContain('@AppFunctionInstruction("Page: The page you have read up to.") page: Long,');
  expect(source).toContain('call("logPages", "d1", JSONObject().put("id", id).put("page", page), mapOf("id" to "book"))');
  // The entity's kind is listed for the caller to pick an id from.
  expect(source).toContain('suspend fun findBook(text: String): List<ExactEntry> = withContext(Dispatchers.IO) { entries("book", text) }');
  expect(source).toContain('"logPages" to ExactAppFunctionService.FUNCTION_ID_LOG_PAGES,');
});

test('each plan type has its Kotlin type, a value is read back as its type, and names and text are escaped', () => {
  const source = appFunctionsSource([titled]);
  expect(source).toContain('suspend fun `in`(');
  expect(source).toContain('kind: String,');
  expect(source).toContain('ratio: Double,');
  expect(source).toContain('on: Boolean,');
  expect(source).toContain('note: String? = null,');
  expect(source).toContain('.put("note", note ?: JSONObject.NULL)');
  expect(source).toContain('@AppFunctionInstruction("Costs \\$5 \\"now\\".")');
  expect(source).toContain('): String = call("in", "d2", ');
  expect(source).toContain(' as String\n');
  expect(source).not.toContain('fun find');
});

test('a value of no AppFunctions type, a name Kotlin cannot have and a tool named like a finder are refused', () => {
  const typed = (type) => ({ ...titled, signature: { ...titled.signature, parameters: [['x', type]] } });
  expect(() => appFunctionsSource([typed('Book{id:string}')])).toThrow(/no AppFunctions type/);
  expect(() => appFunctionsSource([{ ...titled, signature: { ...titled.signature, name: 'a-b' } }])).toThrow(/not a name/);
  expect(() => appFunctionsSource([logPages, { ...titled, signature: { ...titled.signature, name: 'findBook' } }])).toThrow(/rename the tool/);
});

test('the id constant follows the compiler\'s naming', () => {
  expect(functionIdConstant('logPages')).toBe('FUNCTION_ID_LOG_PAGES');
  expect(functionIdConstant('addToShelf')).toBe('FUNCTION_ID_ADD_TO_SHELF');
});

test('the source is written only for an app with an android face, and replaces the last', () => {
  const dir = mkdtempSync(resolve(tmpdir(), 'exact-appfunctions-'));
  try {
    const out = resolve(dir, 'appfunctions'), file = resolve(out, 'java/exact/app/ExactAppFunctions.kt');
    expect(writeAppFunctions(out, { inputs: { faces: [logPages] } }, {})).toBe(true);
    expect(readFileSync(file, 'utf8')).toContain('fun logPages(');
    expect(writeAppFunctions(out, { inputs: {} }, {})).toBe(false);
    expect(existsSync(file)).toBe(false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
