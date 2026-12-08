# Email and meeting metrics

Install the Microsoft 365 dashboard in a local Insight tenant with the native Dashboards API. It shows email totals, active mailboxes, and actions on meeting invitations.

The Exchange tables use `silver.class_collab_email_activity`. The warehouse must contain the selected tenant's Microsoft 365 data before the dashboard can show values. Each Exchange table shows one row per reported UTC day, up to 30 days.

## Compare Exchange and Microsoft Graph

Run `mailbox-comparison.sql` after the Silver email activity table exists. Supply a Graph token with read access to the test mailboxes on standard input. Use the same mailbox addresses as the Exchange report.

```sh
node collect-mailbox-counts.mjs INSIGHT_TENANT_ID FIRST_UTC_DATE LAST_UTC_DATE MAILBOX_ADDRESS
```

Load the output with `INSERT INTO silver.m365_mailbox_daily FORMAT JSONEachRow`. Each row contains an aggregate for one mailbox and one UTC day. Later observations replace earlier ones. The collector does not store subjects, message content, or message IDs.

The receive count uses available mailbox items by receipt date. It excludes drafts and items in Sent Items and Outbox. The send count uses copies in Sent Items by send date. Delegated sends can be saved in another mailbox. The collector counts each Graph item ID once per mailbox and direction.

The comparison matches by tenant, mailbox address and UTC day. The difference is Graph minus Exchange. If the Exchange row is absent, its counts and differences remain empty. A missing Exchange count has no effect on the Graph count.

The Graph marked-read count uses the read flag at the time of collection. Apps and manual marks can set the same flag. Human opens require a separate source of message views.

The collector uses the Graph `meetingMessageType` field to count calendar mail in each direction. Invitations include updates. RSVP messages include accept, tentative accept, and decline. Cancellations have separate counts. An attendee can change their calendar RSVP without sending a reply email.

Pass `--robot MAILBOX_ADDRESS` for each known robot. The collector matches the Graph `from` address and counts received, marked-read and unread items in that subset. The counts stay empty when a run has no configured robot addresses. These counts describe the message sender. The read flag does not identify what set it.

Use `silver.m365_automated_marks_pilot` for controlled tests. Record a count only when a known Graph update or Inbox rule sets the flag and the mailbox confirms it. These rows cover only the tested cases.

## Compare verified RSVP replies

Use the organizer's received RSVP and its associated calendar event to verify the response. Confirm the sender, response type, and event `iCalUId`. Use the configured room mailbox for automatic replies. Use the test action log to verify manual Outlook replies.

Supply one verified record per reply as JSON lines on standard input. Each record contains `organizer`, `ical_uid`, `responder`, `received_at`, `actor`, and `outcome`. The two actors are `Robot` and `Manual Outlook`. Outcomes are `accepted`, `declined`, and `tentative`.

```sh
node aggregate-rsvp-pilot.mjs INSIGHT_TENANT_ID OBSERVATION_TIME
```

Load the output with `INSERT INTO silver.m365_rsvp_pilot FORMAT JSONEachRow`. The collector keeps the latest verified reply per organizer, meeting, responder, and UTC receipt day. It stores counts only. Supply all verified replies for a day when you refresh its counts.

## Compare Outlook opens

Use the OutlookMailActivity dataset from Microsoft Graph Data Connect. Limit the export to approved mailboxes and time ranges. Run `collect-outlook-signals.mjs` with the Insight tenant ID, Graph tenant ID, UTC day, export directory and pairs of the form `USER_ID=MAILBOX_ADDRESS`.

Load the output with `INSERT INTO silver.m365_outlook_signals_daily FORMAT JSONEachRow`. The script checks the exported totals and coverage metadata for each user. It stores counts of `ViewMessage` and `MarkMessageAsRead` records. A successful export with zero view events gives a unique count of zero.

Use `ViewMessage` records with a verified message ID for nonzero unique counts. The export can use `Id` for a signal identifier. Confirm the item identity before you count each message once per person and UTC day of the view.

Normalize the verified export to JSON lines with `signal_type`, `mailbox`, `opened_at`, and `message_id`. Use a stable mailbox item ID. Supply the records on standard input and list only mailboxes with coverage for the full day.

```sh
node aggregate-outlook-opens.mjs INSIGHT_TENANT_ID UTC_DATE EXPORT_COMPLETION_TIME MAILBOX_ADDRESS
```

Load the output with `INSERT INTO silver.m365_outlook_views_daily FORMAT JSONEachRow`. The script outputs positive totals for mailboxes with verified message IDs. The raw signal import establishes zero-view days. Insight shows empty values when it has no verified count.

Use `silver.m365_controlled_opens_pilot` for manual Outlook tests. Count the recorded opens and distinct Graph immutable message IDs for each mailbox and UTC day. Store only the aggregate counts and the observation time. The dashboard shows this test coverage next to the daily Outlook export counts.

## Install the unread pilot and dashboard

Create the pilot table with `unread-pilot.sql` on a standalone warehouse. Load one aggregate per tenant and UTC receipt day with its observation time, state, and two counts. Use `Seven-day checkpoint` for a complete measurement in the 24-hour window that starts seven days after the receipt day ends. Use `Preliminary` before the window and `Late` after it. Preserve an existing checkpoint when loading new observations.

Call `installDashboard(request)` from `install-dashboard.mjs` with an authenticated Insight administrator's request function. The function accepts a method, path, and optional JSON body. It returns parsed JSON for reads and creates. Save the returned dashboard ID to open `/dashboards/<id>`. A second install replaces definitions with the same names in the tenant.

Compare the values with the Silver rows for the same tenant and date. To verify active mailboxes, count distinct `person_key` values with a positive counter. Verify the unread percentage with `unread / received`. A zero denominator gives an empty value.
