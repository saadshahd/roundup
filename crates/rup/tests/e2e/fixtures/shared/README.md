# Shared aimock fixtures

Every real-Claude test on aimock (`crates/rup/tests/e2e/aimock.rs`, `apps/desktop/src/testing/realModel.ts`) loads these after its own fixture, so a one-shot call of roundup's own that the test does not script is answered, never a 503. Each answers with a `StructuredOutput` call the call's schema accepts; a test's own fixture for the same call wins because aimock takes the first match.

## Requests the pinned Claude 2.1.300 sends outside the scripted turn

| Kind | Fixture | Fires only when |
|---|---|---|
| Stop judge (`stop_judge.rs`) | `stop_judge.json` | a Stop's last message the rules cannot read as asking or not |
| Placement (`placement.rs`) | `placement.json` | an Ask is placed into Workstreams |
| Note (`note.rs`) | `note.json` | a Door restarts and a Note is written from its conversation |
| `[structured-output-enforce]` retry | none | a one-shot's turn ends without its `StructuredOutput` call, which happens when the first request got no answer; it carries the same system prompt as the one-shot it retries |

A test passes until its timing reaches one of these, which is why a miss shows only sometimes. A miss fails on the first try and names the request (`Model::assert_matched`, `assertMatched`).

Off: title and summary side requests, telemetry, update and marketplace traffic (`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, `DISABLE_AUTOUPDATER`, `CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL`) and request retries (`CLAUDE_CODE_MAX_RETRIES=0`).
