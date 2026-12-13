import { relative } from 'node:path';
import { createVitest } from 'vitest/node';
import durations from '../src/testing/shardDurations.json' with { type: 'json' };
import { serialFiles, shardCount } from '../src/testing/shardSequencer.ts';

const ctx = await createVitest({ related: process.env.SOURCES.split('\n'), watch: false, run: true });

try {
  const specs = await ctx.getRelevantTestSpecifications();
  const file = (spec) => relative(ctx.config.root, spec.moduleId);
  console.log(shardCount(specs.map(file), durations, Number(process.env.BUDGET), Number(process.env.MAX), serialFiles(specs, ctx.config.root)));
} finally {
  await ctx.close();
}
