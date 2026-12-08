import { createInterface } from 'node:readline';

const [tenant, day, completedAt, ...mailboxes] = process.argv.slice(2);

function utc(value) {
  if (typeof value !== 'string' || !/(?:Z|[+-]\d\d:\d\d)$/.test(value)) {
    throw new Error('Use an ISO timestamp with an explicit timezone.');
  }
  return new Date(value).toISOString();
}

try {
  if (!tenant || !/^\d{4}-\d{2}-\d{2}$/.test(day ?? '') || !mailboxes.length) {
    throw new Error('Pass the tenant, covered UTC day, export completion time, and covered mailboxes.');
  }
  const start = utc(`${day}T00:00:00Z`);
  if (start.slice(0, 10) !== day) throw new Error('Use a valid covered UTC day.');
  const completion = utc(completedAt);
  if (completion.slice(0, 10) <= day) throw new Error('The export must cover a full UTC day.');
  const views = new Map(mailboxes.map((mailbox) => [mailbox.toLowerCase(), new Set()]));

  for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
    if (!line.trim()) continue;
    const record = JSON.parse(line);
    if (record.signal_type !== 'ViewMessage') continue;
    const messages = views.get(record.mailbox?.toLowerCase());
    if (!messages) throw new Error('An Outlook view is outside the covered mailboxes.');
    if (utc(record.opened_at).slice(0, 10) !== day) continue;
    if (typeof record.message_id !== 'string' || !record.message_id.trim()) {
      throw new Error('An Outlook view has no verified message ID.');
    }
    messages.add(record.message_id);
  }

  for (const [mailbox, messages] of views) {
    if (!messages.size) continue;
    process.stdout.write(JSON.stringify({
      insight_tenant_id: tenant,
      day,
      mailbox,
      exported_at: completion.replace('T', ' ').slice(0, -1),
      unique_opened: messages.size,
    }) + '\n');
  }
} catch (error) {
  console.error(error instanceof SyntaxError ? 'An Outlook view record is not valid JSON.' : error.message);
  process.exitCode = 1;
}
