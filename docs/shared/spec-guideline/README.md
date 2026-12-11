# Spec Guideline

This guideline gives two checks for a spec: a PRD, DESIGN, ADR, FEATURE, or SPEC document. Do the checks when you write a new spec. Do them again when you change the behavior that a spec describes.

The checks are not a template. Apply them to the core logic of the spec: the lifecycle, the algorithm, the API contract, the data flow. Skip the parts that have no logic, for example product goals or a glossary.

## Check 1: Find what the spec does not say

Examine the spec for three kinds of problems. Write the result in a section with the title "Assumptions, contradictions, and failure modes".

### Implicit assumptions

An implicit assumption is a fact that the design needs but the spec does not state. Ask these questions:

- Order: can events or records arrive in a different order?
- Uniqueness: what is the key? Can two records have the same key?
- Tenancy: which tenant owns each record? What does one tenant see of another?
- Time: which clock and which time zone? What happens at a day or month boundary?
- Size: how many records, requests, or bytes? What happens above the limit?
- Concurrency: can two writers change the same record at the same time?
- Retries: is each step idempotent? What happens when a step runs two times?
- Callers: who calls this? How does the system identify and authorize the caller?
- Upgrade: what data exists before this change? Does the old data still work?
- External systems: what does the system do with rate limits, partial pages, and changed fields?

### Logical contradictions

A contradiction is two statements that cannot both be true. Look for these:

- The text says one thing and a table or a diagram says a different thing.
- A default value breaks a requirement, for example "optional" and "MUST be set".
- Two sections give different limits, names, or owners for the same thing.
- The spec disagrees with the current code or with another spec. Name the other document.

### Unspecified failure modes

For each external call, each write, and each step of a job, state what happens on:

- a timeout or an error of a dependency;
- a partial success, for example two writes of three;
- a duplicate delivery, or a retry after a crash in the middle of the step;
- missing or incorrect configuration;
- empty input, or input from an earlier version.

For each failure, state four things: what the system does, what the user sees, how an operator finds out (log, metric, or alert), and how the system recovers.

Use a table:

| Item | Kind | Decision |
| --- | --- | --- |
| Two admins revoke the same token at the same time | Failure mode | The second revoke returns 404. No error is logged. |
| The token list has no limit on its page size | Assumption | Add a limit of 100 per page. |
| Section 3 says "tokens never expire"; the table in section 5 has an `expires_at` column | Contradiction | Tokens expire. Fix section 3. |

A decision is one of: state the fact in the spec, change the design, or mark the item as out of scope with a reason.

## Check 2: Formalize the core logic

Write the core logic in a formal shape. Prose can hide a gap; a table cannot. Use the shape that fits the logic.

### State transition table

Use this shape for an object with a lifecycle: a token, a sync run, a connector, a job.

| State | Event | Guard | Next state | Side effect |
| --- | --- | --- | --- | --- |
| `active` | revoke | caller owns the token | `revoked` | Write an audit event. |
| `active` | clock passes `expires_at` | — | `expired` | None. |
| `revoked` | revoke | — | `revoked` | Return 404. |
| `expired` | use | — | `expired` | Return 401. |

Rules:

- Each pair of a state and an event has a row, or the spec states that the event is rejected and how.
- Name the terminal states. State when the system deletes an object in a terminal state.

### Error matrix

Use this shape for an operation with inputs and dependencies.

| Condition | Result | Retry | Signal | Effect on data |
| --- | --- | --- | --- | --- |
| Input is not valid | 400, problem details | No | None | None |
| Dependency times out | 503 | Yes, by the caller | Metric `*_errors_total` | None |
| Write succeeds, audit write fails | 200 | No | Error log | Token exists, audit event is missing |

Each row that changes data states what the data looks like after the failure.

### Contract pseudocode

Use this shape for a function, an algorithm, or an API call. Keep it short: 10 to 30 lines.

```text
revoke(caller, token_id):
  requires: caller is authenticated; caller.tenant is set
  if token(token_id) does not exist
     or token.tenant != caller.tenant
     or token.owner != caller.person:
    return NotFound                 # the same answer for all three cases
  if token.state != active:
    return NotFound
  token.state := revoked            # one conditional UPDATE: WHERE id AND owner AND state = active
  ensures: the token does not authenticate a request after the cache TTL
```

State the preconditions (`requires`), the postconditions (`ensures`), and the invariants. Make each `MUST` in the prose agree with the formal part. If they disagree, fix one of them.

## For reviewers

- Do the two checks on a new spec. Do them on the changed sections of an existing spec.
- Report each gap as a question: the assumption, the contradiction, or the failure that the spec does not cover.
- Do not block a spec because it lacks a formal section. Block it when the core logic has a gap that the formal section would show.
