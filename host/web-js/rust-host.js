// The closed host table a Rust module may import (`exact_data.{random, agent_seed}`, `exact_clock.{now, epoch}`; LLP
// 1069.005 D5), with the taint its reads leave. A page loads rust-data.js through this module where its Rust module
// imports from the table (module.mjs `moduleHostImports`), so that the chunk of a module that imports nothing holds
// no table (LLP 1047.002 D4.3). The seed, the epoch and `time` are on the runtime link where the module imports one
// of them (rust-link.js).
import { rt } from './rt-link.js';
import { install as load, refuseImports } from './rust-data.js';
const MAX_RANDOM = 65536, ALLOWED_IMPORTS = { exact_data: ['random', 'agent_seed'], exact_clock: ['now', 'epoch'] };

/** The table for `compiled`, which is refused where it imports anything else, or the seed or the clock in an entry
 * that linked no answer to them: one whose module imported neither when it was built (rust-link.js). `memory` gives
 * the running instance's memory and `phase` what the module is being called for: an overlay (`op 5`) must be
 * deterministic, so it reads nothing ambient. A read taints the module for good, across the instances a failed call
 * replaces, and `tainted` says so again for each answer. */
function hostTable(compiled, memory, phase) {
  const answered = rt.epoch ? ALLOWED_IMPORTS : { exact_data: ['random'] };
  refuseImports(WebAssembly.Module.imports(compiled).filter(i => i.kind !== 'function' || !Object.hasOwn(answered, i.module) || !answered[i.module].includes(i.name)));
  let entropy = false, clock = false;
  const noteEntropy = () => { entropy = true; globalThis.__exactAmbientEntropy?.(); };
  const noteClock = () => { clock = true; globalThis.__exactClock?.(); };
  const refuseOverlay = what => { if (phase() === 'overlay') throw new Error(`overlay must be deterministic: cannot read ${what} during overlay`); };
  return {
    imports: {
      exact_data: {
        random: (ptr, len) => {
          refuseOverlay('randomness');
          const offset = ptr >>> 0, count = len >>> 0;
          if (count > MAX_RANDOM) throw new Error(`exact_data.random: at most ${MAX_RANDOM} bytes a draw, not ${count}`);
          const mem = memory();
          if (!mem || offset + count > mem.buffer.byteLength) throw new Error('exact_data.random: buffer out of bounds');
          if (count > 0) {
            globalThis.crypto.getRandomValues(new Uint8Array(mem.buffer, offset, count));
            noteEntropy();
          }
        },
        agent_seed: () => {
          refuseOverlay('agent seed');
          noteEntropy();
          return rt.agentSeed();
        },
      },
      exact_clock: {
        now: () => {
          refuseOverlay('ambient clock');
          noteClock();
          if (!rt.clock.agent) rt.time();
          return rt.clock.now;
        },
        epoch: () => {
          refuseOverlay('ambient clock');
          noteClock();
          return rt.epoch();
        },
      },
    },
    tainted() {
      if (entropy) globalThis.__exactAmbientEntropy?.();
      if (clock) globalThis.__exactClock?.();
    },
  };
}

/** rust-data.js `install`, with the table. */
export const install = (data, sources, fetched) => load(data, sources, fetched, hostTable);
