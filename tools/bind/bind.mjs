// @ts-check
// Drafts `@extern` declarations for a package from its TypeScript types (P6.4, decision F37).
//
//   node bind.mjs ROOT PACKAGE COMMAND DOM_STRUCT...
//
// The compiler writes this file under ROOT's `node_modules/`, where `typescript` and the package
// are, and runs it there. The module's text goes to standard output, and how many declarations
// were left out to standard error. What cannot be declared is a `# TODO` comment that says why.
import { createRequire } from "node:module";
import { join } from "node:path";

const [root, packageName, command, ...domStructs] = process.argv.slice(2);
const ts = /** @type {typeof import("typescript")} */ (createRequire(import.meta.url)("typescript"));
const KEYWORDS = new Set(
  "and assert as break case const del continue def elif else enum False for from if impl import in is lambda match None not or pass priv pub return self spawn struct trait True while with".split(" "),
);
/** The names of built-ins and of the prelude, which cannot be declared again, and what drafts import. */
const TAKEN = new Set(
  "__http_serve __json_decode __json_encode abs AddNumber all any Atomic bool bytes Channel chr Component Copy Css dict Display enumerate Eq Err Error ErrorBoundary f32 float FromJson frozendict Hash Html i16 i32 i8 input int json JsonString len list max min MulNumber Mutex None Number Ok Option Ord ord panic PanicInfo ParseError print range Result reversed Self set Shareable Some sorted StaticHtml str SubNumber sum Task ToJson tuple u16 u32 u64 u8 unsafe_html zip".split(" "),
);

// ---- the program: one file that imports the package, in memory
const entry = join(root, "__bind__.ts");
/** @type {import("typescript").CompilerOptions} */
const options = {
  target: ts.ScriptTarget.ES2022,
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  strict: true,
  esModuleInterop: true,
  skipLibCheck: true,
  types: [],
};
const host = ts.createCompilerHost(options);
const { getSourceFile, fileExists, readFile } = host;
const text = `import * as m from ${JSON.stringify(packageName)};\nexport { m };\nexport type Tags = HTMLElementTagNameMap;\n`;
/** @type {typeof host.getSourceFile} */
const sourceFile = (name, ...rest) =>
  name === entry ? ts.createSourceFile(name, text, ts.ScriptTarget.ES2022, true) : getSourceFile.call(host, name, ...rest);
host.getSourceFile = sourceFile;
host.fileExists = (/** @type {string} */ name) => name === entry || fileExists.call(host, name);
host.readFile = (/** @type {string} */ name) => (name === entry ? text : readFile.call(host, name));
host.getCurrentDirectory = () => root;
const program = ts.createProgram([entry], options, host);
const checker = program.getTypeChecker();
const source = /** @type {import("typescript").SourceFile} */ (program.getSourceFile(entry));
const importNode = /** @type {import("typescript").ImportDeclaration} */ (source.statements[0]);
const moduleSymbol = checker.getSymbolAtLocation(importNode.moduleSpecifier);
// The compiler then looks for `@types/PACKAGE`.
if (!moduleSymbol) process.exit(3);

/** The element struct for a DOM interface, when one tag alone has it. @type {Map<import("typescript").Type, string>} */
const elements = new Map();
{
  const alias = /** @type {import("typescript").TypeAliasDeclaration} */ (source.statements[2]);
  const shared = new Set();
  for (const tag of checker.getPropertiesOfType(checker.getTypeAtLocation(alias))) {
    const type = checker.getTypeOfSymbol(tag);
    const struct = domStructs.find((s) => s.toLowerCase() === tag.name);
    if (elements.has(type)) shared.add(type);
    if (struct) elements.set(type, struct);
    else shared.add(type);
  }
  for (const type of shared) elements.delete(type);
}
/** @param {import("typescript").Type} type */
const domStruct = (type) => {
  const name = type.symbol?.name;
  return elements.get(type) ?? (name && /Event$/.test(name) && isGlobal(type) && domStructs.includes(name) ? name : undefined);
};
/** @param {import("typescript").Type} type */
const isGlobal = (type) =>
  !!type.symbol?.declarations?.length && type.symbol.declarations.every((d) => program.isSourceFileDefaultLibrary(d.getSourceFile()));

// ---- names
/** @param {string} name */
const snake = (name) =>
  name
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/([A-Z]+)([A-Z][a-z])/g, "$1_$2")
    .replace(/[^A-Za-z0-9_]+/g, "_")
    .toLowerCase();
