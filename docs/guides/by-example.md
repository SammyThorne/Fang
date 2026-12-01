# Fang by example

Each program is complete. Save it as `main.fg` and run it with `fang run main.fg`, or, if it mounts a page, with `fang dev main.fg`. The [spec page](../spec/index.html) has the rules behind what you see.

## Hello

```fg
def main():
    print("Hello, Ada!")
```
```out
Hello, Ada!
```

## Values and functions

Types are inferred inside functions and written in signatures. Conditions are `bool`, never "truthy".

```fg
def describe(name: str, price: float, qty: int = 1) -> str:
    total = price * float(qty)
    note = " (bulk)" if qty >= 10 else ""
    return f"{qty} × {name}: {total:.2f}{note}"

def main():
    print(describe("pen", 1.2))
    print(describe("pen", 1.2, qty=12))
```
```out
1 × pen: 1.20
12 × pen: 14.40 (bulk)
```

## Lists and dicts

```fg
def main():
    words = ["tea", "oranges", "bread", "tea"]
    print([w.upper() for w in words if len(w) > 3])
    counts: dict[str, int] = {}
    for w in words:
        counts[w] = counts.get(w).unwrap_or(0) + 1
    for word, n in counts.items():
        print(f"{word}: {n}")
```
```out
['ORANGES', 'BREAD']
tea: 2
oranges: 1
bread: 1
```

## Structs

Structs are values with methods. There are no classes and no inheritance.

```fg
@derive(Display)
struct Point:
    x: int
    y: int

impl Point:
    def moved(self, dx: int, dy: int) -> Point:
        return Point(self.x + dx, self.y + dy)

def main():
    p = Point(1, 2)
    print(p.moved(3, 0))
    print(p.x)
```
```out
Point(x=4, y=2)
1
```

## Missing values

A value that may be missing has a `?` in its type. The compiler makes you check it first.

```fg
def initial(name: str?) -> str:
    if name is None:
        return "?"
    return name[0:1]

def main():
    print(initial("Ada"))
    print(initial(None))
```
```out
A
?
```

## Enums and match

```fg
enum Shape:
    Circle(r: float)
    Square(side: float)

def area(s: Shape) -> float:
    return match s:
        case Circle(r): 3.0 * r * r
        case Square(side): side * side

def main():
    for s in [Shape.Circle(1.0), Shape.Square(2.0)]:
        print(area(s))
```
```out
3.0
4.0
```

## Errors are values

A function that can fail returns a `Result`. `?` passes the error up.

```fg
def parse_qty(text: str) -> Result[int]:
    n = int.parse(text.strip())?
    if n <= 0:
        return Err(f"must be positive, got {n}")
    return n

def main():
    for text in ["3", " 0", "x"]:
        match parse_qty(text):
            case Ok(n): print(f"ok {n}")
            case Err(e): print(f"error: {e.message()}")
```
```out
ok 3
error: must be positive, got 0
error: "x" is not a valid int
```

## Traits and generics

```fg
trait Named:
    def name(self) -> str

struct Cat:
    pass

impl Named for Cat:
    def name(self) -> str:
        return "cat"

def greet[T: Named](items: list[T]) -> list[str]:
    return [f"hello, {i.name()}" for i in items]

def main():
    print(greet([Cat(), Cat()]))
```
```out
['hello, cat', 'hello, cat']
```

## Markup

An f-string whose type is `StaticHtml` or `Html` is markup: tags and attributes are checked, and holes are escaped.

```fg
from fang import render

def Badge(label: str, count: int) -> StaticHtml:
    return f"<span class=\"badge\">{label} <b>{count}</b></span>"

def main():
    print(render(Badge("<Inbox>", 3)))
```
```out
<span class="badge">&lt;Inbox&gt; <b>3</b></span>
```

## A component

A `@component` struct holds state. Assigning to a field updates what shows it, and nothing else.

```fg
from fang import mount

@component
struct Counter:
    priv count: int = 0

impl Counter:
    def bump(self):
        self.count += 1

    def render(self) -> Html:
        return f"<button on:click={self.bump}>Clicked {self.count} times</button>"

def main():
    mount("#app", Counter())
```

## Tests

`fang test` runs every `@test` function. `fang.testing` renders components and clicks them, in Node.js or, with `--browser`, in Chromium.

```fg
from fang.testing import click, render

@component
struct Toggle:
    priv on: bool = False

impl Toggle:
    def flip(self):
        self.on = not self.on

    def render(self) -> Html:
        return f"<button on:click={self.flip}>{'on' if self.on else 'off'}</button>"

@test
def it_flips():
    view = render(f"<Toggle />")
    click(view.find("button"))
    assert view.find("button").text == "on"
```

## JavaScript

`@extern` declares a function of a JavaScript module, with Fang types.

```fg
@extern(module="node:path", name="basename")
def basename(path: str) -> str

def main():
    print(basename("/notes/shopping.txt"))
```
```out
shopping.txt
```
