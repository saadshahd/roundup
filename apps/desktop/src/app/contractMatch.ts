import { copy } from "./copy";
import * as v from "valibot";
import { CONTRACT } from "@contracts/contract";
import type { AppSeam } from "./seam";

const daemonContract = v.safeParser(
  v.object({ contract: v.object({ fingerprint: v.string(), methods: v.optional(v.array(v.string())) }) }),
);

type Pong = { pong: boolean; contract?: unknown };

type ReportedContract = { fingerprint: string; methods?: string[] | undefined } | null;

const reportedContract = (pong: Pong): ReportedContract => {
  const parsed = daemonContract(pong);

  return parsed.success ? parsed.output.contract : null;
};

const fnv1a = (parts: string[]): string => {
  const bytes = new TextEncoder().encode(parts.map((part) => `${part}\0`).join(""));
  const hash = bytes.reduce((acc, byte) => ((acc ^ BigInt(byte)) * 0x100000001b3n) & 0xffffffffffffffffn, 0xcbf29ce484222325n);

  return hash.toString(16).padStart(16, "0");
};

export const contractFingerprint = (hashes: Readonly<Record<string, string>>): string =>
  fnv1a(
    Object.entries(hashes)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .flat(),
  );

export const OWN_CONTRACT = {
  fingerprint: contractFingerprint(CONTRACT.methods),
  methods: Object.keys(CONTRACT.methods).sort(),
};

const REMEDY = copy.quitAndRunJustAppAgainToRebuild;

const contractNotice = (reported: ReportedContract): string | null => {
  if (!reported) return copy.theDaemonIsOlderThanTheApp(REMEDY);

  const { fingerprint, methods } = reported;

  if (fingerprint === OWN_CONTRACT.fingerprint) return null;

  if (!methods) return copy.theAppAndTheDaemonDiffer(REMEDY);

  const theirs = new Set(methods);
  const ours = new Set(OWN_CONTRACT.methods);
  const appHasMore = OWN_CONTRACT.methods.some((name) => !theirs.has(name));
  const daemonHasMore = methods.some((name) => !ours.has(name));

  if (appHasMore && !daemonHasMore) return copy.theDaemonIsOlderThanTheApp(REMEDY);

  if (daemonHasMore && !appHasMore) return copy.theDaemonIsNewerThanTheApp(REMEDY);

  return copy.theAppAndTheDaemonDiffer(REMEDY);
};

export const checkContract = async (app: AppSeam): Promise<string | null> => {
  try {
    const pong = await app.rpc("daemon.ping", null);

    const reported = reportedContract(pong);

    if (!reported || reported.fingerprint === OWN_CONTRACT.fingerprint) return contractNotice(reported);

    if (!reported.methods) {
      try {
        reported.methods = v.parse(v.array(v.string()), await app.rpc("daemon.methods", null));
      } catch {
        return contractNotice(reported);
      }
    }

    return contractNotice(reported);
  } catch {
    return null;
  }
};

export const methodNotFoundMessage = (method: string): string =>
  copy.theAppAndTheDaemonDiffer2(method, REMEDY);