/** As the compiler names the JavaScript side. @param {string} name */
const camel = (name) =>
  name
    .split("_")
    .filter(Boolean)
    .map((p, i) => (i ? p[0].toUpperCase() + p.slice(1) : p))
    .join("");
/** @param {string} name */
const value = (name) => {
  const s = snake(name).replace(/^(?=[0-9])/, "n").replace(/^_+$/, "x");
  return KEYWORDS.has(s) ? s + "_" : s;
};
/** @param {string} name */
const typeName = (name) => (name[0].toUpperCase() + name.slice(1)).replace(/[^A-Za-z0-9_]/g, "_");
const isPath = (/** @type {string} */ name) => /^[A-Za-z_$][\w$]*(\.[A-Za-z_$][\w$]*)*$/.test(name);

const defaultName = value(/** @type {string} */ (packageName.split("/").pop()));
const used = new Set([...TAKEN, ...domStructs]);
/** A name for a declaration that nothing else has. @param {string} name @param {string} joiner */
function unique(name, joiner) {
  let n = name;
  for (let i = 2; used.has(n); i++) n = name + joiner + i;
  used.add(n);
  return n;
}

// ---- types
class Skip extends Error {}
/** @type {Set<string>} */
const usesDom = new Set();
/** What the declaration being written leaves out. @type {string[]} */
let notes = [];
/** Structs, in the order they are met. @type {Map<import("typescript").Type, { name: string, path: string, type: import("typescript").Type }>} */
const structs = new Map();
/** @type {{ name: string, path: string, type: import("typescript").Type }[]} */
const queue = [];

/** @param {import("typescript").Type} type */
const show = (type) => checker.typeToString(type).replace(/\s+/g, " ").slice(0, 80);
const NONE = ts.TypeFlags.Undefined | ts.TypeFlags.Null | ts.TypeFlags.Void;

/** @param {import("typescript").Symbol} symbol */
const isMethod = (symbol) => !!(symbol.flags & ts.SymbolFlags.Method);

/**
 * The Fang type for a TypeScript one. `into` says that the value goes to JavaScript, where one
 * member of a union will do. Throws `Skip` for what cannot cross.
 * @param {import("typescript").Type} type @param {boolean} into @returns {string}
 */
function fang(type, into) {
  if (depth > 12) throw new Skip(`\`${show(type)}\`, which nests too deep`);
  depth++;
  try {
    return converted(type, into);
  } finally {
    depth--;
  }
}
let depth = 0;

/** @param {import("typescript").Type} type @param {boolean} into @returns {string} */
function converted(type, into) {
  const f = type.flags;
  if (f & ts.TypeFlags.TypeParameter) {
    const constraint = /** @type {any} */ (type).isThisType && checker.getBaseConstraintOfType(type);
    if (constraint) return fang(constraint, into);
    throw new Skip(`the type parameter \`${show(type)}\``);
  }
  if (f & NONE) throw new Skip("a value that is always missing");
  if (f & (ts.TypeFlags.Any | ts.TypeFlags.Unknown)) return "json.Value";
  if (f & ts.TypeFlags.BooleanLike) return "bool";
  if (f & ts.TypeFlags.EnumLike) throw new Skip(`the enum \`${show(type)}\``);
  if (f & ts.TypeFlags.StringLike) return "str";
  if (f & ts.TypeFlags.NumberLike) return "float";
  if (type.isUnion()) return union(type, into);
  if (f & ts.TypeFlags.Object) return object(/** @type {import("typescript").ObjectType} */ (type), into);
  throw new Skip(`the type \`${show(type)}\``);
}

/** @param {import("typescript").UnionType} type @param {boolean} into */
function union(type, into) {
  const optional = type.types.some((t) => t.flags & NONE);
  /** @type {string[]} */
  const members = [];
  /** @type {string[]} */
  const left = [];
  for (const t of type.types.filter((t) => !(t.flags & NONE))) {
    const saved = notes;
    notes = [];
    try {
      const name = fang(t, into);
      if (!members.includes(name)) members.push(name);
    } catch (e) {
      if (!(e instanceof Skip)) throw e;
      left.push("`" + show(t) + "`");
    }
    notes = [...saved, ...notes];
  }
  const rest = [...members.slice(1).map((m) => "`" + m + "`"), ...left];
  if (!members.length || (!into && rest.length)) throw new Skip(`the union \`${show(type)}\``);
  if (rest.length) notes.push(`also takes ${rest.join(", ")}`);
  return optional ? option(members[0]) : members[0];
}

