# vite-plugin-fang

Compiles Fang programs in [Vite](https://vite.dev) 6, with hot replacement. `fang dev` uses it; a
project that already builds with Vite can too:

```js
import fang from "vite-plugin-fang";

export default { plugins: [fang()] };
```

Then `import "./src/main.fg"` in a module of the page. Options:

| Option | |
|---|---|
| `compiler` | The `fang` command. Default: the variable `FANG`, or `fang` on the path |
| `entry` | A program to add to the page, so that no module needs to import it |
