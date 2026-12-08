import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const dataset = 'BasicDataSet_v0.OutlookMailActivity_v0';
const [tenant, graphTenant, day, directory, ...identities] = process.argv.slice(2);

function recordsIn(path) {
  return readdirSync(path, { withFileTypes: true }).flatMap((entry) => {
    const file = join(path, entry.name);
    if (entry.isDirectory()) return recordsIn(file);
    if (!entry.isFile() || !entry.name.endsWith('.json')) return [];
    return readFileSync(file, 'utf8').replace(/^\uFEFF/, '').split(/\r?\n/).filter((line) => line.trim()).map((line) => JSON.parse(line));
  });
}

function utc(value) {
  return new Date(value).toISOString();
}

try {
  if (!tenant || !graphTenant || !/^\d{4}-\d{2}-\d{2}$/.test(day ?? '') || !directory || !identities.length) {
    throw new Error('Pass the Insight tenant, Graph tenant, UTC day, export directory and user-id=mailbox pairs.');
  }
  const people = new Map(identities.map((identity) => {
    const [id, mailbox, extra] = identity.toLowerCase().split('=');
    if (!id || !mailbox || extra !== undefined) throw new Error('Use user-id=mailbox for every covered user.');
    return [id, { mailbox, rows: 0, view_events: 0, flag_events: 0 }];
  }));
  if (people.size !== identities.length || new Set([...people.values()].map(({ mailbox }) => mailbox)).size !== people.size) {
    throw new Error('Use a distinct user and mailbox for each identity.');
  }
  const from = utc(`${day}T00:00:00Z`);
  if (from.slice(0, 10) !== day) throw new Error('Use a valid covered UTC day.');
  const until = utc(Date.parse(from) + 86_400_000);

  const records = recordsIn(directory);
  const jobs = records.filter((row) => row.DataSetName);
  const coverage = records.filter((row) => row.extractedUser);
  const signals = records.filter((row) => row.SignalType);
  const [job] = jobs;
  if (jobs.length !== 1 || job.DataSetName !== dataset || job.PartialUsers !== 0 || job.ErrorUsers !== 0 ||
      job.CompleteUsers !== people.size || coverage.length !== people.size || job.TotalRows !== signals.length ||
      utc(job.StartTime) !== from || utc(job.EndTime) !== until || records.length !== 1 + coverage.length + signals.length) {
    throw new Error('The export does not certify full coverage for this dataset, day and user list.');
  }

  for (const signal of signals) {
    const person = people.get(signal.puser?.toLowerCase());
    if (signal.ptenant?.toLowerCase() !== graphTenant.toLowerCase() || !person) {
      throw new Error('The export contains a signal outside the approved tenant and users.');
    }
    person.rows += 1;
    if (signal.ItemType !== 'Message' || utc(signal.StartTime).slice(0, 10) !== day) continue;
    if (signal.SignalType === 'ViewMessage') person.view_events += 1;
    if (signal.SignalType === 'MarkMessageAsRead') person.flag_events += 1;
  }

  const covered = new Set();
  for (const item of coverage) {
    const [id, tenantId] = item.extractedUser.toLowerCase().split('@');
    const person = people.get(id);
    if (!person || covered.has(id) || tenantId !== graphTenant.toLowerCase() || item.ExtractionId !== job.ExtractionId ||
        !item.IsSuccessfulUser || item.WasDropped || item.ObjectState !== 'Completed' || item.TotalRows !== person.rows ||
        utc(item.CompletedStartTimeUtc) !== from || utc(item.CompletedEndTimeUtc) !== until) {
      throw new Error('A mailbox lacks verified export coverage for this UTC day.');
    }
    covered.add(id);
  }

  for (const { mailbox, view_events, flag_events } of people.values()) {
    process.stdout.write(JSON.stringify({
      insight_tenant_id: tenant,
      day,
      mailbox,
      exported_at: utc(job.CreationTime).replace('T', ' ').slice(0, -1),
      view_events,
      flag_events,
    }) + '\n');
  }
} catch (error) {
  console.error(error instanceof SyntaxError ? 'An Outlook export record is not valid JSON.' : error.message);
  process.exitCode = 1;
}