/** @param {string} type */
const option = (type) => (type.endsWith("?") ? type : type.startsWith("def(") ? `(${type})?` : type + "?");

/** @param {import("typescript").ObjectType} type @param {boolean} into @returns {string} */
function object(type, into) {
  const element = domStruct(type);
  if (element) {
    if (!into) throw new Skip(`\`${show(type)}\`, which only arguments can be`);
    usesDom.add(element);
    return element;
  }
  if (checker.isTupleType(type)) {
    const items = checker.getTypeArguments(/** @type {import("typescript").TypeReference} */ (type));
    if (/** @type {any} */ (type).target.hasRestElement || items.length < 2) throw new Skip(`the tuple \`${show(type)}\``);
    return `tuple[${items.map((t) => fang(t, into)).join(", ")}]`;
  }
  if (checker.isArrayType(type)) {
    return `list[${fang(checker.getTypeArguments(/** @type {import("typescript").TypeReference} */ (type))[0], into)}]`;
  }
  if (type.symbol?.name === "Promise" && isGlobal(type)) throw new Skip("a promise");
  const properties = checker.getPropertiesOfType(type);
  const calls = type.getCallSignatures();
  if (calls.length) {
    if (calls.length > 1 || properties.length) throw new Skip(`the function type \`${show(type)}\``);
    const params = parameters(calls[0], !into);
    return `def(${params.map((p) => p.type).join(", ")})${returns(calls[0], !into, into)}`;
  }
  const index = checker.getIndexInfoOfType(type, ts.IndexKind.String);
  if (index && !properties.length) return `dict[str, ${fang(index.type, into)}]`;
  if (isGlobal(type)) throw new Skip(`\`${show(type)}\``);
  if (/** @type {any} */ (type).typeArguments?.some?.((/** @type {any} */ t) => !t.isThisType) || /** @type {any} */ (type).aliasTypeArguments) {
    throw new Skip(`the generic type \`${show(type)}\``);
  }
  return struct(type);
}

/** @param {import("typescript").Type} type */
function struct(type) {
  const symbol = type.aliasSymbol ?? type.symbol;
  if (!symbol || symbol.name.startsWith("__")) throw new Skip(`the unnamed object type \`${show(type)}\``);
  let known = structs.get(type);
  if (!known) {
    known = { name: unique(typeName(symbol.name), ""), path: paths.get(symbol) ?? symbol.name, type };
    structs.set(type, known);
    queue.push(known);
  }
  return known.name;
}

/** @param {import("typescript").Signature} signature @param {boolean} into */
function parameters(signature, into) {
  if (signature.typeParameters?.length) throw new Skip("it is generic");
  return signature.getParameters().map((p) => {
    const declaration = /** @type {import("typescript").ParameterDeclaration} */ (p.valueDeclaration);
    if (declaration?.dotDotDotToken) throw new Skip("it takes any number of arguments");
    const optional = !!declaration && checker.isOptionalParameter(declaration);
    const before = notes.length;
    const type = fang(checker.getTypeOfSymbolAtLocation(p, declaration ?? source), into);
    for (let i = before; i < notes.length; i++) if (!notes[i].startsWith("`")) notes[i] = `\`${value(p.name)}\` ${notes[i]}`;
    return { name: value(p.name), type: optional ? option(type) : type, optional };
  });
}

/** @param {import("typescript").Signature} signature @param {boolean} into @param {boolean} callback */
function returns(signature, into, callback = false) {
  const type = signature.getReturnType();
  // What a declared function gives may be ignored; a promise cannot be waited for.
  const members = type.isUnion() ? type.types : [type];
  if (!callback && members.some((t) => t.symbol?.name === "Promise" && isGlobal(t))) {
    notes.push("the promise it gives is ignored");
    return "";
  }
  if (type.flags & NONE) return "";
  return ` -> ${fang(type, into)}`;
}

// ---- declarations
/** @type {string[]} */
const out = [];
let left = 0;
/** @param {string} indent @param {string} what @param {string} why */
const todo = (indent, what, why) => {
  left++;
  return `${indent}# TODO: \`${what.replace(/\s+/g, " ")}\` is left out: ${why}`;
};
/** @param {string} indent */
const takeNotes = (indent) => {
  const lines = [...new Set(notes)].map((n) => `${indent}# TODO: ${n}`);
  notes = [];
  return lines;
};

