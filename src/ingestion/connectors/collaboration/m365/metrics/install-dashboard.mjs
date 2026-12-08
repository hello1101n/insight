const api = '/api/v3/v1';
const emailActivity = 'silver.class_collab_email_activity';
const daily = { column: 'date', type: 'string', as_name: 'day', label: 'Day (UTC)' };
const descending = { field: 'day', direction: 'desc' };
const fromExchange = { column: 'data_source', type: 'string', op: 'eq', value: 'insight_m365' };

const total = (column, as_name, label) => ({ column, as_name, label, type: 'int', agg: 'sum' });
const activeMailboxes = (counter, label) => ({
  column: 'person_key', as_name: counter, label, type: 'string', agg: 'count_distinct',
  when: [{ column: counter, type: 'int', op: 'gt', value: 0 }],
});

const exchangeMetric = (fields) => ({
  table: emailActivity, fields: [daily, ...fields],
  filters: [fromExchange], group_by: ['day'], order_by: descending, limit: 30,
});

const count = (column, as_name, label) => ({ column, as_name, label, type: 'int' });
const byMailbox = { column: 'mailbox', as_name: 'mailbox', label: 'Mailbox', type: 'string' };
const mailboxMetric = (fields, mailboxIndex = 0) => ({
  table: 'silver.m365_mailbox_comparison',
  fields: [
    { ...daily, column: 'day' },
    ...fields.slice(0, mailboxIndex),
    byMailbox,
    ...fields.slice(mailboxIndex),
  ],
  order_by: descending,
  limit: 50,
});

