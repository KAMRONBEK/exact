// What rust-host.js answers a Rust module's clock and seed imports from (`exact_data.agent_seed`, `exact_clock.now`,
// `exact_clock.epoch`; LLP 1069.005 D5), put on the link by an entry whose module imports one of them (module.mjs
// `moduleHostImports`), so that a page whose module imports none, or that has no module, carries neither the seed
// nor the launch epoch (LLP 1047.002 D4.3).
import { agentSeed, launchEpoch, time } from './clock.js';
import { rt } from './rt-link.js';
Object.assign(rt, { agentSeed, epoch: launchEpoch, time });
