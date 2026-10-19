import { parseArgs } from "node:util";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import {
  controlNativeJourneyV1,
  type NativeJourneyControlOptionsV1,
  type NativeJourneyControlStatusV1,
} from "./checkpoint.js";

interface LocalControlRefusalV1 {
  version: 1;
  evidence: "local-checkpoint-only";
  ready_to_mine: false;
  error: "invalid_arguments" | "local_journey_control_refused";
}
export interface NativeJourneyControlCommandResultV1 {
  exitCode: 0 | 1 | 2;
  output: NativeJourneyControlStatusV1 | LocalControlRefusalV1;
}

function parseControlArguments(argv: ReadonlyArray<string>): NativeJourneyControlOptionsV1 {
  const { values, positionals, tokens } = parseArgs({
    args: Array.from(argv),
    options: {
      directory: { type: "string" },
      binding: { type: "string" },
      kind: { type: "string" },
    },
    strict: true,
    allowPositionals: true,
    tokens: true,
  });
  const flags = tokens.filter((token) => token.kind === "option");
  if (
    positionals.length !== 1 || flags.length !== 3 ||
    new Set(flags.map((token) => token.name)).size !== 3 ||
    tokens.some((token) => token.kind === "option-terminator")
  ) throw new Error("Invalid local control arguments");
  const action = positionals[0], kind = values.kind;
  if (
    (action !== "status" && action !== "pause" && action !== "resume") ||
    (kind !== "direct" && kind !== "paid-tip" && kind !== "pda-paid-tip" && kind !== "aggregate") ||
    typeof values.directory !== "string" || typeof values.binding !== "string"
  ) throw new Error("Invalid local control arguments");
  return { action, kind, directory: values.directory, binding: values.binding };
}

/** One finite filesystem control; never loads a key, transport or miner. */
export async function runNativeJourneyControlCommandV1(
  argv: ReadonlyArray<string>,
): Promise<NativeJourneyControlCommandResultV1> {
  let options: NativeJourneyControlOptionsV1;
  try {
    options = parseControlArguments(argv);
  } catch {
    // Parser diagnostics can echo caller-supplied paths or arguments.
    return { exitCode: 2, output: {
      version: 1, evidence: "local-checkpoint-only", ready_to_mine: false,
      error: "invalid_arguments",
    } };
  }
  try {
    return { exitCode: 0, output: await controlNativeJourneyV1(options) };
  } catch {
    // Filesystem/journal errors may contain paths, binding or retained content.
    return { exitCode: 1, output: {
      version: 1, evidence: "local-checkpoint-only", ready_to_mine: false,
      error: "local_journey_control_refused",
    } };
  }
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const result = await runNativeJourneyControlCommandV1(process.argv.slice(2));
  process.stdout.write(JSON.stringify(result.output) + "\n");
  process.exitCode = result.exitCode;
}
