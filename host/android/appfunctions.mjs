// @ref LLP 1133.023 D8, D9 — the generated AppFunctions service: one Kotlin file per app from its faces whose doors
// name `android`, which the AppFunctions compiler (KSP) turns into a concrete `AppFunctionService`, its function ids
// and the XML the system indexes (androidx.appfunctions' `AppFunctionServiceEntryPoint`). Each function hands its call
// to the reader's tool door (`dev.exact.canvas.Tools`), as Apple's generated intents hand theirs to ExactToolDoor
// (host/apple/intents.mjs), and throws the door's failures as the matching `AppFunctionException`. A face's entity
// parameter takes a content index entry's id, which a generated `find<Kind>` function lists from the host's mirror.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

/** The faces this platform compiles: `compat.inputs.faces` of the bake, each `{signature, face}` whose doors name `android`. */
export const androidFaces = (compat) => (compat?.inputs?.faces ?? []).filter(f => (f.face?.doors ?? []).includes('android'));

/** The generated service's class, which the build declares in the manifest (app/build.gradle.kts). */
export const SERVICE = 'exact.app.ExactAppFunctionService';
/** The XML the compiler writes into the APK's assets, which the service's `android.app.appfunctions.v2` names. */
export const XML = 'exact_app_functions';

const KEYWORDS = new Set(['as', 'break', 'class', 'continue', 'do', 'else', 'false', 'for', 'fun', 'if', 'in', 'interface', 'is', 'null',
  'object', 'package', 'return', 'super', 'this', 'throw', 'true', 'try', 'typealias', 'typeof', 'val', 'var', 'when', 'while']);
const name = (word) => {
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(word)) throw new Error(`host/android: appfunctions: \`${word}\` is not a name a Kotlin function can have`);
  return KEYWORDS.has(word) ? `\`${word}\`` : word;
};
// A Kotlin string: JSON's escapes but `\f`, which Kotlin lacks, and `$`, which starts a template.
const literal = (text) => JSON.stringify(String(text).replaceAll('\f', ' ')).replaceAll('$', '\\$');
const typeName = (word) => word[0].toUpperCase() + word.slice(1);
const finder = (kind) => `find${typeName(kind)}`;

/** A parameter's or a value's Kotlin type and how the door's JSON value becomes it. */
function kotlinType(planType, face) {
  const optional = /^option<(.*)>$/.exec(planType);
  if (optional) {
    const inner = kotlinType(optional[1], face);
    return { type: `${inner.type}?`, optional: true, put: v => `${v} ?: JSONObject.NULL`, from: v => `${v}?.let { ${inner.from('it')} }` };
  }
  if (planType === 'string' || planType.startsWith('enum<')) return { type: 'String', from: v => `${v} as String` };
  if (planType === 'bool') return { type: 'Boolean', from: v => `${v} as Boolean` };
  if (planType === 'number') return face?.type === 'integer'
    ? { type: 'Long', from: v => `(${v} as Number).toLong()` }
    : { type: 'Double', from: v => `(${v} as Number).toDouble()` };
  throw new Error(`host/android: appfunctions: a ${planType} has no AppFunctions type (the compiler's intents-face-type should have refused it)`);
}

/** What the caller's agent reads of a word: the face's title, then its description, joined. */
const instruction = (...words) => words.filter(w => typeof w === 'string' && w.trim()).join(': ');

/** The Kotlin of the app's AppFunctions entry point for `faces` (`androidFaces`), with `entities` (app.json's
 * `intents.entities`) for their entity parameters. */
