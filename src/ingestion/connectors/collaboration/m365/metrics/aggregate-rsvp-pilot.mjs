import { createInterface } from 'node:readline';

const [tenant, observedAt] = process.argv.slice(2);
const actors = new Set(['Robot', 'Manual Outlook']);
const outcomes = new Set(['accepted', 'declined', 'tentative']);

function utc(value) {
  if (typeof value !== 'string' || !/(?:Z|[+-]\d\d:\d\d)$/.test(value)) {
    throw new Error('Use an ISO timestamp with an explicit timezone.');
  }
  return new Date(value).toISOString();
}

function identity(value) {
  if (typeof value !== 'string' || !value.trim()) throw new Error('A verified RSVP has incomplete identity.');
  return value.trim();
}

try {
  if (!tenant) throw new Error('Pass the Insight tenant ID and observation time.');
  const observation = utc(observedAt);
  const replies = new Map();
  for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
    if (!line.trim()) continue;
    const record = JSON.parse(line);
    const { actor, outcome } = record;
    if (!actors.has(actor) || !outcomes.has(outcome)) throw new Error('A verified RSVP has an invalid actor or outcome.');
    const received = utc(record.received_at);
    if (received > observation) throw new Error('An RSVP arrived after the observation time.');
    const day = received.slice(0, 10);
    const organizer = identity(record.organizer).toLowerCase();
    const responder = identity(record.responder).toLowerCase();
    const meeting = identity(record.ical_uid);
    const key = JSON.stringify([day, organizer, meeting, responder]);
    const previous = replies.get(key);
    if (previous && previous.actor !== actor) {
      throw new Error('The evidence conflicts for the same meeting and responder.');
    }
    if (!previous || previous.received < received) {
      replies.set(key, { day, actor, outcome, responder, received, conflict: false });
    } else if (previous.received === received && previous.outcome !== outcome) {
      previous.conflict = true;
    }
  }

  const groups = new Map();
  for (const { day, actor, outcome, responder, conflict } of replies.values()) {
    if (conflict) throw new Error('The latest verified outcomes conflict for the same meeting and responder.');
    const key = JSON.stringify([day, actor]);
    if (!groups.has(key)) {
      groups.set(key, { day, actor, accepted: 0, declined: 0, tentative: 0, responders: new Set() });
    }
    const group = groups.get(key);
    group[outcome] += 1;
    group.responders.add(responder);
  }
  for (const { responders, ...counts } of groups.values()) {
    process.stdout.write(JSON.stringify({
      insight_tenant_id: tenant,
      observed_at: observation.replace('T', ' ').slice(0, -1),
      ...counts,
      unique_responders: responders.size,
    }) + '\n');
  }
} catch (error) {
  console.error(error instanceof SyntaxError ? 'An RSVP record is not valid JSON.' : error.message);
  process.exitCode = 1;
}
