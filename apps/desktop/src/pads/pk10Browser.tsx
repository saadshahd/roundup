import { render } from "@solidjs/web";
import { runChecks } from "../testing/checks";
import { DeliveryLine } from "./blockSend";
import "../tokens.css";
import "../buttons.css";

const host = document.getElementById("root");

if (!host) throw new Error("Delivery observer host missing");

render(
  () => (
    <>
      <DeliveryLine delivery={{ kind: "sent", to: "Door one" }} />
      <DeliveryLine delivery={{ kind: "nobody" }} />
      <DeliveryLine
        delivery={{
          kind: "failed",
          text: "the Daemon refused the Message",
          retry: () => {},
        }}
      />
    </>
  ),
  host,
);

host.dataset.ready = "true";

Object.assign(window, { __checks: runChecks });