export function appFunctionsSource(faces, entities = {}) {
  const tools = faces.map(f => f.signature.name);
  const kinds = [...new Set(faces.flatMap(f => Object.values(f.face.parameters ?? {}).map(p => p.entity).filter(Boolean)))].sort();
  for (const kind of kinds) if (tools.includes(finder(kind))) throw new Error(`host/android: appfunctions: tool \`${finder(kind)}\` has the name of the function that lists ${kind} entries; rename the tool`);
  const functions = faces.map(({ signature, face }) => {
    const said = face.parameters ?? {};
    const params = signature.parameters.map(([param, planType]) => {
      const p = said[param] ?? {};
      const { type, optional } = kotlinType(planType, p);
      const entity = p.entity ? `the id of a ${entities[p.entity]?.title ?? p.entity} entry, from ${finder(p.entity)}` : '';
      const words = instruction(p.title, p.description, entity);
      return `        ${words ? `@AppFunctionInstruction(${literal(words)}) ` : ''}${name(param)}: ${type}${optional ? ' = null' : ''},`;
    });
    const args = signature.parameters.map(([param, planType]) =>
      `.put(${literal(param)}, ${kotlinType(planType, said[param]).put?.(name(param)) ?? name(param)})`).join('');
    const entityArgs = Object.entries(said).filter(([, p]) => p.entity).map(([param, p]) => `${literal(param)} to ${literal(p.entity)}`);
    const returns = signature.returns ? kotlinType(signature.returns) : null;
    const call = `call(${literal(signature.name)}, ${literal(face.digest)}, JSONObject()${args}, ${entityArgs.length ? `mapOf(${entityArgs.join(', ')})` : 'emptyMap()'})`;
    return `
    @AppFunctionDeclaration(isDescribedByKDoc = false)
    @AppFunctionInstruction(${literal(instruction(face.title, signature.description) || signature.name)})
    suspend fun ${name(signature.name)}(
${params.join('\n')}
    )${returns ? `: ${returns.type} = ${returns.from(call)}` : ` {\n        ${call}\n    }`}
`;
  });
  const finders = kinds.map(kind => {
    const title = entities[kind]?.title ?? typeName(kind);
    return `
    @AppFunctionDeclaration(isDescribedByKDoc = false)
    @AppFunctionInstruction(${literal(`Lists the app's ${title} entries whose title or description contains the text (all for an empty text), at most 100: a ${title} parameter takes an entry's id.`)})
    suspend fun ${finder(kind)}(text: String): List<ExactEntry> = withContext(Dispatchers.IO) { entries(${literal(kind)}, text) }
`;
  });
  return `// Generated by host/android/appfunctions.mjs from app.json's \`intents\` and the plan's tools (LLP 1133.023 D8). Not edited by hand.
package exact.app

import androidx.appfunctions.AppFunctionAppUnknownException
import androidx.appfunctions.AppFunctionCancelledException
import androidx.appfunctions.AppFunctionDeclaration
import androidx.appfunctions.AppFunctionDisabledException
import androidx.appfunctions.AppFunctionInstruction
import androidx.appfunctions.AppFunctionInvalidArgumentException
import androidx.appfunctions.AppFunctionLimitExceededException
import androidx.appfunctions.AppFunctionSerializable
import androidx.appfunctions.AppFunctionService
import androidx.appfunctions.AppFunctionServiceEntryPoint
import dev.exact.canvas.ContentIndex
import dev.exact.canvas.ToolFunctions
import dev.exact.canvas.Tools
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** A content index entry, as a \`find\` function lists it. */
@AppFunctionSerializable(isDescribedByKDoc = false)
class ExactEntry(
    @AppFunctionInstruction("What a parameter of its kind takes.") val id: String,
    val title: String,
    val description: String,
)

/** The faces whose doors name android, each a call through the reader's tool door (dev.exact.canvas.Tools). */
@AppFunctionServiceEntryPoint(serviceName = "ExactAppFunctionService", appFunctionXmlFileName = ${literal(XML)})
abstract class ExactAppFunctions : AppFunctionService() {
${[...functions, ...finders].join('')}
    /** The door's answer to a call: its value, or its failure as the AppFunctions exception that names it. The
     * coroutine's cancellation is the caller's. */
    private suspend fun call(tool: String, digest: String, args: JSONObject, entities: Map<String, String>): Any? =
        suspendCancellableCoroutine { done ->
            val cancellation = Tools.Cancellation()
            done.invokeOnCancellation { cancellation.cancel() }
            Tools.call(applicationContext, tool, args, digest, entities, cancellation) { answer ->
                when (answer) {
                    is Tools.Answer.Value -> done.resume(answer.value)
                    is Tools.Answer.Failure -> done.resumeWithException(when (answer.kind) {
                        Tools.Answer.Kind.INVALID_ARGUMENT -> AppFunctionInvalidArgumentException(answer.message)
                        Tools.Answer.Kind.DISABLED -> AppFunctionDisabledException(answer.message)
                        Tools.Answer.Kind.LIMIT_EXCEEDED -> AppFunctionLimitExceededException(answer.message)
                        Tools.Answer.Kind.CANCELLED -> AppFunctionCancelledException(answer.message)
                        Tools.Answer.Kind.APP_UNKNOWN -> AppFunctionAppUnknownException(answer.message)
                    })
                }
            }
        }

    private fun entries(kind: String, text: String): List<ExactEntry> =
        ContentIndex(filesDir).entries().asSequence()
            .filter { it.optString("kind") == kind }
            .filter { e -> text.isEmpty() || listOf("title", "description").any { e.optString(it).contains(text, ignoreCase = true) } }
            .take(100)
            .map { ExactEntry(it.optString("id"), it.optString("title"), it.optString("description")) }
            .toList()
}

/** Each tool's function id, for its enabled state (dev.exact.canvas.Tools). */
class ExactToolFunctions : ToolFunctions {
    override val ids = mapOf(
${tools.map(t => `        ${literal(t)} to ExactAppFunctionService.${functionIdConstant(t)},`).join('\n')}
    )
}
`;
}

/** The constant the compiler gives function `fn`'s id in the generated service's companion. */
export const functionIdConstant = (fn) => `FUNCTION_ID_${fn.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toUpperCase()}`;

/** Write the app's AppFunctions source under `directory` (`java/`), replacing what was there; false when no face names
 * android, which leaves the directory empty and the APK without AppFunctions. */
export function writeAppFunctions(directory, compat, entities) {
  rmSync(directory, { recursive: true, force: true });
  const faces = androidFaces(compat);
  if (!faces.length) return false;
  const dir = resolve(directory, 'java/exact/app');
  mkdirSync(dir, { recursive: true });
  writeFileSync(resolve(dir, 'ExactAppFunctions.kt'), appFunctionsSource(faces, entities));
  return true;
}

/** The Gradle arguments for the faces in `compat` whose doors name android: the entry point written under `directory`
 * and named by `-PappFunctions`, or none (`writeAppFunctions`). */
export const appFunctionsArgs = (directory, compat, entities) => writeAppFunctions(directory, compat, entities) ? [`-PappFunctions=${directory}`] : [];
