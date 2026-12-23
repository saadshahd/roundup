import { readFileSync } from 'node:fs';
import { open, stat, unlink } from 'node:fs/promises';
import * as vendor from '@anthropic-ai/claude-agent-sdk';
import { createInterface } from 'node:readline';
import {
  getSessionInfo,
  getSessionMessages,
  listSessions,
  query,
} from '@anthropic-ai/claude-agent-sdk';

const sdk = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')).dependencies[
  '@anthropic-ai/claude-agent-sdk'
];

const brief = (row) => ({
  sessionId: row.sessionId,
  summary: row.summary,
  customTitle: row.customTitle,
  lastModified: row.lastModified,
  cwd: row.cwd,
});

async function list(request) {
  const include = new Set(request.include ?? []);

  const recent = (rows) =>
    rows.filter((row) => row.lastModified >= (request.since ?? 0) || include.has(row.sessionId)).map(brief);

  const scoped = new Map();

  for (const dir of request.dirs) {
    const rows = await listSessions({ dir, includeWorktrees: true });

    for (const row of recent(rows)) scoped.set(row.sessionId, row);
  }

  const everywhere = recent(await listSessions({}));

  return {
    sdk,
    scoped: [...scoped.values()],
    others: everywhere.filter((row) => !scoped.has(row.sessionId)),
  };
}

async function read(request) {
  const info = await getSessionInfo(request.sessionId);

  if (!info) return { sdk, found: false };

  const messages = await getSessionMessages(request.sessionId, { limit: 1 });

  return { sdk, found: true, info: brief(info), messages: messages.length };
}

const revision = (metadata) =>
  [metadata.dev, metadata.ino, metadata.size, metadata.mtimeNs, metadata.ctimeNs].join(':');

function storageCapability(name) {
  const capability = vendor[name];

  if (capability === undefined) {
    throw new Error('SDK raw storage extension unavailable; reinstall the pinned sidecar with pnpm install');
  }

  return capability;
}

async function snapshot(request) {
  const resolve = storageCapability('roundupResolveSession');
  const path = await resolve(request.sessionId);
  const handle = await open(path, 'r');

  try {
    const before = await handle.stat({ bigint: true });
    const current = revision(before);

    if (request.revision !== undefined && request.revision !== current) {
      throw new Error('Saved source changed; Refresh and confirm again');
    }

    if (!before.isFile() || before.size > 512n * 1024n * 1024n) {
      throw new Error('Saved source is not a file or exceeds 512 MiB; select a smaller conversation');
    }

    const bytes = Buffer.alloc(Number(before.size));
    let offset = 0;

    while (offset < bytes.length) {
      const { bytesRead } = await handle.read(bytes, offset, bytes.length - offset, offset);

      if (!bytesRead) throw new Error('Saved source truncated; Refresh and confirm again');
      offset += bytesRead;
    }

    const afterPath = await resolve(request.sessionId);
    const after = await stat(afterPath, { bigint: true });

    if (path !== afterPath || current !== revision(after) || current !== revision(await handle.stat({ bigint: true }))) {
      throw new Error('Saved source changed while reading; Refresh and confirm again');
    }

    return { sdk, path, revision: current, records: bytes.subarray(0, bytes.lastIndexOf(10) + 1).toString('base64') };
  } finally {
    await handle.close();
  }
}

async function resolve(request) {
  const lookup = storageCapability('roundupResolveSession');

  try {
    return { sdk, path: await lookup(request.sessionId) };
  } catch (error) {
    if (request.missingOk && /^Saved conversation .* not found/.test(error.message)) return { sdk };

    throw error;
  }
}

async function destination(request) {
  const create = storageCapability('roundupCreateDestination');
  const path = await create(request.sessionId, request.dir, request.source);

  const current = revision(await stat(path, { bigint: true }));

  if (request.prepare) await unlink(path);

  return { sdk, path, revision: current };
}

async function bucket(request) {
  return { sdk, path: storageCapability('roundupBucket')(request.dir) };
}

async function release(request) {
  const releaseCopy = storageCapability('roundupReleaseCopy');

  return { sdk, released: await releaseCopy(request.sessionId, request.dir) };
}

async function commands(request) {
  const idle = (async function* () {
    await new Promise(() => {});
  })();

  const options = { cwd: request.cwd, settings: request.settings };

  if (request.claude) options.pathToClaudeCodeExecutable = request.claude;

  const session = query({ prompt: idle, options });

  try {
    const terminal = new Set((await session.initializationResult()).terminal_slash_commands ?? []);

    const rows = (await session.supportedCommands()).filter((row) => !terminal.has(row.name));

    return {
      sdk,
      commands: rows.map((row) => ({
        name: row.name,
        description: row.description,
        argumentHint: row.argumentHint,
        aliases: row.aliases ?? [],
        builtin: row.builtin === true,
      })),
    };
  } finally {
    session.close();
  }
}

const ops = { bucket, commands, list, read, snapshot, destination, release, resolve };

for await (const line of createInterface({ input: process.stdin })) {
  if (!line.trim()) continue;

  let answer;

  try {
    const request = JSON.parse(line);

    if (!ops[request.op]) throw new Error(`unknown op ${request.op}`);

    answer = await ops[request.op](request);
  } catch (error) {
    answer = { sdk, error: `SDK storage unavailable: ${String(error?.message ?? error)}; check vendor storage access and Refresh` };
  }

  process.stdout.write(`${JSON.stringify(answer)}\n`);
}
