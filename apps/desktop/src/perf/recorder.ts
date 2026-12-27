import type { KeystrokeSample } from "@contracts/terminal/KeystrokeSample";
import { calibrate } from "./calibration";
import type { Exchange } from "./calibration";
import type { ProjectCalls } from "../app/seam";
import type { CatchUpParams } from "@contracts/terminal/CatchUpParams";
import type { WriteParams } from "@contracts/terminal/WriteParams";
import { fromBase64 } from "../terminal/base64";
import { createXtermEmulators } from "../terminal/emulator";
import { createViewEmulators } from "../terminal/viewPainters";
import type { EchoProbe, EmulatorFactory, RendererAddon } from "../terminal/emulator";
import { isOneEngineEnabled } from "../terminal/lazyEmulator";
import { createKeystrokeProbe } from "./keystrokes";
import { SWITCH_PROBE } from "./switch";
import type { createSwitchLines } from "./switch_line";

export const createRecorder = (now: () => number, run: string, target: () => string | null, renderer?: () => RendererAddon, gpu?: (probe: EchoProbe) => EmulatorFactory) => {
  const viewing = isOneEngineEnabled();
  const probe = createKeystrokeProbe(now, "a", target, run, viewing);
  const mark: ReturnType<typeof createSwitchLines>["mark"] = (part, id) => window[SWITCH_PROBE]?.mark(part, id);
  let webgl: boolean | null = null;
  let drawn = false;

  const echo: EchoProbe = {
    input: probe.input,
    frame: probe.frame,
    encoding: probe.encoding,
    encoded: probe.encoded,
    arrived: probe.arrived,
    written: (bytes, id) => {
      if (bytes.length > 0) mark("parsed", id);

      probe.written(bytes, id);
    },
    rendered: (id) => {
      drawn = true;
      mark("drawn", id);
      probe.rendered(id);
    },
    renderer: used => { webgl = used; },
  };

  const createEmulator = gpu ? gpu(echo) : (viewing ? createViewEmulators : createXtermEmulators)(echo, renderer);

  const traced = <T extends Pick<ProjectCalls, "rpc" | "selectOutput">>(calls: T): T => ({
    ...calls,
    selectOutput: (id, listener, view) => {
      mark("asked", id);

      return calls.selectOutput(id, (message) => {
        mark("received", id);
        listener(message);
      }, view);
    },
    rpc: (method, params) => {
      if (method === "terminal.snapshot" || method === "terminal.catchUp") {
        // SAFETY: both requests name their Terminal by id; TS cannot narrow the generic method and params together.
        const { id } = params as Pick<CatchUpParams, "id">;

        mark("asked", id);

        return calls.rpc(method, params).then((reply) => {
          if (gpu && reply !== null && "kind" in reply && reply.kind === "contiguous" && reply.data === "") mark("whole", id);

          return reply;
        }).finally(() => mark("received", id));
      }

      if (method !== "terminal.write") return calls.rpc(method, params);
      // SAFETY: the generated RPC contract ties params to method; TS cannot narrow that generic pair together.
      const { id, data } = params as WriteParams;
      const bytes = [...fromBase64(data)];

      probe.dispatched(id, bytes);

      return calls.rpc(method, params).finally(() => probe.replied(id, bytes));
    },
  });

  const report = (samples: KeystrokeSample[], exchanges: Exchange[], resolution: number, skip: number) => {
    const calibration = calibrate(exchanges, resolution);

    if ("error" in calibration) return calibration;

    probe.daemon(samples, calibration);

    return { ...probe.summary(skip), hops: probe.hops(skip), first_drop: probe.firstDrop(), calibration, hop_uncertainty_ms: calibration.uncertainty_ms };
  };

  const painter = (): "webgl" | "dom" | "gpu" => {
    if (!gpu) return webgl ? "webgl" : "dom";

    if (!webgl) throw new Error("the GPU Terminal has no native surface: its attach failed or did not finish");

    if (!drawn) throw new Error("the GPU Terminal presented no frame: its window is covered or its surface is hidden");

    return "gpu";
  };

  return { probe, createEmulator, traced, report, painter };
};
