import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { test } from "node:test";
import { rt_http_exchange } from "../src/rt.js";

async function serve(t, handle) {
  const server = createServer(handle);
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => {
    const closed = once(server, "close");
    server.close();
    server.closeAllConnections();
    return closed;
  });
  return `http://127.0.0.1:${server.address().port}`;
}

test("an exchange returns the status, headers and all bytes from that request", async (t) => {
  const url = await serve(t, async (req, res) => {
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    res.writeHead(req.method === "POST" ? 201 : 404, { "X-Reply": req.headers["x-id"] });
    res.end(Buffer.concat([Buffer.concat(chunks), Buffer.from([0xff])]));
  });
  const [created, missing] = await Promise.all([
    rt_http_exchange("POST", url, "note ✓", [["X-Id", "one"]], 5000),
    rt_http_exchange("GET", url, "", [["X-Id", "two"]], 5000),
  ]);
  for (const [reply, status, body, id] of [
    [created, 201, "note ✓\udcff", "one"], [missing, 404, "\udcff", "two"],
  ]) {
    assert.equal(reply[0], status);
    assert.equal(reply[1], body);
    assert.equal(new Map(reply[2]).get("x-reply"), id);
    assert.equal(reply[3], "");
  }
});

test("no partial response escapes on timeout, disconnect, or an unsupported URL", async (t) => {
  const url = await serve(t, (req, res) => {
    res.write("partial");
    if (req.url === "/disconnect") res.socket.destroy();
  });
  for (const [target, timeout] of [[url, 40], [url + "/disconnect", 5000], ["file:///ignored", 5000]]) {
    const reply = await rt_http_exchange("GET", target, "", [], timeout);
    assert.deepEqual(reply.slice(0, 3), [0, "", []]);
    assert.ok(reply[3]);
  }
});
