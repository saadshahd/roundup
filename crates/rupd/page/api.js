const SLOW_MS = 5000;

const START_MS = 30000;

const SIGNED_OUT = "On your Mac, open roundup › Settings › Phone, choose Add a phone, then scan the new code.";

function action(path, body) {
  if (path === "/api/key") return `${body.name} didn't reach the Agent`;

  return (
    {
      "/api/write": "Typing didn't reach the Agent",
      "/api/open": "The Terminal didn't open",
      "/api/close": "The Terminal didn't close",
      "/api/start": "The Agent didn't start",
      "/api/done": "Mark done didn't go through",
      "/api/undo": "Undo didn't go through",
      "/api/list": "The list didn't refresh",
    }[path] ?? "That didn't go through"
  );
}

export function createApi({ fetch, model, show, hide, signedOut, sent }) {
  async function call(path, body) {
    const abort = new AbortController();
    const limit = path === "/api/start" ? START_MS : SLOW_MS;
    const timer = setTimeout(() => abort.abort(), limit);

    try {
      const response = await fetch(path, {
        method: body === undefined ? "GET" : "POST",
        credentials: "same-origin",
        headers: body === undefined ? {} : { "content-type": "application/json" },
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: abort.signal,
      });

      if (!response.ok) throw Object.assign(new Error(`${path} failed with ${response.status}`), { status: response.status, because: "the Mac answered with an error" });

      hide();

      return response.status === 204 ? null : response.json();
    } catch (error) {
      if (abort.signal.aborted) throw Object.assign(new Error(`${path} took over ${limit / 1000} s`), { action: action(path, body), because: `the Mac took over ${limit / 1000} s to answer` });

      throw Object.assign(error.status ? error : new Error(`${path} failed: ${error.message}`), { action: action(path, body), because: error.because ?? "the Mac didn't answer" });
    } finally {
      clearTimeout(timer);
    }
  }

  function fail(error) {
    if (error.status === 401) {
      model.signedOut();
      signedOut();
    } else {
      console.error(error.message);
      show(`${error.action}: ${error.because}.`);
    }
  }

  return {
    call,
    fail,
    send: (path, body) =>
      call(path, body)
        .then(() => sent(path, body))
        .catch(fail),
  };
}

export { SIGNED_OUT };