/** The first overload that can be declared. @param {readonly import("typescript").Signature[]} signatures @param {boolean} method @param {string | null} gives */
function declare(signatures, method, gives) {
  let why = "it has no signature";
  for (const signature of signatures) {
    notes = [];
    try {
      const params = parameters(signature, true);
      // Only the last parameters can be left out.
      let last = params.length;
      while (last > 0 && params[last - 1].optional) last--;
      const names = new Set();
      const list = params.map((p, i) => {
        while (names.has(p.name)) p.name += "_";
        names.add(p.name);
        return `${p.name}: ${p.type}${i >= last ? " = None" : ""}`;
      });
      const ret = gives === null ? returns(signature, false) : ` -> ${gives}`;
      if (signatures.length > 1) notes.push(`${signatures.length - 1} more ${signatures.length === 2 ? "overload" : "overloads"}`);
      return `(${[...(method ? ["self"] : []), ...list].join(", ")})${ret}`;
    } catch (e) {
      if (!(e instanceof Skip)) throw e;
      why = e.message;
    }
  }
  notes = [];
  throw new Skip(signatures.length > 1 ? `no overload can be declared; the last needs ${why}` : why);
}

/** @param {string} path */
const module = (path) => `module=${JSON.stringify(packageName)}, name=${JSON.stringify(path)}`;

/** @param {string} name @param {string} path @param {readonly import("typescript").Signature[]} signatures @param {string | null} gives */
function declareFunction(name, path, signatures, gives = null) {
  try {
    const signature = declare(signatures, false, gives);
    const declared = unique(name, "_");
    out.push("", ...takeNotes(""), `@extern(${module(path)}${gives ? ", new=True" : ""})`, `pub def ${declared}${signature}`);
  } catch (e) {
    if (!(e instanceof Skip)) throw e;
    out.push("", todo("", path, e.message));
  }
}

/** A struct whose values are plain objects, or, with methods, the objects themselves.
 * @param {{ name: string, path: string, type: import("typescript").Type }} struct */
