import Fastify from "fastify";
import swagger from "@fastify/swagger";

const app = Fastify();
await app.register(swagger, { openapi: { openapi: "3.0.3", info: { title: "Notes", version: "1.0.0" } } });
app.addSchema({
  $id: "Note",
  type: "object",
  required: ["id", "title"],
  properties: {
    id: { type: "integer" },
    title: { type: "string" },
    priority: { type: "string", enum: ["low", "high"] },
    createdAt: { type: "string", format: "date-time" },
    parent: { type: "integer", nullable: true },
    meta: { type: "object", additionalProperties: { type: "string" } },
  },
});
const draft = { type: "object", required: ["title"], properties: { title: { type: "string" }, body: { type: "string" } } };
const id = { type: "object", properties: { id: { type: "integer" } } };
app.after(() => {
  app.get("/api/notes", {
    schema: {
      operationId: "listNotes",
      querystring: { type: "object", properties: { q: { type: "string" }, limit: { type: "integer", default: 50 } } },
      response: { 200: { type: "array", items: { $ref: "Note#" } } },
    },
  }, () => []);
  app.post("/api/notes", { schema: { body: draft, response: { 201: { $ref: "Note#" } } } }, () => ({}));
  app.get("/api/notes/:id", { schema: { params: id, response: { 200: { $ref: "Note#" } } } }, () => ({}));
  app.delete("/api/notes/:id", { schema: { params: id, response: { 204: { type: "null" } } } }, () => null);
});
await app.ready();
console.log(JSON.stringify(app.swagger(), null, 2));
