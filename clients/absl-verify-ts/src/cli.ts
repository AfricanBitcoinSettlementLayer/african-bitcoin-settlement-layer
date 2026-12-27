// absl-verify check-pool <service> <pool-id> <sequencer-key>
// absl-verify record <hex>     (decode and verify one signed record)

import { hex, unhex } from "./bytes.ts";
import { decodeJudgingEntry, decodeBlockSignature, decodeDecision, decodeVote } from "./judging.ts";
import * as records from "./records.ts";
import { checkPool, httpSource } from "./replay.ts";

const decoders: [string, (bytes: Uint8Array) => unknown][] = [
  ["ABSL-POOLREG/1", records.decodePoolRegistration],
  ["ABSL-SINTENT/1", records.decodeOrderIntent],
  ["ABSL-POOLBLOCK/1", records.decodePoolBlock],
  ["ABSL-HEAD/1", records.decodeLedgerHead],
  ["ABSL-FAULT/1", records.decodeFault],
  ["ABSL-HANDOVER/1", records.decodeHandover],
  ["ABSL-TAKEOVER/1", records.decodeTakeover],
  ["ABSL-EVIDENCE/1", records.decodeEvidence],
  ["ABSL-STMT-DELAY1", records.decodeStatementDelay],
  ["ABSL-RAILS/1", records.decodeProviderRails],
  ["ABSL-SEAT/1", records.decodeSeat],
  ["ABSL-JVOTE/1", decodeVote],
  ["ABSL-JDECISION/1", decodeDecision],
  ["ABSL-BLOCKSIGN/1", decodeBlockSignature],
  ["ABSL-JLOG/1", decodeJudgingEntry],
];

const show = (value: unknown): unknown =>
  value instanceof Uint8Array ? hex(value) : typeof value === "bigint" ? value.toString()
  : Array.isArray(value) ? value.map(show)
  : value && typeof value === "object" ? Object.fromEntries(Object.entries(value).filter(([k]) => k !== "bytes").map(([k, v]) => [k, show(v)]))
  : value;

async function main(args: string[]): Promise<number> {
  const [command, ...rest] = args;
  if (command === "check-pool" && rest.length === 3) {
    const report = await checkPool(httpSource(rest[0]!), rest[1]!, rest[2]!);
    for (const line of report.checked) console.log(`ok   ${line}`);
    for (const line of report.notChecked) console.log(`not checked: ${line}`);
    return 0;
  }
  if (command === "record" && rest.length === 1) {
    const bytes = unhex(rest[0]!);
    const label = new TextDecoder().decode(bytes.slice(0, 16)).replace(/\0+$/, "");
    const decoder = decoders.find(([name]) => name === label);
    if (!decoder) throw new Error(`unknown record ${JSON.stringify(label)}`);
    console.log(JSON.stringify(show(decoder[1](bytes)), null, 2));
    return 0;
  }
  console.error("usage:\n  absl-verify check-pool <service-url> <pool-id> <sequencer-key>\n  absl-verify record <hex>");
  return 2;
}

main(process.argv.slice(2)).then(
  (code) => process.exit(code),
  (error) => {
    console.error(`FAILED: ${error.message}`);
    process.exit(1);
  },
);
