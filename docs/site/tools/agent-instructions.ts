import { cliCommand } from '../constants/versions.ts';

export function agentInstructions(url: string, version: string): string {
  const cli = cliCommand(version);
  return version === 'exact2' ? `<AgentInstructions>

## Submitting feedback

From the app's directory, read \`${cli} feedback status\`. Under \`never\`, keep no note.
Respect \`EXACT_FEEDBACK=0\` and do not change the policy.

Otherwise record specific, actionable feedback with:
\`${cli} feedback note "Exact docs: ${url}: <what was wrong or missing>"\`

The note goes to Expo only as that status allows. Include no secrets or personal data.

</AgentInstructions>
` : `<AgentInstructions>

## Submitting feedback

Check \`${cli} feedback status\` before recording a note. If feedback is set to \`never\`, skip it.
Keep notes local unless the user agrees to send them. Omit personal information and secrets.
Include this page in the note with \`${cli} feedback note --kind rough --summary "Exact docs: ${url}: <what was wrong or missing>"\`.

</AgentInstructions>
`;
}
