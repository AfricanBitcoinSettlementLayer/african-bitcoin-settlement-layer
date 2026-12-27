// The Rust checker's recorded service answers, replayed by this checker.
// Both must accept the honest record and refuse the same changed ones.

import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { schnorr } from "@noble/curves/secp256k1";

import { hex, unhex } from "../src/bytes.ts";
import { checkPool, type Source } from "../src/replay.ts";

const fixtures = new URL("../../../apps/abslctl/tests/fixtures/", import.meta.url);

function recorded(name: string, change?: (responses: Record<string, [number, any]>) => void) {
  const fixture = JSON.parse(readFileSync(new URL(name, fixtures), "utf8"));
  if (change) change(fixture.responses);
  // The stage one recording keeps only the throwaway test secret.
  fixture.sequencer_key ??= hex(schnorr.getPublicKey(unhex(fixture.test_only_sequencer_secret_hex)));
  const source: Source = {
    async get(path) {
      const answer = fixture.responses[path];
      return answer ? { status: answer[0], body: answer[1] } : { status: 404, body: null };
    },
  };
  return { fixture, source };
}

for (const name of ["stage_one_refund_record.json", "stage_two_refund_record.json"]) {
  test(`${name}: the honest record passes`, async () => {
    const { fixture, source } = recorded(name);
    const report = await checkPool(source, fixture.pool_id, fixture.sequencer_key);
    for (const line of report.checked) console.log(`    ok ${line}`);
    assert.ok(report.checked.some((line) => line.startsWith("blocks:")));
  });

  test(`${name}: another sequencer key is refused`, async () => {
    const { fixture, source } = recorded(name);
    await assert.rejects(checkPool(source, fixture.pool_id, "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"));
  });

  test(`${name}: a dropped event is refused`, async () => {
    const { fixture, source } = recorded(name, (responses) => {
      const key = Object.keys(responses).find((path) => path.endsWith("/events"))!;
      responses[key]![1].events.splice(0, 1);
    });
    await assert.rejects(checkPool(source, fixture.pool_id, fixture.sequencer_key));
  });

  test(`${name}: a changed byte in a block is refused`, async () => {
    const { fixture, source } = recorded(name, (responses) => {
      const key = Object.keys(responses).find((path) => path.endsWith("/blocks/1"))!;
      const text: string = responses[key]![1].block_hex;
      const at = text.length - 200;
      responses[key]![1].block_hex = text.slice(0, at) + (text[at] === "0" ? "1" : "0") + text.slice(at + 1);
    });
    await assert.rejects(checkPool(source, fixture.pool_id, fixture.sequencer_key));
  });
}

test("stage_three_judging_record.json: a saved pool with its judging log passes", async () => {
  const { fixture, source } = recorded("stage_three_judging_record.json");
  const report = await checkPool(source, fixture.pool_id, fixture.sequencer_key);
  for (const line of report.checked) console.log(`    ok ${line}`);
  assert.ok(report.checked.some((line) => line.startsWith("judging log:")));
});

for (const [what, change] of [
  ["taken out", (entries: any[]) => entries.splice(3, 1)],
  ["changed", (entries: any[]) => {
    const text: string = entries[2].entry_hex;
    const at = text.length - 10;
    entries[2].entry_hex = text.slice(0, at) + (text[at] === "0" ? "1" : "0") + text.slice(at + 1);
  }],
] as const) {
  test(`stage_three_judging_record.json: a judging log entry ${what} is refused`, async () => {
    const { fixture, source } = recorded("stage_three_judging_record.json", (responses) => {
      const key = Object.keys(responses).find((path) => path.endsWith("/judging/log?from=1"))!;
      change(responses[key]![1].entries);
    });
    await assert.rejects(checkPool(source, fixture.pool_id, fixture.sequencer_key));
  });
}
