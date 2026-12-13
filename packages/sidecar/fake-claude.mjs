// A stand-in for the Claude Code process that answers only the SDK's initialize handshake, with the
// commands its working folder defines. It calls no Model and needs no network.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const field = (text, key) => text.match(new RegExp(`^${key}: (.*)$`, 'm'))?.[1] ?? '';

const rows = (dir, file) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    try {
      const path = entry.isDirectory() ? join(dir, entry.name, file) : join(dir, entry.name);
      const text = readFileSync(path, 'utf8');

      return [{
        name: entry.isDirectory() ? entry.name : entry.name.replace(/\.md$/, ''),
        description: field(text, 'description'),
        argumentHint: field(text, 'argument-hint'),
      }];
    } catch {
      return [];
    }
  });

const commands = [
  ...rows(join(process.cwd(), '.claude', 'commands'), ''),
  ...rows(join(process.cwd(), '.claude', 'skills'), 'SKILL.md'),
  { name: 'exit', description: 'Exit the REPL', argumentHint: '', builtin: true },
  { name: 'compact', description: 'Compact the conversation', argumentHint: '[focus]', builtin: true },
];

for await (const line of createInterface({ input: process.stdin })) {
  const message = JSON.parse(line);

  if (message.type === 'control_request' && message.request.subtype === 'initialize') {
    process.stdout.write(`${JSON.stringify({
      type: 'control_response',
      response: {
        subtype: 'success',
        request_id: message.request_id,
        response: { commands, agents: [], models: [], terminal_slash_commands: ['exit'] },
      },
    })}\n`);
  }
}
