import { readFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { parseArgs } from 'node:util';

const graph = 'https://graph.microsoft.com';
const token = readFileSync(0, 'utf8').trim();
const meetingProperty = 'microsoft.graph.eventMessage/meetingMessageType';
const meetingKinds = new Map([
  ['meetingRequest', 'invitations'],
  ['meetingAccepted', 'responses'],
  ['meetingTentativelyAccepted', 'responses'],
  ['meetingDeclined', 'responses'],
  ['meetingCancelled', 'cancellations'],
]);

function countMeetingMail(counts, message, direction) {
  const type = message.meetingMessageType;
  const kind = meetingKinds.get(type);
  if (kind) {
    counts[`${kind}_${direction}`] += 1;
  } else if (type !== 'none' && (type != null || message['@odata.type']?.startsWith('#microsoft.graph.eventMessage'))) {
    throw new Error('A calendar message has no supported meeting type.');
  }
}

function parseDay(value) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value ?? '')) throw new Error('Use YYYY-MM-DD for each date.');
  const date = new Date(`${value}T00:00:00.000Z`);
  if (date.toISOString().slice(0, 10) !== value) throw new Error('Use a valid calendar date.');
  return date;
}

async function get(path) {
  const url = new URL(path, graph);
  if (url.origin !== graph) throw new Error('Graph returned a link outside its service.');
  for (let attempt = 0; ; attempt += 1) {
    const response = await fetch(url, {
      headers: { Authorization: `Bearer ${token}`, Prefer: 'IdType="ImmutableId"' },
      redirect: 'error',
      signal: AbortSignal.timeout(30_000),
    });
    if (response.ok) return response.json();
    const retryAfter = Number(response.headers.get('retry-after')) || 2 ** (attempt + 1);
    if (response.status !== 429 || attempt >= 3 || retryAfter > 60) {
      throw new Error(`Microsoft Graph returned HTTP ${response.status}.`);
    }
    await response.body?.cancel();
    await delay(retryAfter * 1000);
  }
}

function messageQuery(field, from, until, properties) {
  return new URLSearchParams({
    $filter: `${field} ge ${from} and ${field} lt ${until}`,
    $select: properties.join(','),
    $top: '100',
  });
}

async function* messages(path) {
  const seen = new Set();
  const pages = new Set();
  while (path) {
    if (pages.has(path)) throw new Error('Microsoft Graph repeated a page link.');
    pages.add(path);
    const page = await get(path);
    for (const message of page.value) {
      if (typeof message.id !== 'string' || !message.id) throw new Error('A message has no item ID.');
      if (seen.has(message.id)) continue;
      seen.add(message.id);
      yield message;
    }
    path = page['@odata.nextLink'];
  }
}

async function collectMailbox(mailbox, { tenant, start, end, robotAddresses }) {
  const user = `/v1.0/users/${encodeURIComponent(mailbox)}`;
  const outgoingFolders = new Set();
  for (const folder of ['sentitems', 'drafts', 'outbox']) {
    const result = await get(`${user}/mailFolders/${folder}?$select=id`);
    if (typeof result.id !== 'string' || !result.id) throw new Error('A mailbox folder has no ID.');
    outgoingFolders.add(result.id);
  }
  const rows = [];
  const incomingProperties = ['id', 'isDraft', 'isRead', 'parentFolderId', meetingProperty];
  if (robotAddresses.size) incomingProperties.push('from');
  for (const date = new Date(start); date <= end; date.setUTCDate(date.getUTCDate() + 1)) {
    const from = date.toISOString();
    const next = new Date(date);
    next.setUTCDate(next.getUTCDate() + 1);
    const until = next.toISOString();
    const observed = new Date().toISOString();
    let received = 0;
    let markedRead = 0;
    let robotReceived = 0;
    let robotMarkedRead = 0;
    const meetingMail = {
      invitations_received: 0, responses_received: 0, cancellations_received: 0,
      invitations_sent: 0, responses_sent: 0, cancellations_sent: 0,
    };
    const incoming = messageQuery('receivedDateTime', from, until, incomingProperties);
    for await (const message of messages(`${user}/messages?${incoming}`)) {
      if (message.isDraft || outgoingFolders.has(message.parentFolderId)) continue;
      if (typeof message.isRead !== 'boolean') throw new Error('A message has no read status.');
      received += 1;
      if (message.isRead) markedRead += 1;
      countMeetingMail(meetingMail, message, 'received');
      if (robotAddresses.has(message.from?.emailAddress?.address?.toLowerCase())) {
        robotReceived += 1;
        if (message.isRead) robotMarkedRead += 1;
      }
    }
    let sent = 0;
    const sentQuery = messageQuery('sentDateTime', from, until, ['id', 'isDraft', meetingProperty]);
    for await (const message of messages(`${user}/mailFolders/sentitems/messages?${sentQuery}`)) {
      if (message.isDraft) continue;
      sent += 1;
      countMeetingMail(meetingMail, message, 'sent');
    }
    rows.push({
      insight_tenant_id: tenant,
      day: from.slice(0, 10),
      mailbox,
      observed_at: observed.replace('T', ' ').slice(0, -1),
      received,
      marked_read: markedRead,
      sent,
      robot_received: robotAddresses.size ? robotReceived : null,
      robot_marked_read: robotAddresses.size ? robotMarkedRead : null,
      ...meetingMail,
    });
  }
  return rows;
}

try {
  const { values, positionals } = parseArgs({
    options: { robot: { type: 'string', multiple: true } },
    allowPositionals: true,
  });
  const [tenant, startDay, endDay, ...mailboxes] = positionals;
  if (!token || !tenant || !mailboxes.length) {
    throw new Error('Pass tenant ID, first day, last day, and mailbox addresses. Supply the Graph token on stdin.');
  }
  const start = parseDay(startDay);
  const end = parseDay(endDay);
  if (end < start) throw new Error('The last day must not precede the first day.');
  if (end.toISOString().slice(0, 10) >= new Date().toISOString().slice(0, 10)) {
    throw new Error('Collect complete UTC days only.');
  }
  const selectedMailboxes = [...new Set(mailboxes.map((mailbox) => mailbox.toLowerCase()))];
  const robotAddresses = new Set((values.robot ?? []).map((address) => address.trim().toLowerCase()));
  if (robotAddresses.has('')) throw new Error('Use a mailbox address for each robot.');
  const rows = await Promise.all(selectedMailboxes.map((mailbox) => collectMailbox(mailbox, { tenant, start, end, robotAddresses })));
  process.stdout.write(rows.flat().map((row) => JSON.stringify(row)).join('\n') + '\n');
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