function declareStruct({ name, path, type }) {
  const properties = checker.getPropertiesOfType(type).filter((p) => !p.name.startsWith("__@") && !p.name.startsWith("#"));
  const isClass = !!(type.symbol.flags & ts.SymbolFlags.Class);
  const opaque = isClass || properties.some(isMethod) || properties.length === 0;
  /** @type {string[]} */
  const lines = [];
  /** @type {string[]} */
  const optional = [];
  const names = new Set();
  for (const p of properties) {
    const declaration = p.valueDeclaration ?? p.declarations?.[0];
    if (declaration && ts.getCombinedModifierFlags(declaration) & (ts.ModifierFlags.Private | ts.ModifierFlags.Protected)) continue;
    const kind = checker.getTypeOfSymbolAtLocation(p, declaration ?? source);
    const inOpaque = opaque && !isMethod(p);
    const field = value(p.name);
    notes = [];
    try {
      if (inOpaque) throw new Skip("it is a property of an object with methods");
      if (names.has(field)) throw new Skip(`\`${field}\` is taken`);
      if (opaque) {
        if (!isPath(p.name) || p.name.includes(".")) throw new Skip("its name is not an identifier");
        const signature = declare(kind.getCallSignatures(), true, null);
        lines.push(...takeNotes("    "));
        if (camel(field) !== p.name) lines.push(`    @extern(name=${JSON.stringify(p.name)})`);
        lines.push(`    def ${field}${signature}`);
      } else {
        const isOptional = !!(p.flags & ts.SymbolFlags.Optional);
        const fieldType = fang(kind, true);
        const type = isOptional ? option(fieldType) : fieldType;
        const to = isOptional ? optional : lines;
        to.push(...takeNotes("    "));
        if (camel(field) !== p.name) to.push(`    @json(name=${JSON.stringify(p.name)})`);
        to.push(`    ${field}: ${type}${isOptional ? " = None" : ""}`);
      }
      names.add(field);
    } catch (e) {
      if (!(e instanceof Skip)) throw e;
      notes = [];
      lines.push(todo("    ", p.name, e.message));
    }
  }
  lines.push(...optional);
  if (!lines.some((l) => !/^\s*#/.test(l))) lines.push("    pass");
  out.push("");
  if (opaque) out.push(`@extern(${module(path)})`);
  out.push(`pub struct ${name}:`, ...lines);
}

// ---- what the package exports
/** @type {Map<import("typescript").Symbol, string>} */
const paths = new Map();
/** @type {{ symbol: import("typescript").Symbol, path: string }[]} */
const found = [];
/** @param {import("typescript").Symbol} symbol */
const resolved = (symbol) => (symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol);
const assigned = moduleSymbol.exports?.get(/** @type {any} */ ("export="));
if (assigned) {
  const symbol = resolved(assigned);
  found.push({ symbol, path: "default" });
  for (const s of checker.getExportsOfModule(symbol)) if (s.name !== "prototype") found.push({ symbol: resolved(s), path: "default." + s.name });
} else {
  for (const s of checker.getExportsOfModule(moduleSymbol)) found.push({ symbol: resolved(s), path: s.name });
}
// A type's own name where it has one, rather than "default".
for (const { symbol, path } of found) if (!paths.has(symbol)) paths.set(symbol, path);

/** @param {string} path @param {import("typescript").Symbol} symbol */
const nameOf = (path, symbol) => {
  const last = /** @type {string} */ (path.split(".").pop());
  if (last !== "default") return last;
  return /^(default|_default|__|export=)/.test(symbol.name) ? defaultName : symbol.name;
};

/** @type {Set<import("typescript").Symbol>} */
const done = new Set();
for (const { symbol, path } of found) {
  if (done.has(symbol)) continue;
  done.add(symbol);
  const name = nameOf(path, symbol);
  if (!isPath(path)) {
    out.push("", todo("", path, "its name is not an identifier"));
    continue;
  }
  if (symbol.flags & ts.SymbolFlags.Class) {
    const type = checker.getDeclaredTypeOfSymbol(symbol);
    const statics = checker.getTypeOfSymbolAtLocation(symbol, symbol.valueDeclaration ?? source);
    if (/** @type {any} */ (type).typeParameters?.some((/** @type {any} */ t) => !t.isThisType)) {
      out.push("", todo("", path, "it is generic"));
      continue;
    }
    const given = struct(type);
    if (symbol.valueDeclaration && ts.getCombinedModifierFlags(symbol.valueDeclaration) & ts.ModifierFlags.Abstract) continue;
    declareFunction("new_" + value(name), path, statics.getConstructSignatures(), given);
    for (const s of checker.getPropertiesOfType(statics)) {
      if (s.name === "prototype" || !isMethod(s)) continue;
      const type = checker.getTypeOfSymbolAtLocation(s, symbol.valueDeclaration ?? source);
      declareFunction(`${value(name)}_${value(s.name)}`, `${path}.${s.name}`, type.getCallSignatures());
    }
    continue;
  }
  if (symbol.flags & (ts.SymbolFlags.Function | ts.SymbolFlags.Variable)) {
    const type = checker.getTypeOfSymbolAtLocation(symbol, symbol.valueDeclaration ?? source);
    const calls = type.getCallSignatures();
    if (calls.length) declareFunction(value(name), path, calls);
    else out.push("", todo("", path, "it is a value, not a function"));
  } else if (symbol.flags & ts.SymbolFlags.Enum) {
    out.push("", todo("", path, "it is an enum"));
  }
  if (symbol.flags & ts.SymbolFlags.Interface) {
    const type = checker.getDeclaredTypeOfSymbol(symbol);
    if (/** @type {any} */ (type).typeParameters?.some((/** @type {any} */ t) => !t.isThisType)) {
      out.push("", todo("", path, "it is generic"));
    } else if (type.getCallSignatures().length || type.getConstructSignatures().length) {
      out.push("", todo("", path, "it is the type of a function"));
    } else struct(type);
  }
}
const functions = out.splice(0);
while (queue.length) declareStruct(/** @type {any} */ (queue.shift()));

const body = [...out, ...functions].join("\n");
const code = body.replace(/^\s*#.*$/gm, "");
const header = [`# Drafted by \`${command}\` from the package's TypeScript types. Check it, and edit it.`];
if (code.includes("json.Value")) header.push("import json");
const dom = [...usesDom].filter((d) => new RegExp(`\\b${d}\\b`).test(code)).sort();
if (dom.length) header.push(`from fang.dom import ${dom.join(", ")}`);
console.log(header.join("\n") + "\n" + body);
if (left) console.error(`${left} ${left === 1 ? "declaration was" : "declarations were"} left out; see the \`# TODO\` comments`);