const cards = [
  {
    name: 'M365 · Email activity',
    note: 'Exchange reports sends, deliveries, and read events for each day. One message can produce several read events.',
    query: exchangeMetric([
      total('sent_count', 'sent', 'Sent'),
      total('received_count', 'received', 'Delivered'),
      total('read_count', 'read_events', 'Read events'),
    ]),
  },
  {
    name: 'M365 · Active mailboxes',
    note: 'Each column counts distinct mailboxes with a positive Exchange counter on the day shown.',
    query: exchangeMetric([
      activeMailboxes('sent_count', 'With sends'),
      activeMailboxes('received_count', 'With deliveries'),
      activeMailboxes('read_count', 'With read events'),
    ]),
  },
  {
    name: 'M365 · Meeting invitation activity',
    title: 'Exchange report · Invitation actions',
    note: 'Exchange counts invitations and actions on them. This includes cancellations, responses and invitations without Teams.',
    query: exchangeMetric([
      total('meetings_interacted', 'invitation_actions', 'Invitation actions'),
      total('meetings_created', 'invitations_sent', 'Invitations sent'),
    ]),
  },
  {
    name: 'M365 · Unread mail pilot',
    note: 'The pilot measures the share of incoming mail still unread in selected mailboxes. The observation state identifies the seven-day checkpoint.',
    columns: ['day', 'unread_share', 'status', 'unread', 'received', 'observed_at'],
    query: {
      table: 'silver.m365_unread_pilot_daily',
      fields: [
        { ...daily, column: 'received_day' },
        { column: 'observed_at', type: 'string', as_name: 'observed_at', label: 'Observed (UTC)' },
        { column: 'observation_state', type: 'string', as_name: 'status', label: 'Observation state' },
        { column: 'received', type: 'int', as_name: 'received', label: 'Incoming in pilot' },
        { column: 'unread', type: 'int', as_name: 'unread', label: 'Unread' },
        { as_name: 'unread_share', type: 'float', label: 'Unread share', divide: ['unread', 'received'], percent: true },
      ],
      order_by: descending, limit: 30,
    },
  },
  {
    name: 'M365 · Received mail comparison',
    note: 'Graph counts distinct mailbox items by receipt date. It excludes drafts and items in Sent Items and Outbox.',
    query: mailboxMetric([
      count('exchange_received', 'exchange', 'Exchange deliveries'),
      count('mailbox_received', 'graph', 'Mailbox items received'),
      count('received_delta', 'delta', 'Difference'),
    ], 3),
  },
  {
    name: 'M365 · Sent mail comparison',
    note: 'Graph counts distinct items present in Sent Items by send date. Delegated sends can be saved in another mailbox.',
    query: mailboxMetric([
      count('exchange_sent', 'exchange', 'Exchange sends'),
      count('sent_items', 'graph', 'Items in Sent Items'),
      count('sent_delta', 'delta', 'Difference'),
    ], 3),
  },
  {
    name: 'M365 · Reading signals',
    title: 'Exchange report and Outlook pilot export',
    note: 'Read events come from Exchange. View events and verified unique opens come from the Outlook pilot export. Graph supplies the read flag for incoming mail.',
    query: {
      ...mailboxMetric([
        count('read_events', 'read_events', 'Exchange read events'),
        count('unique_opened', 'unique_opened', 'Unique messages opened'),
        count('view_events', 'view_events', 'Outlook view events'),
        count('flag_events', 'flag_events', 'Outlook mark-as-read events'),
        count('marked_read', 'marked_read', 'Incoming marked read'),
        { column: 'observed_at', as_name: 'observed_utc', label: 'Observed (UTC)', type: 'string' },
      ], 2),
      order_by: { field: 'view_events', direction: 'desc' },
    },
  },
  {
    name: 'M365 · Mail from known robots',
    note: 'Graph matches the From address to configured robot accounts and reads the current flag on those messages.',
    query: {
      ...mailboxMetric([
        count('robot_received', 'received', 'Received from robots'),
        count('robot_marked_read', 'marked_read', 'Marked read'),
        count('robot_unread', 'unread', 'Unread'),
      ]),
      order_by: { field: 'received', direction: 'desc' },
    },
  },
  {
    name: 'M365 · Verified automated marks',
    title: 'Controlled test · Automated marks as read',
    note: 'Counts come from controlled test actions and the resulting read flags.',
    query: {
      ...mailboxMetric([
        { column: 'mechanism', as_name: 'mechanism', label: 'Mechanism', type: 'string' },
        count('marked_read', 'marked_read', 'Confirmed automated marks'),
      ]),
      table: 'silver.m365_automated_marks_pilot',
    },
  },
  {
    name: 'M365 · Calendar mail by type',
    note: 'Graph classifies mailbox items by meeting message type. Invitations include updates. Replies include accept, tentative accept, and decline.',
    query: {
      ...mailboxMetric([
        count('invitations_received', 'invitations_received', 'Invites in'),
        count('invitations_sent', 'invitations_sent', 'Invites out'),
        count('responses_received', 'responses_received', 'RSVPs in'),
        count('responses_sent', 'responses_sent', 'RSVPs out'),
        count('cancellations_received', 'cancellations_received', 'Cancels in'),
        count('cancellations_sent', 'cancellations_sent', 'Cancels out'),
      ]),
      filters: [{ column: 'calendar_mail_items', type: 'int', op: 'gt', value: 0 }],
    },
  },
  {
    name: 'M365 · Manual opens in the controlled test',
    title: 'Controlled test · Unique opens',
    note: 'The test counts recorded Outlook opens and distinct Graph message IDs. These rows cover only the tested actions.',
    query: {
      ...mailboxMetric([
        count('manual_opens', 'manual_opens', 'Recorded opens'),
        count('unique_opened', 'unique_opened', 'Unique messages opened'),
      ], 2),
      table: 'silver.m365_controlled_opens_pilot',
    },
  },
  {
    name: 'M365 · Robot and manual RSVP replies',
    title: 'Controlled test · Robot and human replies',
    note: 'Verified replies from the configured room robot and from Outlook actions in the test. Each responder contributes one reply per meeting and day.',
    query: {
      table: 'silver.m365_rsvp_pilot_current',
      fields: [
        { column: 'actor', as_name: 'actor', label: 'Responded via', type: 'string' },
        count('accepted', 'accepted', 'Accepted'),
        count('declined', 'declined', 'Declined'),
        { ...daily, column: 'day' },
        count('tentative', 'tentative', 'Tentative'),
        count('replies', 'replies', 'Replies'),
        count('unique_responders', 'responders', 'Distinct responders'),
      ],
      order_by: descending,
      limit: 50,
    },
  },
];

const dailyRsvp = {
  name: 'M365 · Daily RSVP and coverage',
  note: 'One reply per attendee and meeting on the day the organizer received it. A dash means no mailbox completed collection.',
  query: {
    table: 'silver.m365__calendar_rsvp_daily',
    fields: [
      { ...daily, column: 'day' },
      { column: 'coverage_status', as_name: 'coverage', label: 'Coverage', type: 'string' },
      count('checked_mailboxes', 'checked', 'Mailboxes checked'),
      count('expected_mailboxes', 'expected', 'Mailboxes configured'),
      { column: 'insight_source_id', as_name: 'source', label: 'M365 connection', type: 'string' },
      { column: 'actor', as_name: 'actor', label: 'Sender type', type: 'string' },
      count('accepted', 'accepted', 'Accepted'),
      count('declined', 'declined', 'Declined'),
      count('tentative', 'tentative', 'Tentative'),
      count('replies', 'replies', 'Replies'),
      count('unique_responders', 'responders', 'Distinct responders'),
      count('denied_mailboxes', 'denied', 'Mailboxes denied'),
      count('unlinked_replies', 'unlinked', 'Replies without a verified link'),
      { column: 'last_success_at', as_name: 'last_success', label: 'Last successful collection (UTC)', type: 'string' },
    ],
    order_by: descending,
    limit: 50,
  },
};

