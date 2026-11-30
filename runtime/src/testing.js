// @ts-check
// Tests (Fang task P7.7): the externs of `fang.testing`, and what runs the `@test` functions.
//
// The compiler inlines this file after extern.js. Handles are elements, or 0 for the page.

/** The test that is running. @type {{ output: string, failed: boolean } | null} */
let RT_TEST = null;
/** What tests rendered. @type {any[]} */
let RT_TEST_VIEWS = [];
/** Requests that have not been answered. */
let RT_TEST_REQUESTS = 0;

/** Wait until nothing more can happen without time passing. */
async function rt_test_settle() {
  do {
    await new Promise((r) => setTimeout(r, 0));
  } while (RT_TEST_REQUESTS > 0);
}

/** @template T @param {T} value */
async function rt_test_settled(value) {
  await rt_test_settle();
  return value;
}

/** @param {any} root @param {string} selector @returns {any[]} */
function rt_test_query(root, selector) {
  try {
    return [...(root || document).querySelectorAll(selector)];
  } catch {
    return rt_panic(`\`${selector}\` is not a CSS selector`);
  }
}

/** The `fang.testing` struct of an element: its fields read the element. @param {any} el @param {any} td */
function rt_test_element(el, td) {
  const o = Object.create(td.cls.prototype);
  const get = /** @type {Record<string, () => any>} */ ({
    text: () => el.textContent.trim().replace(/\s+/g, " "),
    html: () => el.outerHTML,
    value: () => (el.value === undefined ? "" : String(el.value)),
    checked: () => !!el.checked,
    __handle: () => el,
  });
  for (const [name, prop] of td.fields) Object.defineProperty(o, prop, { get: get[name] });
  return o;
}

/** Start a test: what is written to standard error is kept until it ends. */
function rt_test_begin() {
  if (!RT_TEST) {
    const exchange = RT_EXTERNS.lrt_http_exchange;
    RT_EXTERNS.lrt_http_exchange = (/** @type {any[]} */ ...args) => {
      RT_TEST_REQUESTS++;
      return exchange(...args).finally(() => RT_TEST_REQUESTS--);
    };
    // @ts-ignore
    rt_ewrite = (text) => {
      if (RT_TEST) RT_TEST.output += text;
    };
  }
  RT_TEST = { output: "", failed: false };
  rt_http_mock = null;
}

/** End a test: say how it went, and clear the page. @param {string} name @param {RtTask} task */
async function rt_test_end(name, task) {
  await task.promise;
  await rt_test_settle();
  const test = /** @type {NonNullable<typeof RT_TEST>} */ (RT_TEST);
  const ok = !task.panicked && !test.failed;
  rt_write(`test ${name} ... ${ok ? "ok" : "FAILED"}\n`);
  if (!ok) {
    const lines = test.output.trimEnd().split("\n");
    rt_write(lines.map((l) => "  " + l.replace(/^panic( in task \d+)?: /, "").replace(/^  -->/, "-->")).join("\n") + "\n");
  }
  rt_flush();
  for (const view of RT_TEST_VIEWS) {
    if (view.root.cur) rt_b_dispose(view.root.cur);
    view.el.remove();
  }
  RT_TEST_VIEWS = [];
  if (typeof document !== "undefined" && RT_NAV) {
    RT_NAV = null;
    history.replaceState(null, "", RT_TEST_START);
  }
}

const RT_TEST_START = typeof location === "undefined" ? "/" : location.href;

const RT_TEST_EXTERNS = {
  lrt_test_begin: rt_test_begin,
  lrt_test_end: rt_test_end,
  lrt_test_settle: rt_test_settle,
  // A browser's test page waits for this.
  lrt_test_done: () => {
    const done = /** @type {any} */ (globalThis).__tests_done;
    if (done) done();
  },
  /** @param {any} node */
  lrt_test_render: (node) => {
    const el = document.createElement("div");
    document.body.append(el);
    const root = rt_mount_in(el, node);
    const show = root.fb;
    // Nothing caught a panic: the test fails.
    root.fb = () => {
      if (RT_TEST) RT_TEST.failed = true;
      return show();
    };
    RT_TEST_VIEWS.push({ el, root });
    return rt_test_settled(el);
  },
  /** @param {any} root @param {string} selector @param {any} _what @param {any[]} tys */
  lrt_test_find: async (root, selector, _what, tys) => {
    await rt_test_settle();
    return rt_test_query(root, selector).map((el) => rt_test_element(el, tys[2]));
  },
  /** @param {any} root @param {string} selector */
  lrt_test_missing: (root, selector) => {
    const html = root ? root.innerHTML : document.body.innerHTML;
    return `nothing matches \`${selector}\` in ${html.length > 500 ? html.slice(0, 500) + "..." : html || "an empty view"}`;
  },
  /** @param {any} root */
  lrt_test_html: async (root) => {
    await rt_test_settle();
    return root.innerHTML;
  },
  /** @param {any} el @param {string} name */
  lrt_test_attr: (el, name) => el.getAttribute(name),
  /** @param {any} el */
  lrt_test_click: async (el) => {
    await rt_test_settle();
    if (!el.isConnected) rt_panic("click(): the element is no longer in the page");
    el.click();
    await rt_test_settle();
  },
  /** @param {any} el @param {string} text */
  lrt_test_type: async (el, text) => {
    await rt_test_settle();
    if (!el.isConnected) rt_panic("type_text(): the element is no longer in the page");
    el.focus();
    if (el.isContentEditable) el.textContent = text;
    else if (el.value === undefined) rt_panic(`type_text(): \`<${el.localName}>\` is not a text field`);
    else el.value = text;
    if (el.localName !== "select") el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
    await rt_test_settle();
  },
};

Object.assign(RT_EXTERNS, RT_TEST_EXTERNS);
