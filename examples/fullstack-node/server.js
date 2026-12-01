// The notes API and the built web app.
import { randomBytes } from "node:crypto";
import cookieParser from "cookie-parser";
import { doubleCsrf } from "csrf-csrf";
import express from "express";
import { page } from "./dist-server/main.mjs";
import openapi from "./openapi.json" with { type: "json" };

const app = express();
const secret = process.env.SECRET_KEY ?? randomBytes(32).toString("hex");
const { doubleCsrfProtection, generateCsrfToken } = doubleCsrf({
  getSecret: () => secret,
  getSessionIdentifier: (req) => req.cookies.visitor,
  getCsrfTokenFromRequest: (req) => req.get("X-CSRF-Token"),
  cookieName: "csrf",
  // The page reads the cookie. Set `secure` where the site is served over https.
  cookieOptions: { httpOnly: false, sameSite: "lax", secure: false, path: "/" },
});

app.use(cookieParser());
app.use((req, res, next) => {
  if (req.cookies.visitor === undefined) {
    req.cookies.visitor = randomBytes(16).toString("hex");
    res.cookie("visitor", req.cookies.visitor, { httpOnly: true, sameSite: "lax" });
  }
  if (req.method === "GET") generateCsrfToken(req, res);
  next();
});
app.use(doubleCsrfProtection);
app.use(express.json());

const notes = new Map([
  [1, { id: 1, title: "Shopping", body: "Bread, tea, oranges" }],
  [2, { id: 2, title: "Ideas", body: "A language for the browser" }],
]);
let last = 2;

/** The note that was sent, or null once the request is answered. */
function draft(req, res) {
  const { title, body } = req.body ?? {};
  const valid = typeof title === "string" && typeof body === "string" && title.trim() !== "" && title.trim().length <= 60 && body.length <= 10000;
  if (valid) return { title: title.trim(), body: body.trim() };
  res.status(422).json({ message: "not a note" });
  return null;
}

/** The note in the address, or null once the request is answered. */
function found(req, res) {
  const note = notes.get(Number(req.params.id));
  if (note !== undefined) return note;
  res.status(404).json({ message: "no such note" });
  return null;
}

app.get("/openapi.json", (req, res) => res.json(openapi));
app.get("/api/notes", (req, res) => res.json([...notes.values()]));
app.post("/api/notes", (req, res) => {
  const sent = draft(req, res);
  if (sent === null) return;
  const note = { id: ++last, ...sent };
  notes.set(note.id, note);
  res.status(201).json(note);
});
app.get("/api/notes/:id", (req, res) => {
  const note = found(req, res);
  if (note !== null) res.json(note);
});
app.put("/api/notes/:id", (req, res) => {
  const note = found(req, res);
  const sent = note && draft(req, res);
  if (sent) res.json(Object.assign(note, sent));
});
app.delete("/api/notes/:id", (req, res) => {
  const note = found(req, res);
  if (note === null) return;
  notes.delete(note.id);
  res.status(204).end();
});

app.use(express.static("dist", { index: false }));
// The page, rendered here with the data it needs. If that fails, the browser renders it.
app.get(/^(?!\/(api|assets)\/)/, async (req, res) => {
  try {
    const { html, status } = await page(req.originalUrl, `http://127.0.0.1:${port}`);
    res.status(status).type("html").send(html);
  } catch (e) {
    console.error(e);
    res.sendFile("index.html", { root: "dist" });
  }
});

const port = Number(process.env.PORT ?? 8080);
app.listen(port, "127.0.0.1", () => console.log(`http://localhost:${port}`));