function dashboardItems([email, mailboxes, meetings, unread, receivedComparison, sentComparison, reading, robots, automation, calendarMail, manualOpens, rsvpPilot, rsvpDaily]) {
  return [
    { heading: 'Reading · Reported events and unique opens' },
    { text: 'Exchange counts read events. The Outlook test counts each opened message once by its verified ID. Test counts cover recorded actions only. A dash in the export means no verified value. A complete export with no view events gives zero unique opens.' },
    reading,
    manualOpens,
    { heading: 'Meetings · Invitation actions and reply decisions' },
    { text: 'Exchange counts invitation actions across the report. The controlled test shows decisions for test invitations only, by the UTC day the reply arrived. Robot replies are automatic. Manual Outlook replies were recorded in the test.' },
    meetings,
    rsvpPilot,
    ...(rsvpDaily ? [
      { heading: 'Daily collection · Invitation replies and coverage' },
      { text: 'The daily collector groups received replies by sender type and counts mailboxes it checked in full. Open the table for the reply counts. When no mailbox was checked in full, reply counts are unavailable.' },
      rsvpDaily,
    ] : []),
    { heading: 'Mail volume · Exchange sends and deliveries vs Graph mailbox items' },
    { text: 'Exchange reports sends and deliveries. Graph counts distinct items still available in the mailbox or Sent Items. The difference is Graph minus Exchange for the same mailbox and UTC day.' },
    receivedComparison,
    sentComparison,
    { heading: 'Calendar mail · Invitations, replies and cancellations' },
    calendarMail,
    { heading: 'Reading · Automated changes to the read flag' },
    automation,
    { heading: 'Mail from known robots' },
    { text: 'These messages came from configured robot addresses. Read status describes those messages. To identify who set the flag, a separate activity signal is needed.' },
    robots,
    { heading: 'Available · Exchange reports' },
    { text: 'The current connector supplies daily email activity. Email totals include meeting mail, and marking mail as read can count as a read event.' },
    email,
    mailboxes,
    { heading: 'Measured in the pilot · Mailbox status' },
    { text: 'This table shows the unread share of incoming mail still available in the selected mailboxes at the time of the snapshot. Preliminary rows precede the seven-day checkpoint.' },
    unread,
    { heading: 'Requires more data' },
    { text: 'Mailbox type lets us report personal and shared mailbox activity separately.' },
    { text: 'Calendar events add scheduled meeting time and RSVP status. For Teams meetings with attendance records, these records add who joined and for how long.' },
  ];
}

async function save(request, kind, name, body) {
  const found = await request('GET', `${api}/${kind}?${new URLSearchParams({ q: name, limit: 50 })}`);
  const matches = found.items.filter((item) => item.name === name);
  if (matches.length > 1) throw new Error(`More than one ${kind} matches ${name}.`);
  if (matches.length === 1) {
    const [{ id }] = matches;
    await request('PUT', `${api}/${kind}/${encodeURIComponent(id)}`, { name, body });
    return id;
  }
  return (await request('POST', `${api}/${kind}`, { name, body })).id;
}

export async function installDashboard(request, { includeDailyRsvp = false } = {}) {
  const metrics = [];
  const widgets = [];
  const selectedCards = includeDailyRsvp ? [...cards, dailyRsvp] : cards;
  for (const { name, title = name, note, query, columns } of selectedCards) {
    const metric = await save(request, 'metrics', name, query);
    const widget = await save(request, 'widgets', name, {
      type: 'table', metric, title, description: note,
      row_numbers: false, columns: columns ?? query.fields.map(({ as_name }) => as_name),
    });
    metrics.push(metric);
    widgets.push({ widget, size: 'large' });
  }
  const title = 'Microsoft 365 · Email and meetings';
  const dashboard = await save(request, 'dashboards', title, { title, items: dashboardItems(widgets) });
  return { dashboard, metrics };
}
