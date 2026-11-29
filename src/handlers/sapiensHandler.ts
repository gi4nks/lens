import type { CommandContext } from '../modules/CommandRegistry.js';
import { requestAgentApproval } from '../agent/ApprovalGate.js';
import { useAppStore } from '../store/index.js';
import { SapiensClient, boundedSapiensText, loadSapiensConfig, saveSapiensConfig } from '../sapiens/connector.js';

export async function handleSapiens(ctx: CommandContext): Promise<void> {
  const [action = 'status', ...args] = ctx.args;
  const text = args.join(' ');
  const report = (value: unknown) => ctx.addHistory({ type: 'system', content: `[Sapiens] ${typeof value === 'string' ? value : boundedSapiensText(value, 8000)}` });
  try {
    if (action === 'mode') { report(saveSapiensConfig({ mode: text as 'off' | 'manual' | 'assisted' })); return; }
    if (action === 'url') { report(saveSapiensConfig({ url: text })); return; }
    if (action === 'scope') { report(saveSapiensConfig({ scope: text })); return; }
    if (action === 'consent') {
      if (!['on', 'off'].includes(text)) throw new Error('Use consent on|off.');
      report(saveSapiensConfig({ providerConsent: text === 'on' })); return;
    }
    const client = new SapiensClient();
    if (action === 'status') { report({ ...loadSapiensConfig(), tokenConfigured: Boolean(process.env.SAPIENS_TOKEN) }); return; }
    if (action === 'test') { await client.proposals(); report('Authenticated scope read succeeded.'); return; }
    if (action === 'search') { report(await client.search(text)); return; }
    if (action === 'documents') { report(await client.documents(text)); return; }
    if (action === 'get') { report(await client.get(text)); return; }
    if (action === 'proposals') { report(await client.proposals()); return; }
    const sessionId = useAppStore.getState().activeSessionId;
    if (action === 'remember') {
      // Redaction/length validation happens before showing or sending the content.
      if (text.length < 3 || text.length > 4000 || boundedSapiensText(text, 10000) !== JSON.stringify(text)) throw new Error('Invalid memory length or credential content.');
      if (client.config.mode === 'off') throw new Error('Sapiens is disabled.');
      const approved = await requestAgentApproval(sessionId, { toolId: 'sapiens.propose', summary: `Create proposed memory in ${client.config.scope}`, preview: text });
      if (!approved) { report('Declined; no proposal created.'); return; }
      report(await client.propose(text)); return;
    }
    if (action === 'confirm' || action === 'reject') {
      const record = await client.get(text);
      if (record.status !== 'proposed') throw new Error('Only proposed memories can be confirmed or rejected here.');
      const approved = await requestAgentApproval(sessionId, { toolId: `sapiens.${action}`, summary: `${action} ${record.id} in ${client.config.scope}`, preview: boundedSapiensText(record, 24000) });
      if (!approved) { report('Declined; no transition performed.'); return; }
      report(await client.transition(text, action, record)); return;
    }
    report('status | mode off/manual/assisted | url URL | scope NAME | consent on/off | test | search QUERY | documents QUERY | get ID | remember TEXT | proposals | confirm ID | reject ID');
  } catch (error) { report(error instanceof Error ? error.message : 'Request failed.'); }
}
